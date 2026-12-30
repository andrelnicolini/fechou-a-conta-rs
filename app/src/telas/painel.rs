//! Tela "Dashboard" (`renderPainel2`, notebook, refeita a partir do saldo): um só desenho, sem opções. Os avisos, quanto
//! tenho e com quanto fecho o mês e os quadros do mês. Os gráficos do Relatório do mês também são feitos aqui.

use std::f64::consts::PI;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use fc_core::data::{AnoMes, MESES, MESES_LONGOS, add_dias, data_br, dias as dias_entre};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_core::regras::avisos::{avisos_extras, lembrete_saldos, lembretes_fontes};
use fc_core::regras::conciliacao::saldo_real;
use fc_core::regras::lancamentos::{StatusConta, StatusReceb, status_conta, status_receb};
use fc_core::regras::pagamento::{Diferenca, pagar as pagar_conta};
use serde_json::Value;
use slint::{Color, ComponentHandle, SharedString};

use super::comum::{self, cor, cor_hex, modelo, quantas};
use super::detalhe::chave;
use super::planejar::{agenda, metas};
use super::{pagar, saldos};
use crate::estado::{AppEstado, Estado};
use crate::{
    AvisoPn, Barra, Coluna, ComissaoPn, ContaPn, DiaPn, Fatia, GastoPn, Marca, Orc, Pn, Principal, Rb, Resumo, TotalPn,
};

/// A cor do que não tem categoria nem fonte.
const CINZA: u32 = 0x94_a3b8;

fn ligado(d: &Dados, chave: &str) -> bool {
    d.cfg.extras.get(chave).and_then(Value::as_bool) != Some(false)
}

/// Uma linha de "Para fazer hoje". `valor` fica numa coluna só dele ("" = não tem). `acao`: "ir:tela/vis", "pagar:id",
/// "vencidas:", "fonte:id", "saldos:AAAA-MM" ou vazio (sem botão).
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    pub icone: String,
    pub texto: String,
    pub valor: String,
    pub botao: &'static str,
    pub acao: String,
}

fn aviso(icone: &str, texto: String, botao: &'static str, acao: &str) -> Aviso {
    Aviso { icone: icone.to_owned(), texto, valor: String::new(), botao, acao: acao.to_owned() }
}

/// `alertas()`: pendências na ordem do original; sem nenhuma, "Tudo em dia!".
#[must_use]
#[allow(clippy::too_many_lines, reason = "uma lista de avisos, na ordem em que aparecem")]
pub fn avisos(d: &Dados, hoje: NaiveDate, agora: DateTime<Utc>, demo: bool, tem_pin: bool) -> Vec<Aviso> {
    let alerta = d.cfg.alerta;
    let soma_c = |v: &[&fc_core::entidades::Conta]| v.iter().map(|c| c.valor).sum::<Centavos>();
    // uma só já abre a janela de pagar; várias, a lista delas
    let pagar = |v: &[&fc_core::entidades::Conta], lista: &str| match v {
        [c] => format!("pagar:{}", c.id.as_str()),
        _ => lista.to_owned(),
    };
    let mut it = Vec::new();
    if ligado(d, "avVenc") {
        let venc: Vec<_> = d.contas.iter().filter(|c| status_conta(c, hoje, alerta) == StatusConta::Vencida).collect();
        let logo: Vec<_> = d.contas.iter().filter(|c| status_conta(c, hoje, alerta) == StatusConta::Vence).collect();
        if !venc.is_empty() {
            let t = quantas(venc.len(), "conta vencida", "contas vencidas");
            let mut a = aviso("🔴", t, "Pagar", &pagar(&venc, "vencidas:"));
            a.valor = soma_c(&venc).to_string();
            it.push(a);
        }
        if !logo.is_empty() {
            let dias = quantas(usize::try_from(alerta).unwrap_or(0), "dia", "dias");
            let t = format!("{} em até {dias}", quantas(logo.len(), "conta vence", "contas vencem"));
            let mut a = aviso("🟠", t, "Pagar", &pagar(&logo, "ir:contas/proximas"));
            a.valor = soma_c(&logo).to_string();
            it.push(a);
        }
    }
    let atras: Vec<_> = d.receb.iter().filter(|r| status_receb(r, hoje) == StatusReceb::Atrasado).collect();
    if !atras.is_empty() {
        let soma: Centavos = atras.iter().map(|r| r.valor).sum();
        let t = quantas(atras.len(), "entrada atrasada", "entradas atrasadas");
        let mut a = aviso("🟡", t, "Ver", "ir:receb/con");
        a.valor = soma.to_string();
        it.push(a);
    }
    let dobro = super::transferir::aviso_repetidas(d);
    if !dobro.is_empty() {
        it.push(aviso("🔁", dobro, "Ver", "ir:receb/con"));
    }
    let dobro = super::aplic::aviso_dobradas(d);
    if !dobro.is_empty() {
        it.push(aviso("📈", dobro, "Ver", "ir:aplic/con"));
    }
    let pend = d.extrato.iter().filter(|l| l.conc.is_none()).count();
    if pend > 0 {
        it.push(aviso(
            "🔗",
            quantas(pend, "lançamento do extrato para conferir", "lançamentos do extrato para conferir"),
            "Conciliar",
            "ir:extrato/",
        ));
    }
    if !tem_pin && !demo {
        let t = "Crie um PIN para o app travar sozinho".to_owned();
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
        let por_banco = an::previsao_negativa(d, hoje);
        // o dinheiro todo junto: conta as que ainda não têm banco
        if por_banco.is_empty()
            && let Some((dia, saldo)) = super::planejar::agenda::aperto(d, hoje)
        {
            let t = format!("O dinheiro aperta em {}: o saldo previsto fica em {saldo}", comum::dia(dia));
            it.push(aviso("🔴", t, "Ver", "ir:planejar/previsao"));
        }
        for p in por_banco {
            let fica = if piso.0 == 0 { "negativo".to_owned() } else { format!("abaixo de {piso}") };
            let t =
                format!("{} fica {fica} em {} ({}), pelas contas previstas", p.banco.nome, comum::dia(p.data), p.saldo);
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
    if ligado(d, "avSaldos") {
        it.extend(avisos_saldos(d, hoje));
    }
    if it.is_empty() {
        it.push(aviso("✅", "Tudo em dia! Nenhuma pendência agora.".into(), "", ""));
    }
    it
}

/// As contas que não batem com o banco e as que ainda estão sem saldo digitado (até o dia 5, também no mês que passou).
fn avisos_saldos(d: &Dados, hoje: NaiveDate) -> Vec<Aviso> {
    let mh = AnoMes::de(hoje);
    let ir = |m: AnoMes| format!("saldos:{:04}-{:02}", m.ano, m.mes);
    let contas = |m| {
        let ativa = |i: &saldos::Item| an::bancos_ativos(d).any(|b| b.id == i.id);
        saldos::contas(d, m, hoje).into_iter().filter(ativa).collect::<Vec<_>>()
    };
    let mut it = Vec::new();
    for m in [mh.somar(-1), mh].into_iter().filter(|m| *m == mh || hoje.day() <= 5) {
        for i in contas(m).iter().filter(|i| i.diferenca().is_some_and(|v| v.0 != 0)) {
            let falta = saldos::situacao(i).0.replacen('F', "f", 1);
            let quando = if m == mh { String::new() } else { format!(" em {}", comum::dia(i.em)) };
            it.push(aviso("🏦", format!("{} não bate{quando}: {falta}", i.nome), "Ver", &ir(m)));
        }
    }
    let sem = contas(mh).iter().filter(|i| i.saldo.is_none()).count();
    if let Some(ls) = lembrete_saldos(d, hoje) {
        let mes = MESES_LONGOS[ls.mes.mes as usize - 1];
        let t = format!("Digite os saldos do fim de {mes}: {}", quantas(ls.faltam, "ainda falta", "ainda faltam"));
        it.push(aviso("📒", t, "Digitar", &ir(ls.mes)));
    } else if sem > 0 {
        it.push(aviso(
            "📒",
            quantas(sem, "conta sem o saldo do banco digitado", "contas sem o saldo do banco digitado"),
            "Digitar",
            &ir(mh),
        ));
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

/// `curto`: "R$ 1,5 mil", "R$ 800".
#[must_use]
pub fn curto(v: f64) -> String {
    let (sinal, v) = (if v <= -0.5 { "-" } else { "" }, v.abs());
    if v >= 1000.0 {
        let t = format!("{:.1}", v / 1000.0).replace('.', ",");
        format!("{sinal}R$\u{a0}{} mil", t.strip_suffix(",0").unwrap_or(&t))
    } else {
        format!("{sinal}R$\u{a0}{v:.0}")
    }
}

/// Comandos de uma linha (M x y L x y …) para um `Path` do Slint.
pub fn caminho(pts: impl Iterator<Item = (f64, f64)>) -> String {
    use std::fmt::Write;
    pts.enumerate().fold(String::new(), |mut s, (i, (x, y))| {
        let _ = write!(s, "{}{x:.1} {y:.1}", if i == 0 { "M" } else { " L" });
        s
    })
}

/// Quanto dinheiro há no fim do dia `x`: até hoje, o que há mesmo nas contas; depois, também o que falta pagar e
/// receber até lá (o atrasado inclusive). Com as aplicações, se assim está nas configurações.
pub fn saldo_no_dia(d: &Dados, x: NaiveDate, hoje: NaiveDate) -> Centavos {
    let bancos: Centavos = an::bancos_ativos(d).map(|b| saldo_real(d, b, x.min(hoje), hoje)).sum();
    let aplic: Centavos = if d.cfg.saldo_com_aplic {
        d.aplic.iter().map(|a| super::aplic::saldo_em(a, x.min(hoje))).sum()
    } else {
        Centavos::ZERO
    };
    let previsto = if x > hoje { em_aberto(d, None, x).falta() } else { Centavos::ZERO };
    bancos + aplic + previsto
}

/// O que falta pagar e receber, com quantas contas e entradas. As comissões ficam à parte, como no calendário: no banco
/// entra o saque delas.
#[derive(Default)]
struct EmAberto {
    comissoes: Centavos,
    pagar: Centavos,
    receber: Centavos,
    contas: usize,
    entradas: usize,
}

impl EmAberto {
    fn falta(&self) -> Centavos {
        self.receber - self.pagar
    }
}

/// Em aberto com data entre `de` (`None`: desde sempre) e `ate`.
fn em_aberto(d: &Dados, de: Option<NaiveDate>, ate: NaiveDate) -> EmAberto {
    let ok = |x: NaiveDate| x <= ate && de.is_none_or(|a| x >= a);
    let mut r = EmAberto::default();
    for c in d.contas.iter().filter(|c| !c.paga && ok(c.venc)) {
        r.pagar += c.valor;
        r.contas += 1;
    }
    for x in d.receb.iter().filter(|x| !x.recebido && ok(x.data)) {
        if x.comissao == Some(true) {
            r.comissoes += x.valor;
            continue;
        }
        r.receber += x.valor;
        r.entradas += 1;
    }
    r
}

/// Os cartões de cima: o que tenho − o que falta pagar + o que falta receber = com quanto fecho o mês. Num mês que já
/// passou, com quanto comecei e terminei; num que ainda não chegou, com quanto devo começar.
fn cards(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<Resumo> {
    let card = |rot: &str, valor: Centavos, det: String, tom: i32, abre: SharedString| Resumo {
        rotulo: rot.into(),
        valor: valor.to_string().into(),
        detalhe: det.into(),
        dinheiro: true,
        tom: if valor.0 < 0 { 2 } else { tom },
        abre,
    };
    let (d1, d2) = an::faixa_mes(&d.cfg, m);
    let aplic: Centavos = d.aplic.iter().map(super::aplic::saldo).sum();
    let onde = match (d.cfg.saldo_com_aplic, aplic.0) {
        (_, 0) => format!("em {}", quantas(an::bancos_ativos(d).count(), "conta", "contas")),
        (true, _) => format!("com {aplic} aplicados"),
        (false, _) => format!("+ {aplic} aplicados"),
    };
    let antes = saldo_no_dia(d, add_dias(d1, -1), hoje);
    if d2 < hoje {
        let r = an::resumo_mes(d, m);
        // as comissões à parte, como em "Entrou e saiu por dia"
        let soma = |comissao: bool, tudo: bool| -> Centavos {
            let do_mes = d.receb.iter().filter(|x| an::no_mes(&d.cfg, x.data, m));
            do_mes.filter(|x| (x.comissao == Some(true)) == comissao && (tudo || x.recebido)).map(|x| x.valor).sum()
        };
        let (recebi, comissoes) = (soma(false, false), soma(true, false));
        let aberto = |v: Centavos, o_que: &str| if v.0 > 0 { format!("{v} {o_que}") } else { String::new() };
        return vec![
            card("💰 Comecei o mês com", antes, String::new(), 0, chave("tenho", "", &add_dias(d1, -1).to_string())),
            card("🧾 Paguei", r.pago, aberto(r.saidas - r.pago, "ainda em aberto"), 2, chave("pago", m, "")),
            card(
                "💵 Recebi",
                recebi,
                match soma(false, true) - recebi {
                    Centavos(0) if comissoes.0 > 0 => format!("mais {comissoes} em comissões"),
                    falta => aberto(falta, "ainda a receber"),
                },
                1,
                chave("recebi", m, ""),
            ),
            card(
                "🎯 Terminei o mês com",
                saldo_no_dia(d, d2, hoje),
                String::new(),
                0,
                chave("tenho", "", &d2.to_string()),
            ),
        ];
    }
    let futuro = d1 > hoje;
    let tenho = if futuro { antes } else { saldo_no_dia(d, hoje, hoje) };
    let janela = format!("{}..{d2}", if futuro { d1.to_string() } else { String::new() });
    let falta = em_aberto(d, futuro.then_some(d1), d2);
    let velho = if futuro { EmAberto::default() } else { em_aberto(d, None, add_dias(d1, -1)) };
    let det = |n: usize, uma: &str, varias: &str, velho: Centavos| {
        if n == 0 {
            return "nada neste mês".to_owned();
        }
        let fim = if velho.0 > 0 { format!(" · {velho} em atraso") } else { " neste mês".to_owned() };
        quantas(n, uma, varias) + &fim
    };
    vec![
        if futuro {
            card(
                "💰 Devo começar o mês com",
                tenho,
                "pelo que falta pagar e receber até lá".into(),
                0,
                SharedString::new(),
            )
        } else {
            card("💰 Tenho hoje", tenho, onde, 0, chave("tenho", "", &hoje.to_string()))
        },
        card(
            "⏳ Falta pagar",
            falta.pagar,
            det(falta.contas, "conta", "contas", velho.pagar),
            2,
            chave("falta-pagar", "", &janela),
        ),
        card(
            "⏳ Falta receber",
            falta.receber,
            det(falta.entradas, "entrada", "entradas", velho.receber),
            1,
            chave("falta-receber", "", &janela),
        ),
        card(
            "🎯 Fecho o mês com",
            tenho + falta.falta(),
            {
                let v = tenho + falta.falta() - antes;
                let como = if v.0 < 0 { "a menos" } else { "a mais" };
                match falta.comissoes {
                    Centavos(0) => format!("{} {como} do que no começo", v.abs()),
                    c => format!("mais {c} em comissões a receber"),
                }
            },
            0,
            chave("fecho", "", &janela),
        ),
    ]
}

/// A linha do saldo dia a dia, numa caixa de 1000 × 1000: a linha até hoje, a prevista e a área embaixo da primeira.
#[derive(Debug, Default, PartialEq)]
pub struct Fluxo {
    pub cmd: String,
    pub previsto: String,
    pub area: String,
    pub eixo: Vec<(f32, String)>,
    /// Onde fica hoje (frações da largura e da altura) e o saldo do dia; `None` noutro mês.
    pub hoje: Option<(f32, f32, Centavos)>,
    pub fim: Centavos,
    /// O primeiro dia, de hoje em diante, em que o dinheiro acaba, e quanto falta.
    pub acaba: Option<(NaiveDate, Centavos)>,
}

#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "frações para a tela")]
#[allow(clippy::many_single_char_names, reason = "x/y são os eixos do gráfico")]
pub fn fluxo(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Option<Fluxo> {
    let (d1, d2) = an::faixa_mes(&d.cfg, m);
    let datas: Vec<NaiveDate> = d1.iter_days().take_while(|x| *x <= d2).collect();
    // o saldo no fim de cada dia
    let f: Vec<Centavos> = datas
        .iter()
        .map(|x| {
            let aberto = if *x == d2 && d2 == hoje { em_aberto(d, None, d2).falta() } else { Centavos::ZERO };
            saldo_no_dia(d, *x, hoje) + aberto
        })
        .collect();
    if f.iter().all(|x| x.0 == 0) {
        return None;
    }
    let maior = f.iter().map(|x| x.reais()).fold(0.0, f64::max);
    let menor = f.iter().map(|x| x.reais()).fold(0.0, f64::min);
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
    let pts: Vec<(f64, f64)> = f.iter().enumerate().map(|(i, p)| (x(i) * 1000.0, y(p.reais()) * 1000.0)).collect();
    let i_hoje = datas.iter().position(|x| *x == hoje);
    let ate = i_hoje.unwrap_or(pts.len() - 1);
    let base = [(pts[ate].0, y(0.0) * 1000.0), (pts[0].0, y(0.0) * 1000.0)];
    Some(Fluxo {
        cmd: caminho(pts[..=ate].iter().copied()),
        previsto: if ate + 1 < pts.len() { caminho(pts[ate..].iter().copied()) } else { String::new() },
        area: caminho(pts[..=ate].iter().copied().chain(base)) + " Z",
        eixo,
        hoje: i_hoje.map(|i| (x(i) as f32, y(f[i].reais()) as f32, f[i])),
        fim: f.last().copied().unwrap_or(Centavos::ZERO),
        acaba: datas.iter().zip(&f).find(|(x, p)| **x >= hoje && p.0 < 0).map(|(x, p)| (*x, -*p)),
    })
}

/// O que entrou e o que saiu de `de` até `ate`: até hoje, só o que já foi recebido ou pago; depois, o previsto. Sem as
/// comissões: no banco entra o saque delas.
fn moveu(
    l: &[(NaiveDate, agenda::Item, bool)],
    de: NaiveDate,
    ate: NaiveDate,
    hoje: NaiveDate,
) -> (Centavos, Centavos) {
    let soma = |tipo: i32| -> Centavos {
        l.iter()
            .filter(|(x, i, aberto)| i.tipo == tipo && (de..=ate).contains(x) && (!aberto || *x > hoje))
            .map(|x| x.1.valor)
            .sum()
    };
    (soma(1), soma(0))
}

/// "+8%", "-12%" ou "igual"; nada quando não havia com o que comparar.
fn diferenca(agora: Centavos, antes: Centavos) -> String {
    if antes.0 <= 0 {
        return String::new();
    }
    let p = ((agora.reais() / antes.reais() - 1.0) * 100.0).round();
    if p == 0.0 { "igual".into() } else { format!("{p:+.0}%") }
}

/// 1 quando a diferença é boa, 2 quando é ruim, 0 quando não há: receber mais é bom, gastar mais é ruim.
fn tom_dif(agora: Centavos, antes: Centavos, mais_e_bom: bool) -> i32 {
    match diferenca(agora, antes).chars().next() {
        Some('+') if mais_e_bom => 1,
        Some('-') if !mais_e_bom => 1,
        Some('+' | '-') => 2,
        _ => 0,
    }
}

/// "Entrou e saiu por dia": os totais comparados com o mês passado (o mês em curso, até o mesmo dia) e as barras.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "frações para a tela")]
fn mostrar_dias(pn: &Pn, d: &Dados, m: AnoMes, hoje: NaiveDate) {
    let l = agenda::itens(d, hoje);
    let (d1, d2) = an::faixa_mes(&d.cfg, m);
    let (a1, a2) = an::faixa_mes(&d.cfg, m.somar(-1));
    let em_curso = (d1..=d2).contains(&hoje);
    let ate = if em_curso { hoje } else { d2 };
    let agora = moveu(&l, d1, ate, hoje);
    let antes = moveu(&l, a1, if em_curso { add_dias(a1, dias_entre(d1, hoje)).min(a2) } else { a2 }, hoje);
    let futuro = d1 > hoje;
    let total = |rot: &str, v: Centavos, a: Centavos, mais_e_bom| TotalPn {
        rot: rot.into(),
        valor: v.to_string().into(),
        dif: diferenca(v, a).into(),
        tom: tom_dif(v, a, mais_e_bom),
    };
    pn.set_totais(modelo(vec![
        total(if futuro { "Deve entrar" } else { "Entrou" }, agora.0, antes.0, true),
        total(if futuro { "Deve sair" } else { "Saiu" }, agora.1, antes.1, false),
    ]));
    let mes = MESES_LONGOS[m.somar(-1).mes as usize - 1];
    pn.set_comparado(
        match (antes, em_curso) {
            ((Centavos(0), Centavos(0)), _) => String::new(),
            (_, true) => format!("comparado com {mes} até o mesmo dia"),
            _ => format!("comparado com {mes}"),
        }
        .into(),
    );
    let dias: Vec<_> = d1.iter_days().take_while(|x| *x <= d2).map(|x| (x, moveu(&l, x, x, hoje))).collect();
    let teto = |f: fn(&(Centavos, Centavos)) -> Centavos| {
        let v = dias.iter().map(|x| f(&x.1).reais()).fold(0.0, f64::max);
        if v > 0.0 { teto_bonito(v) } else { 0.0 }
    };
    let (alto, baixo) = (teto(|v| v.0), teto(|v| v.1));
    let caixa = if alto + baixo > 0.0 { alto + baixo } else { 1.0 };
    pn.set_dias_zero((alto / caixa) as f32);
    // uma ponta muito curta não tem lugar para o número dela
    let pontas = [(0.0, alto, curto(alto)), (alto / caixa, 1.0, curto(0.0)), (1.0, baixo, curto(-baixo))];
    let cabe = |v: f64, i: usize| i == 1 || v / caixa > 0.12;
    pn.set_dias_eixo(modelo(
        pontas
            .into_iter()
            .enumerate()
            .filter(|(i, x)| cabe(x.1, *i))
            .map(|(_, (pos, _, t))| Marca { pos: pos as f32, texto: t.into() })
            .collect(),
    ));
    let n = dias.len() as f64;
    pn.set_dias_rot(modelo(
        dias.iter()
            .enumerate()
            .filter(|(i, _)| *i == 0 || (i + 1) % 5 == 0)
            .map(|(i, x)| Marca { pos: ((i as f64 + 0.5) / n) as f32, texto: x.0.day().to_string().into() })
            .collect(),
    ));
    pn.set_dias(modelo(
        dias.into_iter()
            .map(|(x, (e, s))| DiaPn {
                e: (e.reais() / caixa) as f32,
                s: (s.reais() / caixa) as f32,
                previsto: x > hoje,
                tip: format!("{}: entrou {e}, saiu {s}", data_br(x)).into(),
                chave: if e.0 + s.0 == 0 { SharedString::new() } else { chave("dia", "", &data_br(x)) },
            })
            .collect(),
    ));
}

/// "Onde foi o dinheiro": as cinco maiores categorias e o resto junto, com a diferença para o mês passado.
fn gastos(d: &Dados, m: AnoMes) -> Vec<GastoPn> {
    let antes = an::saidas_por_categoria(d, m.somar(-1));
    let antes_de = |nome: &str| antes.iter().find(|g| g.nome == nome).map_or(Centavos::ZERO, |g| g.previsto);
    let mut l: Vec<(String, Centavos, Centavos)> =
        an::saidas_por_categoria(d, m).into_iter().map(|g| (g.nome.clone(), g.previsto, antes_de(&g.nome))).collect();
    if l.len() > 6 {
        let resto = l.split_off(5);
        let maiores: Centavos = l.iter().map(|x| x.2).sum();
        let outras = antes.iter().map(|g| g.previsto).sum::<Centavos>() - maiores;
        l.push(("Outras".into(), resto.iter().map(|x| x.1).sum(), outras));
    }
    let resto = l.len() == 6 && l[5].0 == "Outras";
    let max = l.iter().map(|x| x.1.reais()).fold(0.01, f64::max);
    l.into_iter()
        .enumerate()
        .map(|(i, (nome, v, a))| {
            let cat = d.cats.iter().find(|c| c.nome == nome || an::nome_cat(d, Some(&c.id)) == nome);
            GastoPn {
                chave: chave(if resto && i == 5 { "outras" } else { "cat" }, m, &nome),
                icone: cat.and_then(|c| c.icone.as_deref()).unwrap_or_default().into(),
                cor: cor_cat_nome(d, &nome),
                valor: v.to_string().into(),
                #[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
                frac: (v.reais() / max).clamp(0.0, 1.0) as f32,
                dif: diferenca(v, a).into(),
                tom: tom_dif(v, a, false),
                nome: nome.into(),
            }
        })
        .collect()
}

/// "Bancos e cartões": os cartões com mais limite usado e as contas com mais dinheiro, no que cabe no quadro. O texto diz
/// o que ficou de fora.
fn bancos_e_cartoes(d: &Dados, m: AnoMes, hoje: NaiveDate) -> (Vec<ContaPn>, String) {
    let mut cartoes: Vec<ContaPn> = super::cartoes::faturas(d, m)
        .into_iter()
        .map(|c| ContaPn {
            nome: format!("💳 Fatura {}", c.nome).into(),
            valor: c.valor,
            cartao: true,
            pct: c.pct / 100.0,
            ..ContaPn::default()
        })
        .collect();
    cartoes.sort_by(|a, b| b.pct.total_cmp(&a.pct));
    let mut bancos: Vec<_> = an::bancos_ativos(d).map(|b| (b, saldo_real(d, b, hoje, hoje))).collect();
    bancos.sort_by_key(|x| std::cmp::Reverse(x.1));
    let (nc, nb) = (cartoes.len(), bancos.len());
    let ficam = nc.min(6 - nb.min(4));
    cartoes.truncate(ficam);
    bancos.truncate(6 - ficam);
    let fora = [(nb - bancos.len(), "conta", "contas"), (nc - cartoes.len(), "cartão", "cartões")];
    let fora: Vec<String> = fora.iter().filter(|x| x.0 > 0).map(|x| quantas(x.0, x.1, x.2)).collect();
    let linhas = bancos.into_iter().map(|(b, v)| ContaPn {
        nome: b.nome.as_str().into(),
        valor: v.to_string().into(),
        neg: v.0 < 0,
        cartao: false,
        pct: -1.0,
        abre: format!("banco:{}", b.id).into(),
    });
    let resto = if fora.is_empty() { String::new() } else { format!("E mais {}", fora.join(" e ")) };
    (linhas.chain(cartoes).collect(), resto)
}

/// "Comissões e meta": as do mês, quanto já caiu e quanto falta para a meta.
#[allow(clippy::cast_possible_truncation, reason = "frações para a tela")]
fn comissoes(d: &Dados, m: AnoMes) -> ComissaoPn {
    let t = metas::lista(d, m).swap_remove(0);
    let antes = metas::lista(d, m.somar(-1)).swap_remove(0).feito;
    let receber = t.feito - t.recebido;
    // passando da meta, a barra cheia é o que foi feito
    let cheia = t.alvo.max(t.feito).reais().max(0.01);
    ComissaoPn {
        total: t.feito.to_string().into(),
        dif: diferenca(t.feito, antes).into(),
        tom: tom_dif(t.feito, antes, true),
        recebidas: t.recebido.to_string().into(),
        a_receber: receber.to_string().into(),
        recebido: (t.recebido.reais() / cheia) as f32,
        receber: (receber.reais() / cheia) as f32,
        falta: if t.alvo.0 == 0 {
            "🎯 Sem meta neste mês. Clique para definir.".into()
        } else if t.feito >= t.alvo {
            format!("🎯 Meta de {} batida!", t.alvo).into()
        } else {
            format!("🎯 Faltam {} para a meta de {}", t.alvo - t.feito, t.alvo).into()
        },
    }
}

/// Fatias da rosca "Para onde vai cada R$ 100": anel com raio externo 47 e interno 33 numa caixa 100 × 100.
#[must_use]
pub fn fatias(d: &Dados, m: AnoMes) -> Vec<(String, Centavos, f64, String, Option<Color>)> {
    let itens = an::cada_100(d, m);
    let total: f64 = itens.iter().map(|x| x.1.reais()).sum::<f64>().max(0.01);
    let mut acc = 0.0;
    // o verde é da sobra e o cinza, das outras: duas fatias nunca ficam da mesma cor
    let mut usadas = vec![cor(0x15_803d), cor(0x22_c55e), cor(CINZA)];
    itens
        .into_iter()
        .map(|(nome, v, x100)| {
            let frac = v.reais() / total;
            let cmd = arco(acc, acc + frac);
            acc += frac;
            let c = match nome.as_str() {
                "Sobra" => None,
                "Outras" => Some(cor(CINZA)),
                _ => {
                    let c = distinta(cor_cat_nome(d, &nome), &usadas);
                    usadas.push(c);
                    Some(c)
                }
            };
            (nome, v, x100, cmd, c)
        })
        .collect()
}

/// A cor, ou a primeira da paleta que não se confunde com as já usadas.
fn distinta(c: Color, usadas: &[Color]) -> Color {
    const PALETA: [u32; 8] = [0x25_63eb, 0xf9_7316, 0xdb_2777, 0x06_b6d4, 0x7c_3aed, 0xea_b308, 0xdc_2626, 0x92_400e];
    let longe = |c: &Color| {
        usadas.iter().all(|u| {
            let d = |a: u8, b: u8| u32::from(a.abs_diff(b));
            d(c.red(), u.red()) + d(c.green(), u.green()) + d(c.blue(), u.blue()) > 90
        })
    };
    std::iter::once(c).chain(PALETA.map(cor)).find(longe).unwrap_or(c)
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
            chave: chave("fonte", "", &rot),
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

fn colunas(d: &Dados, m: AnoMes) -> (Vec<Coluna>, Vec<Marca>) {
    let sr: Vec<_> = an::serie_meses(d, m, 6).iter().map(|x| (x.mes, x.entradas, x.saidas)).collect();
    grafico_meses(&sr, m, |x| format!("{}/{:02}", MESES[x.mes as usize - 1], x.ano % 100))
}

/// Colunas de entradas × saídas e as marcas do eixo (Relatório do mês e anual); `atual` fica em negrito.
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
            chave: chave("mes", mes, ""),
        })
        .collect();
    let eixo = (0..=4u8)
        .map(|i| Marca { pos: 1.0 - f32::from(i) / 4.0, texto: curto(max * f64::from(i) / 4.0).into() })
        .collect();
    (cols, eixo)
}

/// Os gráficos de barras: entradas por fonte e os orçamentos.
fn detalhes(d: &Dados, m: AnoMes) -> (Vec<Barra>, Vec<Orc>) {
    let fontes = an::entradas_por_fonte(d, m)
        .into_iter()
        .map(|g| {
            let c = d.plats.iter().find(|p| p.nome == g.nome).map_or(cor(CINZA), |p| cor_hex(p.cor.as_deref()));
            (g.nome, g.previsto, format!("Recebido: {}", g.realizado), Some(c))
        })
        .collect();
    let orcs = an::orcamentos(d, m)
        .into_iter()
        .map(|o| Orc {
            nome: format!("{} {}", o.cat.icone.as_deref().unwrap_or(""), o.cat.nome).trim().into(),
            txt: format!("{} de {} · {:.0}%", o.gasto, o.cat.limite.unwrap_or_default(), o.pct).into(),
            #[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
            frac: (o.pct.min(100.0) / 100.0) as f32,
            tom: if o.pct >= 100.0 { 2 } else { i32::from(o.pct >= 80.0) },
            chave: chave("orcamento", m, o.cat.id.as_str()),
        })
        .collect();
    (barras(fontes), orcs)
}

/// Os gráficos do Relatório do mês: a rosca "Para onde vai cada R$ 100", os últimos 6 meses, as entradas por fonte e os
/// orçamentos.
pub fn mostrar_graficos(pn: &Pn, d: &Dados, m: AnoMes) {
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
            .map(|(nome, v, x100, cmd, c)| Fatia {
                chave: chave(
                    match nome.as_str() {
                        "Sobra" => "mes",
                        "Outras" => "outras",
                        _ => "cat",
                    },
                    m,
                    &nome,
                ),
                nome: nome.into(),
                valor: format!("R$\u{a0}{x100:.0}").into(),
                total: v.to_string().into(),
                cmd: cmd.into(),
                sobra: c.is_none(),
                cor: c.unwrap_or_default(),
            })
            .collect(),
    ));
    let (cols, eixo) = colunas(d, m);
    pn.set_meses(modelo(cols));
    pn.set_meses_eixo(modelo(eixo));
    let (fontes, orcs) = detalhes(d, m);
    pn.set_fontes(modelo(fontes));
    pn.set_orcs(modelo(orcs));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let (m, hoje) = (e.mes, e.hoje);
    let pn = ui.global::<Pn>();
    let agora = chrono::Local::now();
    let favs = super::config::lancar::favoritos(d);
    pn.set_favs(modelo(favs.iter().map(|f| SharedString::from(format!("⚡ {}", f.desc))).collect()));
    let tem_pin = e.sessao.as_ref().is_some_and(crate::acesso::Sessao::tem_pin);
    let av = avisos(d, hoje, agora.with_timezone(&Utc), e.demo, tem_pin);
    pn.set_avisos(modelo(
        av.into_iter()
            .map(|a| AvisoPn {
                icone: a.icone.into(),
                texto: a.texto.into(),
                valor: a.valor.into(),
                botao: a.botao.into(),
                acao: a.acao.into(),
            })
            .collect(),
    ));
    let fim = an::faixa_mes(&d.cfg, m).1;
    pn.set_cards(modelo(cards(d, m, hoje)));
    pn.set_passado(fim < hoje);
    mostrar_dias(&pn, d, m, hoje);
    pn.set_gastos(modelo(gastos(d, m)));
    let (contas, resto) = bancos_e_cartoes(d, m, hoje);
    pn.set_contas(modelo(contas));
    pn.set_contas_resto(resto.into());
    pn.set_comissao(comissoes(d, m));
    pn.set_ultimos(modelo(super::detalhe::ultimos(d, fim.min(hoje), hoje, 7)));
    if let Some(f) = fluxo(d, m, hoje) {
        pn.set_fluxo_cmd(f.cmd.into());
        pn.set_fluxo_eixo(modelo(f.eixo.into_iter().map(|(pos, t)| Marca { pos, texto: t.into() }).collect()));
        pn.set_fluxo_previsto(f.previsto.into());
        pn.set_fluxo_area(f.area.into());
        let (x, y, valor) = f.hoje.map_or((-1.0, 0.0, String::new()), |(x, y, v)| (x, y, v.to_string()));
        pn.set_fluxo_hoje(x);
        pn.set_fluxo_hoje_y(y);
        pn.set_fluxo_hoje_valor(valor.into());
        pn.set_fluxo_fim(f.fim.to_string().into());
        pn.set_fluxo_aviso(f.acaba.map_or_else(SharedString::new, |(dia, falta)| {
            format!("⚠️ O dinheiro não chega até o fim: em {} faltam {falta}.", comum::dia(dia)).into()
        }));
        pn.set_fluxo_vazio(false);
    } else {
        pn.set_fluxo_vazio(true);
        pn.set_fluxo_hoje(-1.0);
        pn.set_fluxo_aviso(SharedString::new());
    }
}

/// O botão de um aviso: abre a tela, lança a fonte do mês ou vai digitar os saldos.
fn acao(ui: &Principal, estado: &Estado, acao: &str) {
    let Some((tipo, resto)) = acao.split_once(':') else { return };
    match tipo {
        "ir" => {
            let (tela, vis) = resto.split_once('/').unwrap_or((resto, ""));
            ui.invoke_ir_para(tela.into(), vis.into());
        }
        "pagar" => pagar::ao_pagar(ui, estado, resto.into()),
        "vencidas" => {
            ui.invoke_ir_para("contas".into(), "proximas".into());
            super::contas::so_vencidas(ui);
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
            // a lista do formulário está na ordem das fontes: pelo texto, "Pró Salário" passaria por "Salário"
            if let Some(i) = crate::acesso::tela::estado().borrow().dados.plats.iter().position(|p| p.nome == nome) {
                rb.set_fonte(i32::try_from(i).unwrap_or(0));
            }
            rb.set_data(data_br(data).into());
            rb.set_desc(desc.into());
        }
        _ => {}
    }
}

thread_local! {
    /// O último favorito lançado e quando: o segundo clique de um clique duplo não paga outra vez.
    static ULTIMO_FAV: std::cell::Cell<Option<(i32, std::time::Instant)>> = const { std::cell::Cell::new(None) };
}

/// Um ⚡ favorito: com valor, paga hoje do banco de sempre (ou pergunta de onde sai); sem valor, abre a conta nova
/// preenchida.
fn favorito(ui: &Principal, estado: &Estado, i: i32) {
    use super::config::lancar;
    let agora = std::time::Instant::now();
    if ULTIMO_FAV.get().is_some_and(|(f, quando)| f == i && agora - quando < std::time::Duration::from_secs(1)) {
        return;
    }
    ULTIMO_FAV.set(Some((i, agora)));
    let e = estado.borrow();
    let Some(f) = usize::try_from(i).ok().and_then(|i| lancar::favoritos(&e.dados).into_iter().nth(i)) else { return };
    let Some(c) = lancar::conta_do_fav(&f, crate::acesso::novo_id(), e.hoje) else {
        drop(e);
        ui.invoke_ir_para("contas".into(), "cad".into());
        super::contas::preencher_nova(ui, &estado.borrow(), &f.desc, f.cat.as_ref(), f.banco.as_ref());
        return;
    };
    let Some(de) = pagar::de_onde_sai(&e.dados, &c) else {
        return pagar::abrir(ui, &e, pagar::Alvo::Nova(Box::new(c)));
    };
    drop(e);
    super::comum::com_desfazer(ui, estado, |d, hoje| {
        let (id, valor, aviso) = (c.id.clone(), c.valor, format!("⚡ {} lançada e paga hoje ({})", c.desc, c.valor));
        d.contas.push(c);
        pagar_conta(d, &id, (valor, hoje), &de, Diferenca::FaltaPagar, crate::acesso::novo_id).then_some(aviso)
    });
    crate::servicos::tocar(&estado.borrow().dados, crate::servicos::Som::Pago);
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::from_value;

    #[test]
    fn eixo_redondo_e_numero_curto() {
        assert!((teto_bonito(0.0) - 100.0).abs() < 1e-9);
        assert!((teto_bonito(9_200.0) - 10_000.0).abs() < 1e-6);
        assert!((teto_bonito(1_850.0) - 2_000.0).abs() < 1e-6);
        assert_eq!(curto(1_500.0), "R$\u{a0}1,5 mil");
        assert_eq!(curto(10_000.0), "R$\u{a0}10 mil");
        assert_eq!(curto(-2_500.0), "-R$\u{a0}2,5 mil");
        assert_eq!(curto(800.0), "R$\u{a0}800");
    }

    /// Uma conta que começou dezembro com 1.000, recebeu 500, pagou 200 e o banco mostra 1.250 no dia 24.
    fn dezembro() -> (Dados, NaiveDate) {
        let dia = |x: u32| NaiveDate::from_ymd_opt(2026, 12, x).unwrap();
        let mut d = Dados::default();
        d.bancos.push(from_value(serde_json::json!({ "id": "b", "nome": "Inter", "saldoInicial": 0 })).unwrap());
        d.saldos
            .push(from_value(serde_json::json!({ "id": "s1", "ref": "b", "mes": "2026-11", "fim": 100_000 })).unwrap());
        d.saldos.push(
            from_value(serde_json::json!(
            { "id": "s2", "ref": "b", "mes": "2026-12", "parcial": 125_000, "em": "2026-12-24" }))
            .unwrap(),
        );
        let mut conta = |valor: i64, venc: NaiveDate, paga: bool| {
            let id = fc_core::id::Id(d.contas.len().to_string());
            let mut c = fc_core::entidades::Conta::nova(id, "Luz".into(), Centavos(valor), venc);
            (c.paga, c.banco_id) = (paga, Some(fc_core::id::Id("b".into())));
            d.contas.push(c);
        };
        conta(20_000, dia(10), true);
        conta(30_000, dia(28), false);
        // atrasada de novembro e uma do ano que vem
        conta(5_000, NaiveDate::from_ymd_opt(2026, 11, 20).unwrap(), false);
        conta(200_000, NaiveDate::from_ymd_opt(2027, 1, 10).unwrap(), false);
        d.receb.push(
            from_value(serde_json::json!(
            { "id": "r", "valor": 50_000, "data": "2026-12-05", "recebido": true, "bancoId": "b" }))
            .unwrap(),
        );
        (d, dia(24))
    }

    #[test]
    fn dinheiro_do_mes_parte_do_saldo_real() {
        let (d, hoje) = dezembro();
        let dia = |x: u32| NaiveDate::from_ymd_opt(2026, 12, x).unwrap();
        let valores = |m| cards(&d, m, hoje).iter().map(|c| c.valor.replace('\u{a0}', " ")).collect::<Vec<_>>();
        let (dez, jan) = (AnoMes::new(2026, 12), AnoMes::new(2027, 1));
        assert_eq!(valores(dez), ["R$ 1.250,00", "R$ 350,00", "R$ 0,00", "R$ 900,00"]);
        assert_eq!(valores(jan), ["R$ 900,00", "R$ 2.000,00", "R$ 0,00", "-R$ 1.100,00"]);
        let mut com = d.clone();
        com.receb.push(
            from_value(serde_json::json!(
            { "id": "c", "valor": 7_000, "data": "2026-11-26", "comissao": true, "recebido": true }))
            .unwrap(),
        );
        let recebi = &cards(&com, AnoMes::new(2026, 11), hoje)[2];
        assert_eq!(
            (recebi.valor.as_str(), recebi.detalhe.as_str()),
            ("R$\u{a0}0,00", "mais R$\u{a0}70,00 em comissões")
        );
        assert_eq!(valores(AnoMes::new(2026, 11))[3], "R$ 1.000,00", "terminou com o que foi digitado");
        // a comissão a receber não muda com quanto fecho: aparece à parte, como no calendário
        let mut com = d.clone();
        com.receb.push(
            from_value(serde_json::json!({ "id": "c", "valor": 7_000, "data": "2026-12-26", "comissao": true }))
                .unwrap(),
        );
        let fecho = &cards(&com, dez, hoje)[3];
        assert_eq!(fecho.valor, cards(&d, dez, hoje)[3].valor);
        assert_eq!(fecho.detalhe, "mais R$\u{a0}70,00 em comissões a receber");
        let dia_31 = agenda::dias(&com, dia(31), dia(31), hoje)[0].certo;
        assert_eq!(fecho.valor, dia_31.to_string(), "igual ao calendário");
        // o gráfico começa no saldo do dia 1º e fecha igual ao cartão
        let f = fluxo(&d, dez, hoje).unwrap();
        assert_eq!((f.fim, f.acaba), (Centavos(90_000), None));
        assert!(f.cmd.starts_with("M16.1 "));
        assert_eq!(f.hoje.map(|h| h.2), Some(Centavos(125_000)));
        // a linha cheia para em hoje, e a prevista sai do mesmo ponto
        let ponto = f.cmd.rsplit('L').next().unwrap();
        assert!(f.previsto.starts_with(&format!("M{ponto}")), "{} | {}", f.cmd, f.previsto);
        assert_eq!(fluxo(&d, jan, hoje).unwrap().acaba.map(|x| (x.0.day(), x.1)), Some((10, Centavos(110_000))));
    }

    #[test]
    fn para_fazer_hoje_tem_o_valor_e_o_que_o_botao_faz() {
        let (mut d, hoje) = dezembro();
        let venc = |d: &Dados| avisos(d, hoje, Utc::now(), true, true).into_iter().find(|a| a.icone == "🔴").unwrap();
        let a = venc(&d);
        assert_eq!((a.texto.as_str(), a.valor.as_str()), ("1 conta vencida", "R$\u{a0}50,00"));
        assert_eq!((a.botao, a.acao.as_str()), ("Pagar", "pagar:2"), "uma só abre a janela de pagar");
        d.contas[1].venc = hoje.pred_opt().unwrap();
        let a = venc(&d);
        assert_eq!((a.texto.as_str(), a.acao.as_str()), ("2 contas vencidas", "vencidas:"));
    }

    #[test]
    fn avisa_a_conta_que_nao_bate() {
        let (mut d, hoje) = dezembro();
        let textos = |d: &Dados| avisos_saldos(d, hoje).into_iter().map(|a| a.texto).collect::<Vec<_>>();
        assert_eq!(textos(&d), ["Inter não bate: faltam R$\u{a0}50,00 de saídas"]);
        d.saldos.pop();
        assert_eq!(textos(&d), ["1 conta sem o saldo do banco digitado"]);
    }

    #[test]
    fn compara_com_o_mes_passado_so_o_que_ja_aconteceu() {
        let (mut d, hoje) = dezembro();
        let dia = |m: u32, x: u32| NaiveDate::from_ymd_opt(2026, m, x).unwrap();
        d.receb.push(
            from_value(serde_json::json!({ "id": "n", "valor": 40_000, "data": "2026-11-05", "recebido": true }))
                .unwrap(),
        );
        let l = agenda::itens(&d, hoje);
        assert_eq!(moveu(&l, dia(12, 1), hoje, hoje), (Centavos(50_000), Centavos(20_000)));
        assert_eq!(moveu(&l, dia(12, 28), dia(12, 28), hoje).1, Centavos(30_000), "depois de hoje, o previsto");
        assert_eq!(moveu(&l, dia(11, 1), dia(11, 30), hoje), (Centavos(40_000), Centavos::ZERO), "a atrasada não saiu");
        assert_eq!(diferenca(Centavos(50_000), Centavos(40_000)), "+25%");
        assert_eq!(diferenca(Centavos(50_000), Centavos::ZERO), "");
        assert_eq!(diferenca(Centavos(40_001), Centavos(40_000)), "igual");
        assert_eq!([true, false].map(|bom| tom_dif(Centavos(5), Centavos(4), bom)), [1, 2], "gastar mais é pior");
        let u = super::super::detalhe::ultimos(&d, hoje, hoje, 2);
        assert_eq!(u.iter().map(|x| x.dia.as_str()).collect::<Vec<_>>(), ["10/12", "05/12"]);
    }

    #[test]
    fn rosca_sem_cor_repetida() {
        let rosa = cor(0xec_4899);
        assert_eq!(distinta(rosa, &[]), rosa);
        assert_ne!(distinta(rosa, &[rosa]), rosa);
    }

    #[test]
    fn rosca_fecha_a_volta() {
        // um pedaço só = volta inteira em duas metades
        assert_eq!(arco(0.0, 1.0).matches('M').count(), 2);
        assert!(arco(0.0, 0.25).starts_with("M 50.00 3.00"));
    }
}
