//! Avisos: lembretes de entradas e saldos, avisos extras, texto da notificação diária e horário silencioso.

use chrono::{DateTime, Datelike, NaiveDate, Utc};

use crate::data::{AnoMes, MESES_LONGOS, add_dias, data_br, dias};
use crate::dinheiro::Centavos;
use crate::entidades::{Dados, Fonte};
use crate::regras::analises::{bancos_ativos, contas_do_mes, orcamentos, previsao_negativa, to_fixed0};
use crate::regras::cartao::limite_usado;
use crate::regras::compras::{assinaturas, garantias, proximas};
use crate::regras::lancamentos::{StatusConta, StatusReceb, status_conta, status_receb};
use crate::regras::pedidos::atrasadas;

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
    // a aplicação aberta depois desse mês não tem saldo a digitar
    let aplic = d.aplic.iter().filter(|a| a.abertura().is_none_or(|x| AnoMes::de(x) <= alvo)).map(|a| &a.id);
    let faltam = bancos_ativos(d).map(|b| &b.id).chain(aplic).filter(|id| !tem_fim(id)).count();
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
        // o cartão pode não ser de conta nenhuma: a fatura dele não está incompleta
        if cm.iter().any(|x| (x.banco_id.is_none() && x.cartao_id.is_none()) || x.cat_id.is_none()) {
            avisos.push(AvisoExtra {
                icone: "🏷️", texto: "Contas do mês sem banco ou categoria".into(), ir: "contas"
            });
        }
    }
    for (c, n) in atrasadas(d, hoje) {
        let dias = if n == 1 { "dia" } else { "dias" };
        let texto = format!("{}: {} está com {n} {dias} de atraso", c.pedido.loja, c.produto);
        avisos.push(AvisoExtra { icone: "🚚", texto, ir: "compras/marketplace" });
    }
    for g in garantias(d).iter().filter(|g| (0..=30).contains(&dias(hoje, g.ate))) {
        let texto = format!("A garantia de {} acaba em {}", g.produto, data_br(g.ate));
        avisos.push(AvisoExtra { icone: "🛡️", texto, ir: "compras/garantias" });
    }
    if ligado(d, "avVenc") {
        for (a, quando) in proximas(d).iter().filter(|x| dias(hoje, x.1) <= i64::from(cfg.alerta)) {
            let texto = format!("{}: cobrança de {} para lançar", a.nome, data_br(*quando));
            avisos.push(AvisoExtra { icone: "🔄", texto, ir: "compras/assinaturas" });
        }
    }
    for a in assinaturas(d, hoje) {
        if let Some((antes, _)) = a.mudou.filter(|m| dias(m.1, hoje) <= 30) {
            let texto = format!("{} mudou de {antes} para {}", a.nome, a.valor);
            avisos.push(AvisoExtra { icone: "🔄", texto, ir: "compras/assinaturas" });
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
                avisos.push(AvisoExtra { icone: "💾", texto: "Nenhum backup ainda".into(), ir: "config/dados" });
            }
            Some(n) if n >= limite => {
                avisos.push(AvisoExtra { icone: "💾", texto: format!("{n} dias sem backup"), ir: "config/dados" });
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
        for x in previsao_negativa(d, hoje) {
            let abaixo =
                if cf.limite_neg.0 == 0 { "negativo".to_owned() } else { format!("abaixo de {}", cf.limite_neg) };
            p.push(format!("{} fica {abaixo} em {} ({})", x.banco.nome, data_br(x.data), x.saldo));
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

// ---- resumo da semana (`resumoSemana`): aparece uma vez por semana, a partir do dia escolhido ----

fn dia_sem(d: NaiveDate) -> i64 {
    i64::from(d.weekday().num_days_from_sunday())
}

/// Dia da semana configurado (0 = domingo); padrão segunda.
fn dia_cfg(d: &Dados, chave: &str) -> i64 {
    d.cfg.extras.get(chave).and_then(serde_json::Value::as_i64).unwrap_or(1)
}

/// `diaDoResumo`: o último dia escolhido para o resumo (hoje ou antes).
#[must_use]
pub fn dia_do_resumo(d: &Dados, hoje: NaiveDate) -> NaiveDate {
    add_dias(hoje, -(dia_sem(hoje) - dia_cfg(d, "semanaDia")).rem_euclid(7))
}

/// Se o resumo ainda não apareceu nesta semana (e o aviso está ligado).
#[must_use]
pub fn mostrar_resumo(d: &Dados, hoje: NaiveDate) -> bool {
    ligado(d, "avSemana") && texto(d, "resumoSemana") != Some(dia_do_resumo(d, hoje).to_string().as_str())
}

/// Números do resumo da semana.
#[derive(Clone, Debug)]
pub struct ResumoSemana<'a> {
    /// Até quando: fim da semana; perto dele, o fim da próxima.
    pub fim: NaiveDate,
    /// Contas em aberto até `fim` (inclui as já vencidas), por vencimento.
    pub contas: Vec<&'a crate::entidades::Conta>,
    pub vencidas: usize,
    /// Entradas a receber de hoje até `fim`.
    pub entradas: Vec<&'a crate::entidades::Recebimento>,
    pub negativos: Vec<crate::regras::analises::SaldoNegativo<'a>>,
}

#[must_use]
pub fn resumo_semana(d: &Dados, hoje: NaiveDate) -> ResumoSemana<'_> {
    let ini = add_dias(hoje, -(dia_sem(hoje) - dia_cfg(d, "semanaInicio")).rem_euclid(7));
    let mut fim = add_dias(ini, 6);
    if dias(hoje, fim) < 2 {
        fim = add_dias(fim, 7);
    }
    let mut contas: Vec<_> = d.contas.iter().filter(|c| !c.paga && c.venc <= fim).collect();
    contas.sort_by_key(|c| c.venc);
    ResumoSemana {
        fim,
        vencidas: contas.iter().filter(|c| c.venc < hoje).count(),
        contas,
        entradas: d.receb.iter().filter(|r| !r.recebido && r.data >= hoje && r.data <= fim).collect(),
        negativos: previsao_negativa(d, hoje),
    }
}

/// O texto da notificação da semana: o que vence, o que já venceu e o que entrou na semana anterior. As comissões ficam de
/// fora: não entram no banco.
#[must_use]
pub fn texto_semana(d: &Dados, hoje: NaiveDate) -> String {
    let r = resumo_semana(d, hoje);
    let (velhas, novas) = r.contas.split_at(r.vencidas);
    let soma = |l: &[&crate::entidades::Conta]| l.iter().map(|c| c.valor).sum::<Centavos>();
    let ate = data_br(r.fim);
    let mut p = vec![match novas.len() {
        0 => format!("Nada vence até {ate}"),
        1 => format!("Até {ate} vence 1 conta: {}", soma(novas)),
        n => format!("Até {ate} vencem {n} contas: {}", soma(novas)),
    }];
    match velhas.len() {
        0 => {}
        1 => p.push(format!("1 conta vencida: {}", soma(velhas))),
        n => p.push(format!("{n} contas vencidas: {}", soma(velhas))),
    }
    let ini = dia_do_resumo(d, hoje);
    let entrou: Centavos = d
        .receb
        .iter()
        .filter(|r| r.recebido && r.comissao != Some(true))
        .filter(|r| (add_dias(ini, -7)..ini).contains(&r.recebido_em().unwrap_or(r.data)))
        .map(|r| r.valor)
        .sum();
    p.push(format!("Na semana passada entrou {entrou}"));
    p.join("\n")
}

#[cfg(test)]
mod testes_semana {
    use super::{dia_do_resumo, mostrar_resumo, resumo_semana, texto_semana};
    use crate::entidades::Dados;
    use chrono::NaiveDate;

    fn dia(s: &str) -> NaiveDate {
        s.parse().expect("data")
    }

    #[test]
    fn texto_da_semana() {
        let d: Dados = serde_json::from_value(serde_json::json!({
            "contas": [
                { "id": "a", "desc": "Água", "valor": 5000, "venc": "2026-12-10" },
                { "id": "b", "desc": "Luz", "valor": 10000, "venc": "2026-12-15" },
                { "id": "c", "desc": "Gás", "valor": 2000, "venc": "2026-12-20" },
                { "id": "d", "desc": "Paga", "valor": 900, "venc": "2026-12-16", "paga": true },
                { "id": "e", "desc": "Longe", "valor": 700, "venc": "2026-12-21" }
            ],
            "receb": [
                { "id": "1", "valor": 30000, "data": "2026-12-07", "recebido": true },
                { "id": "2", "valor": 400, "data": "2026-12-01", "recebido": true, "recebidoEm": "2026-12-13" },
                { "id": "3", "valor": 800, "data": "2026-12-14", "recebido": true },
                { "id": "4", "valor": 600, "data": "2026-12-08", "recebido": true, "comissao": true },
                { "id": "5", "valor": 500, "data": "2026-12-09" }
            ]
        }))
        .expect("dados");
        assert_eq!(
            texto_semana(&d, dia("2026-12-14")).replace('\u{a0}', " "),
            "Até 20/12/2026 vencem 2 contas: R$ 120,00\n1 conta vencida: R$ 50,00\nNa semana passada entrou R$ 304,00"
        );
    }

    #[test]
    fn semana_e_fim() {
        let mut d = Dados::exemplo();
        // quinta 17/12/2026: semana de segunda 14 a domingo 20
        assert_eq!(resumo_semana(&d, dia("2026-12-17")).fim, dia("2026-12-20"));
        // sábado 19: perto do fim, vai até o domingo seguinte
        assert_eq!(resumo_semana(&d, dia("2026-12-19")).fim, dia("2026-12-27"));
        assert_eq!(dia_do_resumo(&d, dia("2026-12-17")), dia("2026-12-14"));
        assert_eq!(dia_do_resumo(&d, dia("2026-12-14")), dia("2026-12-14"));
        assert!(mostrar_resumo(&d, dia("2026-12-17")));
        d.cfg.extras.insert("resumoSemana".into(), "2026-12-14".into());
        assert!(!mostrar_resumo(&d, dia("2026-12-17")));
        assert!(mostrar_resumo(&d, dia("2026-12-21")));
        let r = resumo_semana(&d, dia("2026-12-17"));
        assert!(r.contas.iter().all(|c| !c.paga && c.venc <= r.fim));
        assert!(r.contas.windows(2).all(|w| w[0].venc <= w[1].venc));
    }
}
