//! Avisos: lembretes de entradas e saldos, avisos extras, texto da notificação diária e horário silencioso.

use chrono::{DateTime, Datelike, NaiveDate, Utc};

use crate::data::{AnoMes, MESES_LONGOS, add_dias, data_br, dias};
use crate::dinheiro::Centavos;
use crate::entidades::{Dados, Fonte};
use crate::regras::analises::{bancos_ativos, contas_do_mes, orcamentos, previsao_negativa, to_fixed0};
use crate::regras::cartao::limite_usado;
use crate::regras::lancamentos::{StatusConta, StatusReceb, status_conta, status_receb};

fn ligado(d: &Dados, chave: &str) -> bool {
    d.cfg.extras.get(chave) != Some(&serde_json::Value::Bool(false))
}

fn texto<'a>(d: &'a Dados, chave: &str) -> Option<&'a str> {
    d.cfg.extras.get(chave).and_then(serde_json::Value::as_str).filter(|s| !s.is_empty())
}

/// `lembretesFontes`: fontes com dia de lembrete (a partir de `alerta` dias antes) sem entrada lançada no mês.
#[must_use]
pub fn lembretes_fontes(d: &Dados, hoje: NaiveDate) -> Vec<&Fonte> {
    let m = AnoMes::de(hoje);
    d.plats
        .iter()
        .filter(|p| {
            p.lembrete.is_some_and(|l| l > 0 && i64::from(hoje.day()) >= i64::from(l) - i64::from(d.cfg.alerta))
        })
        .filter(|p| !d.receb.iter().any(|r| r.origem.as_deref() == Some(p.nome.as_str()) && AnoMes::de(r.data) == m))
        .collect()
}

/// Saldos do fim do mês que faltam digitar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LembreteSaldos {
    pub mes: AnoMes,
    pub faltam: usize,
}

/// `lembreteSaldos`: no último dia do mês (para ele) e nos 5 primeiros dias (para o mês que passou).
#[must_use]
pub fn lembrete_saldos(d: &Dados, hoje: NaiveDate) -> Option<LembreteSaldos> {
    bancos_ativos(d).next()?;
    let m = AnoMes::de(hoje);
    let alvo = if hoje.day() == m.dias() {
        m
    } else if hoje.day() <= 5 {
        m.somar(-1)
    } else {
        return None;
    };
    let tem_fim = |id: &crate::id::Id| d.saldos.iter().any(|s| s.referencia == *id && s.mes == alvo && s.fim.is_some());
    let faltam = bancos_ativos(d).map(|b| &b.id).chain(d.aplic.iter().map(|a| &a.id)).filter(|id| !tem_fim(id)).count();
    (faltam > 0).then_some(LembreteSaldos { mes: alvo, faltam })
}

/// Aviso extra (cada um com liga/desliga em Configurações › Avisos).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvisoExtra {
    pub icone: &'static str,
    pub texto: String,
    /// Tela que o botão abre.
    pub ir: &'static str,
}

fn pct_txt(pct: f64) -> String {
    format!("{}", to_fixed0(pct))
}

/// `avisosExtras`. `demo` desliga o aviso de backup, como no original.
#[must_use]
pub fn avisos_extras(d: &Dados, hoje: NaiveDate, agora: DateTime<Utc>, demo: bool) -> Vec<AvisoExtra> {
    let cfg = &d.cfg;
    let mut avisos = Vec::new();
    if ligado(d, "avOrc") && cfg.orc_total.0 > 0 {
        let g: Centavos = contas_do_mes(d, AnoMes::de(hoje)).iter().map(|x| x.valor).sum();
        let pct = g.reais() / cfg.orc_total.reais() * 100.0;
        if pct >= 80.0 {
            let icone = if pct >= 100.0 { "🔴" } else { "🟠" };
            avisos.push(AvisoExtra {
                icone,
                texto: format!("Orçamento total do mês: {}% usado", pct_txt(pct)),
                ir: "contas",
            });
        }
    }
    if ligado(d, "avCartao") {
        let minimo = if cfg.cartao_pct == 0 { 80.0 } else { f64::from(cfg.cartao_pct) };
        for k in d.cartoes.iter().filter(|k| k.limite.is_some_and(|l| l.0 > 0)) {
            let pct = limite_usado(d, k).reais() / k.limite.unwrap_or_default().reais() * 100.0;
            if pct >= minimo {
                let icone = if pct >= 100.0 { "🔴" } else { "💳" };
                avisos.push(AvisoExtra {
                    icone,
                    texto: format!("Cartão {}: {}% do limite", k.nome, pct_txt(pct)),
                    ir: "cartoes",
                });
            }
        }
    }
    if ligado(d, "avConciliar") && !d.extrato.is_empty() {
        let ult = texto(d, "ultimaImportacao")
            .and_then(|s| s.get(..10)?.parse::<NaiveDate>().ok())
            .or_else(|| d.extrato.iter().map(|l| l.data).max());
        let dd = ult.map_or(0, |u| dias(u, hoje));
        let limite = if cfg.conciliar_dias == 0 { 15 } else { i64::from(cfg.conciliar_dias) };
        if dd >= limite {
            avisos
                .push(AvisoExtra { icone: "🔗", texto: format!("{dd} dias sem importar o extrato"), ir: "extrato" });
        }
    }
    if cfg.extras.get("avSemBanco").is_some_and(|v| v.as_bool() == Some(true)) {
        let cm = contas_do_mes(d, AnoMes::de(hoje));
        if cm.iter().any(|x| x.banco_id.is_none() || x.cat_id.is_none()) {
            avisos.push(AvisoExtra {
                icone: "🏷️", texto: "Contas do mês sem banco ou categoria".into(), ir: "contas"
            });
        }
    }
    if ligado(d, "avBackup") && !demo {
        let ultimo = cfg.extras.get("ultimoBackup").and_then(|u| u.get("quando")).and_then(serde_json::Value::as_str);
        let q = [ultimo, texto(d, "ultimoExport")].into_iter().flatten().max();
        let dd =
            q.and_then(|q| DateTime::parse_from_rfc3339(q).ok()).map(|q| (agora - q.with_timezone(&Utc)).num_days());
        let limite = if cfg.backup_dias == 0 { 15 } else { i64::from(cfg.backup_dias) };
        match dd {
            None if d.contas.len() > 5 => {
                avisos.push(AvisoExtra { icone: "💾", texto: "Nenhum backup ainda".into(), ir: "config" });
            }
            Some(n) if n >= limite => {
                avisos.push(AvisoExtra { icone: "💾", texto: format!("{n} dias sem backup"), ir: "config" });
            }
            _ => {}
        }
    }
    avisos
}

/// `textoAviso`: o texto da notificação diária, uma linha por assunto.
#[must_use]
pub fn texto_aviso(d: &Dados, hoje: NaiveDate, agora: DateTime<Utc>, demo: bool) -> String {
    let cf = &d.cfg;
    let q = if cf.aviso_quando.is_empty() { "alerta" } else { cf.aviso_quando.as_str() };
    let av_venc = ligado(d, "avVenc");
    let soma = |v: &[&crate::entidades::Conta]| v.iter().map(|c| c.valor).sum::<Centavos>();
    let venc: Vec<_> = if av_venc {
        d.contas.iter().filter(|c| status_conta(c, hoje, cf.alerta) == StatusConta::Vencida).collect()
    } else {
        vec![]
    };
    let amanha = add_dias(hoje, 1);
    let logo: Vec<_> = if av_venc {
        match q {
            "dia" => d.contas.iter().filter(|c| !c.paga && c.venc == hoje).collect(),
            "vespera" => d.contas.iter().filter(|c| !c.paga && (c.venc == hoje || c.venc == amanha)).collect(),
            _ => d.contas.iter().filter(|c| status_conta(c, hoje, cf.alerta) == StatusConta::Vence).collect(),
        }
    } else {
        vec![]
    };
    let atras: Vec<_> = d.receb.iter().filter(|r| status_receb(r, hoje) == StatusReceb::Atrasado).collect();
    let mut p = Vec::new();
    if !venc.is_empty() {
        p.push(format!("{} conta(s) vencida(s): {}", venc.len(), soma(&venc)));
    }
    if !logo.is_empty() {
        let quando = match q {
            "dia" => "vence(m) hoje".to_owned(),
            "vespera" => "vence(m) hoje ou amanhã".to_owned(),
            _ => format!("vence(m) em até {} dia(s)", cf.alerta),
        };
        p.push(format!("{} {quando}: {}", logo.len(), soma(&logo)));
    }
    if !atras.is_empty() {
        p.push(format!("{} entrada(s) atrasada(s): {}", atras.len(), atras.iter().map(|r| r.valor).sum::<Centavos>()));
    }
    p.extend(lembretes_fontes(d, hoje).iter().map(|x| format!("Lançar {} deste mês", x.nome)));
    if ligado(d, "avOrc") {
        for o in orcamentos(d, AnoMes::de(hoje)).iter().filter(|o| o.pct >= 80.0) {
            p.push(format!("Orçamento de {}: {}% usado", o.cat.nome, pct_txt(o.pct)));
        }
    }
    if ligado(d, "avNeg") {
        let fmt_data = texto(d, "fmtData").unwrap_or("num");
        for x in previsao_negativa(d, hoje) {
            let abaixo =
                if cf.limite_neg.0 == 0 { "negativo".to_owned() } else { format!("abaixo de {}", cf.limite_neg) };
            p.push(format!("{} fica {abaixo} em {} ({})", x.banco.nome, data_br(x.data, fmt_data), x.saldo));
        }
    }
    p.extend(avisos_extras(d, hoje, agora, demo).into_iter().map(|x| x.texto));
    if ligado(d, "avSaldos")
        && let Some(ls) = lembrete_saldos(d, hoje)
    {
        p.push(format!("Digite os saldos do fim de {}", MESES_LONGOS[ls.mes.mes as usize - 1]));
    }
    p.join("\n")
}

/// `emSilencio`: horário silencioso "HH:MM"–"HH:MM", que pode passar da meia-noite (22:00 até 08:00).
#[must_use]
pub fn em_silencio(d: &Dados, hora: &str) -> bool {
    let (de, ate) = (d.cfg.silencio_de.as_str(), d.cfg.silencio_ate.as_str());
    if de.is_empty() || ate.is_empty() || de == ate {
        return false;
    }
    if de < ate { hora >= de && hora < ate } else { hora >= de || hora < ate }
}
