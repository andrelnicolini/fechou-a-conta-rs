//! Tela "Dashboard" (`renderPainel2`, notebook): saudação, avisos, indicadores, resumo em números e os gráficos.
//! Duas abas: "Resumo" (avisos, indicadores, números, fluxo, próximos, rosca e 6 meses) e "Detalhes" (o resto, na
//! ordem de `cfg.painelOrdem`). Os quadros escondidos em `cfg.painelOcultos` não aparecem.

use std::f64::consts::PI;

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use fc_core::data::{AnoMes, MESES, MESES_LONGOS, data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_core::regras::avisos::{avisos_extras, lembrete_saldos, lembretes_fontes};
use fc_core::regras::lancamentos::{StatusConta, StatusReceb, status_conta, status_receb};
use serde_json::Value;
use slint::{Color, ComponentHandle, SharedString};

use super::comum::{cor, cor_hex, gravar, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{
    AvisoPn, Barra, Coluna, Fatia, ItemBloco, Marca, Orc, Pn, Ponto, Principal, Prox, Rb, Resumo, Tile, VerPn,
};

/// `BLOCOS`: chave e nome de cada quadro, na ordem padrão.
pub const BLOCOS: [(&str, &str); 14] = [
    ("alertas", "⚠️ Avisos e pendências"),
    ("bi", "📈 Indicadores do mês"),
    ("medidor", "💯 Para onde vai cada R$ 100"),
    ("cards", "🔢 Resumo em números"),
    ("fluxo", "📉 Fluxo do mês"),
    ("meses", "📊 Entradas x saídas (6 meses)"),
    ("categorias", "🏷️ Saídas por categoria"),
    ("plataformas", "🛍️ Entradas por fonte"),
    ("maiores", "💸 Maiores despesas"),
    ("andamento", "✅ Andamento do mês"),
    ("proximos", "📅 Próximos 7 dias"),
    ("todas", "🧾 Contas a pagar (todos os meses)"),
    ("orcamento", "🎯 Orçamento por categoria"),
    ("lojas", "🏪 Onde gastei"),
];
/// `BLOCOS_RESUMO`: os da aba "Resumo"; os outros ficam em "Detalhes".
const RESUMO: [&str; 7] = ["alertas", "bi", "cards", "fluxo", "meses", "medidor", "proximos"];
/// `SO_CELULAR_BLOCOS`: no notebook não aparecem.
pub const SO_CELULAR: [&str; 2] = ["andamento", "todas"];
/// Quantos "Próximos vencimentos" cabem no quadro; o resto vira "+ N — ver todas".
const MAX_PROX: usize = 8;
const CINZA: u32 = 0x94_a3b8;
const ENTRADA: u32 = 0x16_a34a;
const SAIDA: u32 = 0xdc_2626;

fn lista(d: &Dados, chave: &str) -> Vec<String> {
    d.cfg
        .extras
        .get(chave)
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
}

fn ligado(d: &Dados, chave: &str) -> bool {
    d.cfg.extras.get(chave).and_then(Value::as_bool) != Some(false)
}

/// `painelOrdem` sem chaves desconhecidas e com as que faltam no fim (como na abertura do original).
#[must_use]
pub fn ordem(d: &Dados) -> Vec<&'static str> {
    let mut v: Vec<&'static str> =
        lista(d, "painelOrdem").iter().filter_map(|k| BLOCOS.iter().find(|b| b.0 == k).map(|b| b.0)).collect();
    let faltam: Vec<&'static str> = BLOCOS.iter().map(|b| b.0).filter(|k| !v.contains(k)).collect();
    v.extend(faltam);
    v
}

#[must_use]
pub fn visivel(d: &Dados, k: &str) -> bool {
    !SO_CELULAR.contains(&k) && !lista(d, "painelOcultos").iter().any(|x| x == k)
}

fn guardar(d: &mut Dados, chave: &str, v: impl IntoIterator<Item = impl Into<String>>) {
    d.cfg.extras.insert(chave.into(), Value::Array(v.into_iter().map(|k| Value::String(k.into())).collect()));
}

/// ▲ ▼ do "Organizar o Dashboard": troca com o vizinho, pulando os quadros que só existem no celular.
pub fn mover_bloco(d: &mut Dados, k: &str, passo: i32) -> bool {
    let mut seq = ordem(d);
    let Some(i) = seq.iter().position(|x| *x == k) else { return false };
    let mut j = i.checked_add_signed(passo as isize);
    while let Some(x) = j.filter(|x| seq.get(*x).is_some_and(|b| SO_CELULAR.contains(b))) {
        j = x.checked_add_signed(passo as isize);
    }
    let Some(j) = j.filter(|j| *j < seq.len()) else { return false };
    seq.swap(i, j);
    guardar(d, "painelOrdem", seq);
    true
}

/// Caixa de marcar do "Organizar o Dashboard".
pub fn ver_bloco(d: &mut Dados, k: &str, ver: bool) {
    let mut ocultos: Vec<String> = lista(d, "painelOcultos").into_iter().filter(|x| x != k).collect();
    if !ver {
        ocultos.push(k.into());
    }
    guardar(d, "painelOcultos", ocultos);
}

/// "Restaurar dashboard padrão".
pub fn blocos_padrao(d: &mut Dados) {
    guardar(d, "painelOrdem", BLOCOS.iter().map(|b| b.0));
    guardar(d, "painelOcultos", Vec::<String>::new());
}

/// "Bom dia, Ana! ☀️" (ou "Feliz aniversário…" no dia do aniversário de pessoa física).
#[must_use]
pub fn saudacao(d: &Dados, hoje: NaiveDate, hora: u32, nome_windows: &str) -> String {
    let quem = d.cfg.extras.get("nome").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(nome_windows);
    let nome = if quem.is_empty() { String::new() } else { format!(", {quem}") };
    let eu = d.eu.first();
    let nasc = eu.and_then(|e| e.extras.get("nasc")).and_then(Value::as_str).unwrap_or("");
    let pj = eu.and_then(|e| e.extras.get("tipo")).and_then(Value::as_str) == Some("pj");
    if !pj && nasc.len() >= 10 && nasc[5..10] == hoje.format("%m-%d").to_string() {
        format!("Feliz aniversário{nome}! 🎂")
    } else if hora < 12 {
        format!("Bom dia{nome}! ☀️")
    } else if hora < 18 {
        format!("Boa tarde{nome}! 🌤️")
    } else {
        format!("Boa noite{nome}! 🌙")
    }
}

/// "Hoje é segunda-feira, 22 de dezembro de 2026".
#[must_use]
pub fn hoje_txt(hoje: NaiveDate) -> String {
    const SEMANA: [&str; 7] =
        ["segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado", "domingo"];
    format!("Hoje é {}, {}", SEMANA[hoje.weekday().num_days_from_monday() as usize], data_br(hoje, "longa"))
}

/// Uma linha de "Avisos e pendências". `acao`: "ir:tela/vis", "fonte:id", "saldos:AAAA-MM" ou vazio (sem botão).
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    pub icone: String,
    pub texto: String,
    pub botao: &'static str,
    pub acao: String,
}

fn aviso(icone: &str, texto: String, botao: &'static str, acao: &str) -> Aviso {
    Aviso { icone: icone.to_owned(), texto, botao, acao: acao.to_owned() }
}

/// `alertas()`: pendências na ordem do original; sem nenhuma, "Tudo em dia!".
#[must_use]
pub fn avisos(d: &Dados, hoje: NaiveDate, agora: DateTime<Utc>, demo: bool, tem_pin: bool) -> Vec<Aviso> {
    let alerta = d.cfg.alerta;
    let soma_c = |v: &[&fc_core::entidades::Conta]| v.iter().map(|c| c.valor).sum::<Centavos>();
    let mut it = Vec::new();
    if ligado(d, "avVenc") {
        let venc: Vec<_> = d.contas.iter().filter(|c| status_conta(c, hoje, alerta) == StatusConta::Vencida).collect();
        let logo: Vec<_> = d.contas.iter().filter(|c| status_conta(c, hoje, alerta) == StatusConta::Vence).collect();
        if !venc.is_empty() {
            it.push(aviso(
                "🔴",
                format!("{} conta(s) vencida(s) — {}", venc.len(), soma_c(&venc)),
                "Ver",
                "ir:contas/con",
            ));
        }
        if !logo.is_empty() {
            let t = format!("{} conta(s) vencem em até {alerta} dia(s) — {}", logo.len(), soma_c(&logo));
            it.push(aviso("🟠", t, "Ver", "ir:contas/con"));
        }
    }
    let atras: Vec<_> = d.receb.iter().filter(|r| status_receb(r, hoje) == StatusReceb::Atrasado).collect();
    if !atras.is_empty() {
        let soma: Centavos = atras.iter().map(|r| r.valor).sum();
        it.push(aviso("🟡", format!("{} entrada(s) atrasada(s) — {soma}", atras.len()), "Ver", "ir:receb/con"));
    }
    let pend = d.extrato.iter().filter(|l| l.conc.is_none()).count();
    if pend > 0 {
        it.push(aviso(
            "🔗",
            format!("{pend} lançamento(s) do extrato esperando conciliação"),
            "Conciliar",
            "ir:extrato/",
        ));
    }
    if !tem_pin && !demo {
        let t = "Crie um PIN — o app trava e pede o PIN depois de 15 minutos sem uso".to_owned();
        it.push(aviso("🔒", t, "Criar PIN", "ir:config/seguranca"));
    }
    for a in d.aplic.iter().filter(|a| a.meta.is_some_and(|m| m.0 > 0 && super::aplic::saldo(a) >= m)) {
        it.push(aviso("🎯", format!("Meta da {} alcançada: {}", a.nome, super::aplic::saldo(a)), "", ""));
    }
    let mh = AnoMes::de(hoje);
    for p in lembretes_fontes(d, hoje) {
        let t = format!(
            "Lançar {} de {} — previsto para o dia {}",
            p.nome,
            MESES_LONGOS[mh.mes as usize - 1],
            p.lembrete.unwrap_or_default()
        );
        it.push(aviso(p.icone.as_deref().unwrap_or("💰"), t, "Lançar", &format!("fonte:{}", p.id.as_str())));
    }
    if ligado(d, "avOrc") {
        for o in an::orcamentos(d, mh).into_iter().filter(|o| o.pct >= 80.0) {
            let limite = o.cat.limite.unwrap_or_default();
            let estourou = if o.pct >= 100.0 { " — estourou" } else { "" };
            let t = format!("Orçamento de {}: {:.0}% usado ({} de {limite}){estourou}", o.cat.nome, o.pct, o.gasto);
            it.push(aviso(if o.pct >= 100.0 { "🔴" } else { "🟠" }, t, "Ver", "ir:contas/con"));
        }
    }
    if ligado(d, "avNeg") {
        let piso = d.cfg.limite_neg;
        for p in an::previsao_negativa(d, hoje) {
            let fica = if piso.0 == 0 { "negativo".to_owned() } else { format!("abaixo de {piso}") };
            let t = format!(
                "{} fica {fica} em {} ({}), pelas contas previstas",
                p.banco.nome,
                data_br(p.data, "%d/%m/%Y"),
                p.saldo
            );
            it.push(aviso("🔴", t, "Ver", "ir:bancos/con"));
        }
    }
    for x in avisos_extras(d, hoje, agora, demo) {
        let botao = match x.ir {
            "extrato" => "Importar",
            "config/dados" => "Fazer backup",
            _ => "Ver",
        };
        let ir = if x.ir.contains('/') { format!("ir:{}", x.ir) } else { format!("ir:{}/", x.ir) };
        it.push(aviso(x.icone, x.texto, botao, &ir));
    }
    if ligado(d, "avSaldos")
        && let Some(ls) = lembrete_saldos(d, hoje)
    {
        let t = format!(
            "Digite os saldos do fim de {} — falta(m) {} conta(s)/cofrinho(s)",
            MESES_LONGOS[ls.mes.mes as usize - 1],
            ls.faltam
        );
        it.push(aviso("📒", t, "Digitar", &format!("saldos:{:04}-{:02}", ls.mes.ano, ls.mes.mes)));
    }
    if it.is_empty() {
        it.push(aviso("✅", "Tudo em dia! Nenhuma pendência agora.".into(), "", ""));
    }
    it
}

/// `tetoBonito`: teto do eixo = 4 × um passo redondo.
#[must_use]
pub fn teto_bonito(v: f64) -> f64 {
    if v <= 0.0 {
        return 100.0;
    }
    let bruto = v / 4.0;
    let p = 10f64.powf(bruto.log10().floor());
    4.0 * [1.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0]
        .iter()
        .map(|k| k * p)
        .find(|s| *s >= bruto)
        .unwrap_or(bruto)
}

/// `curto`: "1,5 mil", "800".
#[must_use]
pub fn curto(v: f64) -> String {
    if v.abs() >= 1000.0 {
        let t = format!("{:.1}", v / 1000.0).replace('.', ",");
        format!("{} mil", t.strip_suffix(",0").unwrap_or(&t))
    } else {
        format!("{v:.0}")
    }
}

/// ▲/▼ comparado ao mês anterior e o tom (1 bom, -1 ruim, 0 neutro); gastar menos é bom.
#[must_use]
pub fn var_txt(v: Option<f64>, menor_melhor: bool, mes_antes: &str, pontos: bool) -> (String, i32) {
    let Some(d) = v else { return ("— sem mês anterior".into(), 0) };
    if d.abs() < 0.5 {
        return (format!("= igual a {mes_antes}"), 0);
    }
    let bom = if menor_melhor { d < 0.0 } else { d > 0.0 };
    let n = format!("{:.0}", d.abs());
    let un = if !pontos {
        "%"
    } else if n == "1" {
        " ponto"
    } else {
        " pontos"
    };
    (format!("{} {n}{un} vs {mes_antes}", if d > 0.0 { "▲" } else { "▼" }), if bom { 1 } else { -1 })
}

/// Comandos de uma linha (M x y L x y …) para um `Path` do Slint.
fn caminho(pts: impl Iterator<Item = (f64, f64)>) -> String {
    use std::fmt::Write;
    pts.enumerate().fold(String::new(), |mut s, (i, (x, y))| {
        let _ = write!(s, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
        s
    })
}

/// `sparkline`: comandos do caminho (caixa 120 × 34) e onde fica o ponto final (frações da caixa).
#[must_use]
pub fn sparkline(vals: &[f64]) -> (String, f32, f32) {
    let (w, h) = (120.0, 34.0);
    let min = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    #[allow(clippy::cast_precision_loss, reason = "6 meses")]
    let passo = (w - 8.0) / (vals.len().max(2) - 1) as f64;
    let y = |v: f64| h - 4.0 - if (max - min).abs() < f64::EPSILON { 0.5 } else { (v - min) / (max - min) } * (h - 8.0);
    #[allow(clippy::cast_precision_loss, reason = "6 meses")]
    let pts: Vec<(f64, f64)> = vals.iter().enumerate().map(|(i, v)| (4.0 + i as f64 * passo, y(*v))).collect();
    let cmd = caminho(pts.iter().copied());
    let (px, py) = pts.last().copied().unwrap_or_default();
    #[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
    (cmd, (px / w) as f32, (py / h) as f32)
}

#[allow(clippy::many_single_char_names, reason = "a/b = mês atual/anterior, como no app antigo")]
fn tiles(d: &Dados, m: AnoMes) -> Vec<Tile> {
    let ind = an::indicadores(d, m);
    let sr = an::serie_meses(d, m, 6);
    let (a, b) = (ind.atual, ind.anterior);
    let ant = MESES[b.mes.mes as usize - 1];
    let mut v = Vec::new();
    let mut tile = |rot: &str, valor: String, neg: bool, var: (String, i32), serie: Vec<f64>, c: u32| {
        let (spark, px, py) = if serie.is_empty() { (String::new(), 0.0, 0.0) } else { sparkline(&serie) };
        v.push(Tile {
            rot: rot.into(),
            valor: valor.into(),
            neg,
            var: var.0.into(),
            tom: var.1,
            spark: spark.into(),
            cor: cor(c),
            px,
            py,
            extra: SharedString::new(),
            extra_tom: 0,
            medida: -1.0,
            lim: 0.0,
            lim2: 0.0,
        });
    };
    tile(
        "💰 Entradas",
        a.entradas.to_string(),
        false,
        var_txt(ind.var_entradas, false, ant, false),
        sr.iter().map(|x| x.entradas.reais()).collect(),
        ENTRADA,
    );
    tile(
        "🧾 Saídas",
        a.saidas.to_string(),
        false,
        var_txt(ind.var_saidas, true, ant, false),
        sr.iter().map(|x| x.saidas.reais()).collect(),
        SAIDA,
    );
    tile(
        "📌 Sobra do mês",
        a.sobra.to_string(),
        a.sobra.0 < 0,
        var_txt(ind.var_sobra, false, ant, false),
        sr.iter().map(|x| x.sobra.reais()).collect(),
        0x0d_9488,
    );
    let renda = match a.pct {
        None => ("sem entradas no mês".to_owned(), 0),
        Some(_) => var_txt(ind.var_renda, true, ant, true),
    };
    tile(
        "📊 Renda comprometida",
        a.pct.map_or_else(|| "—".into(), |p| format!("{p:.0}%")),
        false,
        renda,
        Vec::new(),
        0,
    );
    if let Some(meta) = ind.meta
        && let Some(t) = v.get_mut(2)
    {
        let ok = a.sobra >= meta;
        t.extra = if ok {
            format!("🎯 Meta {meta}: alcançada")
        } else {
            format!("🎯 Meta {meta}: faltam {}", meta - a.sobra)
        }
        .into();
        t.extra_tom = if ok { 1 } else { -1 };
    }
    if let (Some(p), Some(t)) = (a.pct, v.get_mut(3)) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "porcentagem para a tela")]
        {
            t.medida = p.min(100.0) as f32;
            t.lim = ind.limite as f32;
            t.lim2 = ind.limite2 as f32;
        }
        let (txt, tom) = match ind.zona {
            Some("bom") => (format!("✅ Saudável (até {}%)", ind.limite), 1),
            Some("atencao") => (format!("⚠️ Atenção ({}% a {}%)", ind.limite, ind.limite2), 0),
            _ => (format!("🔴 Apertado (acima de {}%)", ind.limite2), -1),
        };
        t.extra = txt.into();
        t.extra_tom = tom;
    }
    v
}

fn cards(d: &Dados, m: AnoMes) -> Vec<Resumo> {
    let r = an::resumo_mes(d, m);
    let aplic: Centavos = d.aplic.iter().map(super::aplic::saldo).sum();
    let eco = if r.economia.0 > 0 { format!(" · 💰 economizei {}", r.economia) } else { String::new() };
    // a pagar em vermelho, a receber em verde, saldo negativo em vermelho
    let card = |rot: &str, valor: Centavos, det: String, tom: i32| Resumo {
        rotulo: rot.into(),
        valor: valor.to_string().into(),
        detalhe: det.into(),
        dinheiro: true,
        tom: if valor.0 < 0 { 2 } else { tom },
    };
    vec![
        card("⏳ Falta pagar no mês", r.saidas - r.pago, format!("{} de {} já pago{eco}", r.pago, r.saidas), 2),
        card(
            "⏳ Falta receber no mês",
            r.entradas - r.recebido,
            format!("{} de {} já recebido", r.recebido, r.entradas),
            1,
        ),
        if d.cfg.saldo_com_aplic {
            card(
                "🏦 Saldo total",
                r.saldo_bancos + aplic,
                format!("contas {} + cofrinhos e aplicações", r.saldo_bancos),
                0,
            )
        } else {
            card("🏦 Saldo nas contas", r.saldo_bancos, format!("{} conta(s) bancária(s)", r.bancos), 0)
        },
        card("🐷 Cofrinhos e aplicações", aplic, format!("{} cadastrado(s)", r.aplicacoes), 0),
    ]
}

/// O gráfico "Fluxo do mês": linha (caixa 1000 × 1000), marcas do eixo, pontos dos dias com movimento e o texto.
#[derive(Debug, Default, PartialEq)]
pub struct Fluxo {
    pub cmd: String,
    pub eixo: Vec<(f32, String)>,
    pub dias: Vec<(f32, String)>,
    pub pontos: Vec<(f32, f32)>,
    pub zero: f32,
    pub hoje: f32,
    pub fim: Centavos,
    pub negativo: bool,
}

#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "frações para a tela")]
#[allow(clippy::many_single_char_names, reason = "x/y são os eixos do gráfico")]
pub fn fluxo(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Option<Fluxo> {
    let f = an::fluxo_diario(d, m);
    if f.iter().all(|x| x.0.0 == 0) {
        return None;
    }
    let maior = f.iter().map(|x| x.1.reais()).fold(0.0, f64::max);
    let menor = f.iter().map(|x| x.1.reais()).fold(0.0, f64::min);
    let alto = teto_bonito(maior);
    let baixo = if menor < 0.0 { -teto_bonito(-menor) } else { 0.0 };
    let y = |v: f64| (alto - v) / (alto - baixo);
    let n = f.len() as f64;
    let x = |i: usize| (i as f64 + 0.5) / n;
    let mut eixo: Vec<(f32, String)> = Vec::new();
    for v in [alto, 0.0, baixo] {
        if !eixo.iter().any(|e| e.1 == curto(v)) {
            eixo.push((y(v) as f32, curto(v)));
        }
    }
    let cmd = caminho(f.iter().enumerate().map(|(i, p)| (x(i) * 1000.0, y(p.1.reais()) * 1000.0)));
    Some(Fluxo {
        cmd,
        eixo,
        dias: (0..f.len())
            .filter(|i| *i == 0 || (i + 1) % 5 == 0)
            .map(|i| (x(i) as f32, (i + 1).to_string()))
            .collect(),
        pontos: f
            .iter()
            .enumerate()
            .filter(|p| p.1.0.0 != 0)
            .map(|(i, p)| (x(i) as f32, y(p.1.reais()) as f32))
            .collect(),
        zero: y(0.0) as f32,
        hoje: if AnoMes::de(hoje) == m { x(hoje.day0() as usize) as f32 } else { -1.0 },
        fim: f.last().map_or(Centavos::ZERO, |p| p.1),
        negativo: menor < 0.0,
    })
}

/// Fatias da rosca "Para onde vai cada R$ 100": anel com raio externo 47 e interno 33 numa caixa 100 × 100.
#[must_use]
pub fn fatias(d: &Dados, m: AnoMes) -> Vec<(String, f64, String, Option<Color>)> {
    let itens = an::cada_100(d, m);
    let total: f64 = itens.iter().map(|x| x.1.reais()).sum::<f64>().max(0.01);
    let mut acc = 0.0;
    itens
        .into_iter()
        .map(|(nome, v, x100)| {
            let frac = v.reais() / total;
            let cmd = arco(acc, acc + frac);
            acc += frac;
            let c = match nome.as_str() {
                "Sobra" => None,
                "Outras" => Some(cor(CINZA)),
                _ => Some(cor_cat_nome(d, &nome)),
            };
            (nome, x100, cmd, c)
        })
        .collect()
}

fn ponto(frac: f64, r: f64) -> (f64, f64) {
    let t = frac * 2.0 * PI - PI / 2.0;
    (50.0 + r * t.cos(), 50.0 + r * t.sin())
}

/// Caminho de um pedaço do anel entre as frações `a` e `b` da volta (com uma folga pequena entre os pedaços).
fn arco(a: f64, b: f64) -> String {
    if b - a >= 0.999 {
        return format!("{} {}", arco(0.0, 0.5), arco(0.5, 1.0));
    }
    let b = (b - 0.004).max(a);
    let grande = u8::from(b - a > 0.5);
    let (o0, o1, i1, i0) = (ponto(a, 47.0), ponto(b, 47.0), ponto(b, 33.0), ponto(a, 33.0));
    format!(
        "M {:.2} {:.2} A 47 47 0 {grande} 1 {:.2} {:.2} L {:.2} {:.2} A 33 33 0 {grande} 0 {:.2} {:.2} Z",
        o0.0, o0.1, o1.0, o1.1, i1.0, i1.1, i0.0, i0.1
    )
}

/// `corCatNome`: cor da categoria pelo nome (ou pelo nome com o pai), ou cinza.
fn cor_cat_nome(d: &Dados, nome: &str) -> Color {
    d.cats
        .iter()
        .find(|c| c.nome == nome || an::nome_cat(d, Some(&c.id)) == nome)
        .map_or(cor(CINZA), |c| cor_hex(c.cor.as_deref()))
}

fn barras(itens: Vec<(String, Centavos, String, Option<Color>)>) -> Vec<Barra> {
    let max = itens.iter().map(|x| x.1.reais()).fold(0.0, f64::max);
    itens
        .into_iter()
        .map(|(rot, v, det, c)| Barra {
            rot: rot.into(),
            valor: v.to_string().into(),
            det: det.into(),
            tem_cor: c.is_some(),
            cor: c.unwrap_or_default(),
            #[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
            frac: if max > 0.0 { (v.reais() / max) as f32 } else { 0.0 },
        })
        .collect()
}

fn proximos(d: &Dados, hoje: NaiveDate) -> (Vec<Prox>, usize) {
    let todos = an::proximos(d);
    let alerta = d.cfg.alerta;
    let linhas = todos
        .iter()
        .take(MAX_PROX)
        .map(|p| {
            let (sit, tom) = if p.valor.0 < 0 {
                let s = if p.data < hoje {
                    StatusConta::Vencida
                } else if dias(hoje, p.data) <= i64::from(alerta) {
                    StatusConta::Vence
                } else {
                    StatusConta::Aberta
                };
                (format!("{} {}", s.icone(), s.rotulo()), if s == StatusConta::Vencida { -1 } else { 0 })
            } else {
                let s = if p.data < hoje { StatusReceb::Atrasado } else { StatusReceb::Previsto };
                (format!("{} {}", s.icone(), s.rotulo()), 0)
            };
            Prox {
                data: data_br(p.data, "%d/%m/%Y").into(),
                texto: p.texto.as_str().into(),
                valor: p.valor.to_string().into(),
                neg: p.valor.0 < 0,
                sit: sit.into(),
                tom,
            }
        })
        .collect();
    (linhas, todos.len().saturating_sub(MAX_PROX))
}

fn colunas(d: &Dados, m: AnoMes) -> (Vec<Coluna>, Vec<Marca>) {
    let sr: Vec<_> = an::serie_meses(d, m, 6).iter().map(|x| (x.mes, x.entradas, x.saidas)).collect();
    grafico_meses(&sr, m, |x| format!("{}/{:02}", MESES[x.mes as usize - 1], x.ano % 100))
}

/// Colunas de entradas × saídas e as marcas do eixo (Dashboard e Relatório anual); `atual` fica em negrito.
pub fn grafico_meses(
    sr: &[(AnoMes, Centavos, Centavos)],
    atual: AnoMes,
    rotulo: impl Fn(AnoMes) -> String,
) -> (Vec<Coluna>, Vec<Marca>) {
    let max = teto_bonito(sr.iter().flat_map(|x| [x.1.reais(), x.2.reais()]).fold(0.0, f64::max));
    #[allow(clippy::cast_possible_truncation, reason = "frações para a tela")]
    let cols = sr
        .iter()
        .map(|&(mes, e, s)| Coluna {
            rot: rotulo(mes).into(),
            e: (e.reais() / max) as f32,
            s: (s.reais() / max) as f32,
            atual: mes == atual,
            tip: format!("Entradas: {e} · Saídas: {s}").into(),
        })
        .collect();
    let eixo = (0..=4u8)
        .map(|i| Marca { pos: 1.0 - f32::from(i) / 4.0, texto: curto(max * f64::from(i) / 4.0).into() })
        .collect();
    (cols, eixo)
}

/// categorias, fontes, maiores, lojas e orçamentos
type Detalhes = (Vec<Barra>, Vec<Barra>, Vec<Barra>, Vec<Barra>, Vec<Orc>);

fn detalhes(d: &Dados, m: AnoMes) -> Detalhes {
    let cats = an::saidas_por_categoria(d, m)
        .into_iter()
        .map(|g| {
            let c = cor_cat_nome(d, &g.nome);
            (g.nome, g.previsto, format!("Pago: {}", g.realizado), Some(c))
        })
        .collect();
    let fontes = an::entradas_por_fonte(d, m)
        .into_iter()
        .map(|g| {
            let c = d.plats.iter().find(|p| p.nome == g.nome).map_or(cor(CINZA), |p| cor_hex(p.cor.as_deref()));
            (g.nome, g.previsto, format!("Recebido: {}", g.realizado), Some(c))
        })
        .collect();
    let maiores = an::maiores_do_mes(d, m)
        .into_iter()
        .map(|c| {
            let det = format!("{} · vence {}", an::nome_cat(d, c.cat_id.as_ref()), data_br(c.venc, "%d/%m/%Y"));
            (c.desc.clone(), c.valor, det, None)
        })
        .collect();
    let lojas = an::gastos_por_loja(d, &format!("{:04}-{:02}", m.ano, m.mes))
        .into_iter()
        .take(8)
        .map(|(loja, v, n)| (loja, v, format!("{n} compra(s)"), None))
        .collect();
    let orcs = an::orcamentos(d, m)
        .into_iter()
        .map(|o| Orc {
            nome: format!("{} {}", o.cat.icone.as_deref().unwrap_or(""), o.cat.nome).trim().into(),
            txt: format!("{} de {} · {:.0}%", o.gasto, o.cat.limite.unwrap_or_default(), o.pct).into(),
            #[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
            frac: (o.pct.min(100.0) / 100.0) as f32,
            tom: if o.pct >= 100.0 { 2 } else { i32::from(o.pct >= 80.0) },
        })
        .collect();
    (barras(cats), barras(fontes), barras(maiores), barras(lojas), orcs)
}

/// A lista do "Organizar o Dashboard" (no diálogo e em Configurações › Aparência).
pub fn mostrar_blocos(pn: &Pn, d: &Dados) {
    pn.set_blocos(modelo(
        ordem(d)
            .iter()
            .filter(|k| !SO_CELULAR.contains(k))
            .map(|k| ItemBloco {
                k: (*k).into(),
                nome: BLOCOS.iter().find(|b| b.0 == *k).map_or("", |b| b.1).into(),
                ver: visivel(d, k),
            })
            .collect(),
    ));
}

/// A rosca "Para onde vai cada R$ 100" (no Dashboard e no Relatório do mês).
pub fn mostrar_rosca(pn: &Pn, d: &Dados, m: AnoMes) {
    let r = an::resumo_mes(d, m);
    pn.set_rosca_vazia(r.entradas.0 == 0 && r.contas == 0);
    pn.set_rosca_aviso(if r.saidas > r.entradas && r.entradas.0 > 0 {
        format!("⚠️ As contas do mês passam das entradas em {}.", r.saidas - r.entradas).into()
    } else {
        SharedString::new()
    });
    pn.set_fatias(modelo(
        fatias(d, m)
            .into_iter()
            .map(|(nome, x100, cmd, c)| Fatia {
                nome: nome.into(),
                valor: format!("R$\u{a0}{x100:.0}").into(),
                cmd: cmd.into(),
                sobra: c.is_none(),
                cor: c.unwrap_or_default(),
            })
            .collect(),
    ));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let (m, hoje) = (e.mes, e.hoje);
    let pn = ui.global::<Pn>();
    let agora = chrono::Local::now();
    let windows = std::env::var("USERNAME").unwrap_or_default();
    pn.set_ola(saudacao(d, hoje, agora.hour(), &windows).into());
    let (emoji, foto) = crate::telas::config::eu::avatar(d);
    pn.set_avatar_emoji(emoji.into());
    pn.set_tem_foto(foto.is_some());
    pn.set_avatar_foto(foto.unwrap_or_default());
    pn.set_hoje(hoje_txt(hoje).into());
    let favs = super::config::lancar::favoritos(d);
    pn.set_favs(modelo(favs.iter().map(|f| SharedString::from(format!("⚡ {}", f.desc))).collect()));
    let ver = |k: &str| visivel(d, k);
    pn.set_ver(VerPn {
        alertas: ver("alertas"),
        bi: ver("bi"),
        cards: ver("cards"),
        fluxo: ver("fluxo"),
        proximos: ver("proximos"),
        medidor: ver("medidor"),
        meses: ver("meses"),
    });
    let ordem = ordem(d);
    pn.set_bi_primeiro(ordem.iter().position(|k| *k == "bi") < ordem.iter().position(|k| *k == "cards"));
    mostrar_blocos(&pn, d);
    pn.set_detalhes(modelo(
        ordem.iter().filter(|k| !RESUMO.contains(k) && ver(k)).map(|k| SharedString::from(*k)).collect(),
    ));
    let tem_pin = e.sessao.as_ref().is_some_and(crate::acesso::Sessao::tem_pin);
    let av = avisos(d, hoje, agora.with_timezone(&Utc), e.demo, tem_pin);
    pn.set_avisos(modelo(
        av.into_iter()
            .map(|a| AvisoPn {
                icone: a.icone.into(),
                texto: a.texto.into(),
                botao: a.botao.into(),
                acao: a.acao.into(),
            })
            .collect(),
    ));
    pn.set_tiles(modelo(tiles(d, m)));
    pn.set_cards(modelo(cards(d, m)));
    match fluxo(d, m, hoje) {
        Some(f) => {
            pn.set_fluxo_cmd(f.cmd.into());
            pn.set_fluxo_eixo(modelo(f.eixo.into_iter().map(|(pos, t)| Marca { pos, texto: t.into() }).collect()));
            pn.set_fluxo_dias(modelo(f.dias.into_iter().map(|(pos, t)| Marca { pos, texto: t.into() }).collect()));
            pn.set_fluxo_pontos(modelo(f.pontos.into_iter().map(|(x, y)| Ponto { x, y }).collect()));
            pn.set_fluxo_zero(f.zero);
            pn.set_fluxo_hoje(f.hoje);
            pn.set_fluxo_fim(f.fim.to_string().into());
            pn.set_fluxo_fim_neg(f.fim.0 < 0);
            pn.set_fluxo_neg(f.negativo);
            pn.set_fluxo_vazio(false);
        }
        None => pn.set_fluxo_vazio(true),
    }
    mostrar_rosca(&pn, d, m);
    let (prox, mais) = proximos(d, hoje);
    pn.set_proximos(modelo(prox));
    pn.set_prox_mais(i32::try_from(mais).unwrap_or(i32::MAX));
    let (cols, eixo) = colunas(d, m);
    pn.set_meses(modelo(cols));
    pn.set_meses_eixo(modelo(eixo));
    let (cats, fontes, maiores, lojas, orcs) = detalhes(d, m);
    pn.set_categorias(modelo(cats));
    pn.set_fontes(modelo(fontes));
    pn.set_maiores(modelo(maiores));
    pn.set_lojas(modelo(lojas));
    pn.set_orcs(modelo(orcs));
}

/// O botão de um aviso: abre a tela, lança a fonte do mês ou vai digitar os saldos.
fn acao(ui: &Principal, estado: &Estado, acao: &str) {
    let Some((tipo, resto)) = acao.split_once(':') else { return };
    match tipo {
        "ir" => {
            let (tela, vis) = resto.split_once('/').unwrap_or((resto, ""));
            ui.invoke_ir_para(tela.into(), vis.into());
        }
        "saldos" => {
            if let Ok(m) = resto.parse::<AnoMes>() {
                estado.borrow_mut().mes = m;
            }
            ui.invoke_ir_para("saldos".into(), SharedString::new());
        }
        "fonte" => {
            let (nome, data, desc) = {
                let mut e = estado.borrow_mut();
                let hoje = e.hoje;
                e.mes = AnoMes::de(hoje);
                let Some(p) = e.dados.plats.iter().find(|p| p.id.as_str() == resto) else { return };
                let mes = e.mes;
                let data = super::contas::data_no_dia(&e.dados, hoje, mes, p.lembrete);
                (p.nome.clone(), data, format!("{} de {}", p.nome, MESES_LONGOS[mes.mes as usize - 1]))
            };
            ui.invoke_ir_para("receb".into(), "cad".into());
            let rb = ui.global::<Rb>();
            let fontes: Vec<SharedString> = slint::Model::iter(&rb.get_fontes()).collect();
            if let Some(i) = fontes.iter().position(|f| f.as_str() == nome || f.ends_with(&format!(" {nome}"))) {
                rb.set_fonte(i32::try_from(i).unwrap_or(0));
            }
            rb.set_data(data_br(data, "%d/%m/%Y").into());
            rb.set_desc(desc.into());
        }
        _ => {}
    }
}

/// Um ⚡ favorito: com valor lança paga hoje (com "Desfazer"); sem valor abre a conta nova preenchida.
fn favorito(ui: &Principal, estado: &Estado, i: i32) {
    use super::config::lancar;
    let mut e = estado.borrow_mut();
    let Some(f) = usize::try_from(i).ok().and_then(|i| lancar::favoritos(&e.dados).into_iter().nth(i)) else { return };
    let hoje = e.hoje;
    let Some(novo) = lancar::lancar_fav(&mut e.dados, &f, crate::acesso::novo_id(), hoje) else {
        drop(e);
        ui.invoke_ir_para("contas".into(), "cad".into());
        super::contas::preencher_nova(ui, &estado.borrow(), &f.desc, f.cat.as_ref(), f.banco.as_ref());
        return;
    };
    gravar(ui, &mut e);
    crate::servicos::tocar(&e.dados, crate::servicos::Som::Pago);
    drop(e);
    let (fraca, est) = (ui.as_weak(), estado.clone());
    let valor = f.valor.unwrap_or_default();
    crate::servicos::avisar_com(ui, &format!("⚡ {} lançada e paga hoje ({valor})", f.desc), "Desfazer", move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.dados.contas.retain(|c| c.id != novo);
        gravar(&ui, &mut e);
        crate::servicos::avisar(&ui, "Desfeito");
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pn = ui.global::<Pn>();
    let fraca = ui.as_weak();
    pn.on_ir(move |tela, vis| {
        if let Some(ui) = fraca.upgrade() {
            ui.invoke_ir_para(tela, vis);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pn.on_fav(move |i| {
        if let Some(ui) = fraca.upgrade() {
            favorito(&ui, &est, i);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pn.on_acao(move |a| {
        if let Some(ui) = fraca.upgrade() {
            acao(&ui, &est, &a);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pn.on_bloco_ver(move |k, ver| {
        if let Some(ui) = fraca.upgrade() {
            let mut e = est.borrow_mut();
            ver_bloco(&mut e.dados, &k, ver);
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pn.on_bloco_mover(move |k, passo| {
        if let Some(ui) = fraca.upgrade() {
            let mut e = est.borrow_mut();
            if mover_bloco(&mut e.dados, &k, passo) {
                gravar(&ui, &mut e);
            }
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pn.on_blocos_padrao(move || {
        if let Some(ui) = fraca.upgrade() {
            blocos_padrao(&mut est.borrow_mut().dados);
            gravar(&ui, &mut est.borrow_mut());
            crate::servicos::avisar(&ui, "🧩 Dashboard padrão restaurado");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eixo_redondo_e_numero_curto() {
        assert!((teto_bonito(0.0) - 100.0).abs() < 1e-9);
        assert!((teto_bonito(9_200.0) - 10_000.0).abs() < 1e-6);
        assert!((teto_bonito(1_850.0) - 2_000.0).abs() < 1e-6);
        assert_eq!(curto(1_500.0), "1,5 mil");
        assert_eq!(curto(10_000.0), "10 mil");
        assert_eq!(curto(-2_500.0), "-2,5 mil");
        assert_eq!(curto(800.0), "800");
    }

    #[test]
    fn variacao_em_palavras() {
        assert_eq!(var_txt(None, false, "nov", false), ("— sem mês anterior".into(), 0));
        assert_eq!(var_txt(Some(0.2), false, "nov", false), ("= igual a nov".into(), 0));
        assert_eq!(var_txt(Some(12.4), true, "nov", false), ("▲ 12% vs nov".into(), -1));
        assert_eq!(var_txt(Some(-1.0), true, "nov", true), ("▼ 1 ponto vs nov".into(), 1));
    }

    #[test]
    fn ordem_completa_e_ocultos() {
        let mut d = Dados::default();
        d.cfg.extras.insert("painelOrdem".into(), serde_json::json!(["cards", "xyz", "alertas"]));
        d.cfg.extras.insert("painelOcultos".into(), serde_json::json!(["lojas"]));
        let o = ordem(&d);
        assert_eq!(&o[..2], ["cards", "alertas"]);
        assert_eq!(o.len(), BLOCOS.len());
        assert!(!visivel(&d, "lojas") && !visivel(&d, "todas") && visivel(&d, "bi"));
    }

    #[test]
    fn organizar_blocos() {
        let mut d = Dados::default();
        // "andamento" (só celular) fica entre "maiores" e "proximos": o ▼ de "maiores" pula ele
        assert!(mover_bloco(&mut d, "maiores", 1));
        let o = ordem(&d);
        assert_eq!(&o[8..11], &["proximos", "andamento", "maiores"]);
        assert!(!mover_bloco(&mut d, "alertas", -1), "o primeiro não sobe");
        assert!(!mover_bloco(&mut d, "lojas", 1), "o último não desce");
        ver_bloco(&mut d, "bi", false);
        ver_bloco(&mut d, "bi", false);
        assert!(!visivel(&d, "bi"));
        assert_eq!(lista(&d, "painelOcultos"), ["bi"]);
        ver_bloco(&mut d, "bi", true);
        assert!(visivel(&d, "bi"));
        blocos_padrao(&mut d);
        assert_eq!(ordem(&d), BLOCOS.map(|b| b.0));
    }

    #[test]
    fn rosca_fecha_a_volta() {
        // um pedaço só = volta inteira em duas metades
        assert_eq!(arco(0.0, 1.0).matches('M').count(), 2);
        assert!(arco(0.0, 0.25).starts_with("M 50.00 3.00"));
    }

    #[test]
    fn saudacao_pela_hora_e_aniversario() {
        let mut d = Dados::default();
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 22).expect("data");
        assert_eq!(saudacao(&d, hoje, 9, "Ana"), "Bom dia, Ana! ☀️");
        assert_eq!(saudacao(&d, hoje, 20, ""), "Boa noite! 🌙");
        let mut eu = fc_core::entidades::Eu::default();
        eu.extras.insert("nasc".into(), Value::String("1990-12-22".into()));
        d.eu.push(eu);
        assert_eq!(saudacao(&d, hoje, 15, "Ana"), "Feliz aniversário, Ana! 🎂");
        assert_eq!(hoje_txt(hoje), "Hoje é terça-feira, 22 de dezembro de 2026");
    }
}
