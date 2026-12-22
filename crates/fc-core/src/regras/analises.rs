//! Análises que só leem os dados: mês financeiro, gasto por categoria, orçamentos e previsão de saldo negativo.

use chrono::{Datelike, NaiveDate};

use crate::config::Config;
use crate::data::{AnoMes, add_dias, add_meses};
use crate::dinheiro::Centavos;
use crate::entidades::{Banco, Categoria, Conta, Dados, Recebimento};
use crate::regras::cartao::{Parcela, parcelas};
use crate::regras::conciliacao::saldo_banco;

/// `toFixed(0)` do JS: o inteiro mais perto; no empate, o maior.
#[must_use]
pub fn to_fixed0(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

// ---- mês financeiro: com início no dia D, o "mês 2026-12" vai de D/12 até D−1/01 ----

fn dia_ini(cfg: &Config) -> u32 {
    cfg.dia_inicio.clamp(1, 28)
}

/// `faixaMes`: primeiro e último dia do mês financeiro.
#[must_use]
pub fn faixa_mes(cfg: &Config, m: AnoMes) -> (NaiveDate, NaiveDate) {
    let ini = m.primeiro_dia().with_day(dia_ini(cfg)).unwrap_or_else(|| m.primeiro_dia());
    (ini, add_dias(add_meses(ini, 1), -1))
}

/// `noMes`: a data cai no mês financeiro `m`.
#[must_use]
pub fn no_mes(cfg: &Config, data: NaiveDate, m: AnoMes) -> bool {
    if dia_ini(cfg) == 1 {
        return AnoMes::de(data) == m;
    }
    let (a, b) = faixa_mes(cfg, m);
    data >= a && data <= b
}

/// `mesDe`: mês financeiro de uma data.
#[must_use]
pub fn mes_de(cfg: &Config, data: NaiveDate) -> AnoMes {
    if dia_ini(cfg) > 1 && data.day() < dia_ini(cfg) { AnoMes::de(data).somar(-1) } else { AnoMes::de(data) }
}

/// `contasDoMes`, por vencimento.
#[must_use]
pub fn contas_do_mes(d: &Dados, m: AnoMes) -> Vec<&Conta> {
    let mut v: Vec<&Conta> = d.contas.iter().filter(|c| no_mes(&d.cfg, c.venc, m)).collect();
    v.sort_by_key(|c| c.venc);
    v
}

/// `recebDoMes`, por data.
#[must_use]
pub fn receb_do_mes(d: &Dados, m: AnoMes) -> Vec<&Recebimento> {
    let mut v: Vec<&Recebimento> = d.receb.iter().filter(|r| no_mes(&d.cfg, r.data, m)).collect();
    v.sort_by_key(|r| r.data);
    v
}

/// `mesParcela`: a parcela conta no mês da fatura (padrão) ou no mês da compra (`cfg.cartaoMes = "compra"`).
fn mes_parcela(cfg: &Config, compra: NaiveDate, p: &Parcela) -> AnoMes {
    if cfg.cartao_mes == "compra" { AnoMes::de(compra).somar(i32::try_from(p.n).unwrap_or(1) - 1) } else { p.ym }
}

/// `gastoCat`: contas da categoria no mês (menos as faturas) + parcelas de compras no cartão que caem no mês.
#[must_use]
pub fn gasto_cat(d: &Dados, cat: &Categoria, m: AnoMes) -> Centavos {
    let contas: Centavos = contas_do_mes(d, m)
        .iter()
        .filter(|c| c.cartao_id.is_none() && c.cat_id.as_ref() == Some(&cat.id))
        .map(|c| c.valor)
        .sum();
    let cartao: Centavos = d
        .compras
        .iter()
        .filter(|cp| cp.cat_id.as_ref() == Some(&cat.id))
        .flat_map(|cp| parcelas(cp, &d.cartoes).into_iter().map(move |p| (cp.data, p)))
        .filter(|(data, p)| mes_parcela(&d.cfg, *data, p) == m)
        .map(|(_, p)| p.valor)
        .sum();
    contas + cartao
}

#[derive(Clone, Debug, PartialEq)]
pub struct Orcamento<'a> {
    pub cat: &'a Categoria,
    pub gasto: Centavos,
    /// Porcentagem do limite, sem arredondar (como o original).
    pub pct: f64,
}

/// `orcamentos(m)`: categorias com limite.
#[must_use]
pub fn orcamentos(d: &Dados, m: AnoMes) -> Vec<Orcamento<'_>> {
    d.cats
        .iter()
        .filter_map(|c| c.limite.filter(|l| l.0 > 0).map(|l| (c, l)))
        .map(|(c, l)| {
            let gasto = gasto_cat(d, c, m);
            Orcamento { cat: c, gasto, pct: gasto.reais() / l.reais() * 100.0 }
        })
        .collect()
}

pub fn bancos_ativos(d: &Dados) -> impl Iterator<Item = &Banco> {
    d.bancos.iter().filter(|b| b.encerrado != Some(true))
}

#[derive(Clone, Debug, PartialEq)]
pub struct SaldoNegativo<'a> {
    pub banco: &'a Banco,
    pub data: NaiveDate,
    pub saldo: Centavos,
}

/// `previsaoNegativa`: dia em que cada banco fica abaixo de `cfg.limiteNeg` (ou negativo), pelas contas em aberto
/// e entradas previstas dos próximos 45 dias. Atrasados contam como hoje; no mesmo dia, entradas antes.
#[must_use]
pub fn previsao_negativa(d: &Dados, hoje: NaiveDate) -> Vec<SaldoNegativo<'_>> {
    let fim = add_dias(hoje, 45);
    let mut r = Vec::new();
    for b in bancos_ativos(d) {
        let meu = |id: &Option<crate::id::Id>| id.as_ref() == Some(&b.id);
        let mut ev: Vec<(NaiveDate, Centavos)> = d
            .contas
            .iter()
            .filter(|c| !c.paga && meu(&c.banco_id) && c.venc <= fim)
            .map(|c| (c.venc.max(hoje), -c.valor))
            .chain(
                d.receb
                    .iter()
                    .filter(|x| !x.recebido && meu(&x.banco_id) && x.data <= fim)
                    .map(|x| (x.data.max(hoje), x.valor)),
            )
            .collect();
        ev.sort_by(|a, z| a.0.cmp(&z.0).then(z.1.cmp(&a.1)));
        let mut saldo = saldo_banco(d, b, Some(hoje));
        for (data, v) in ev {
            saldo += v;
            if saldo < d.cfg.limite_neg {
                r.push(SaldoNegativo { banco: b, data, saldo });
                break;
            }
        }
    }
    r
}
