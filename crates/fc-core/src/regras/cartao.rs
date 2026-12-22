//! Regras do cartão de crédito: fatura de cada compra, vencimento, parcelas e as faturas como contas a pagar.

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

use crate::data::{AnoMes, MESES, dia_no_mes};
use crate::dinheiro::{Centavos, round_js};
use crate::entidades::{Cartao, Compra, Conta, Dados};
use crate::id::Id;
use crate::regras::categorizacao::sem_acento;

/// `faturaDe`: compra no dia do fechamento ou depois cai na fatura do mês seguinte.
#[must_use]
pub fn fatura_de(c: &Cartao, data: NaiveDate) -> AnoMes {
    let m = AnoMes::de(data);
    if data.day() < c.fecha { m } else { m.somar(1) }
}

/// `vencFatura`: vence no mesmo mês se o dia de vencimento vem depois do fechamento, senão no seguinte.
#[must_use]
pub fn venc_fatura(c: &Cartao, ym: AnoMes) -> NaiveDate {
    dia_no_mes(if c.vence > c.fecha { ym } else { ym.somar(1) }, c.vence)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Parcela {
    pub ym: AnoMes,
    pub n: u32,
    pub valor: Centavos,
}

/// `parcelas`. A base é o piso decimal calculado em `f64`, como no original (ADR 0003: é a única conta de
/// dinheiro fora de centavos, para dar os mesmos centavos, inclusive quando o `f64` erra); a última leva a sobra.
#[must_use]
pub fn parcelas(cp: &Compra, cartoes: &[Cartao]) -> Vec<Parcela> {
    let Some(c) = cartoes.iter().find(|x| x.id == cp.cartao_id) else { return Vec::new() };
    let (valor, n) = (cp.valor.reais(), f64::from(cp.parcelas));
    let base = (valor / n * 100.0).floor() / 100.0;
    let ultima = round_js((valor - base * (n - 1.0)) * 100.0) / 100.0;
    let ini = fatura_de(c, cp.data);
    (0..cp.parcelas)
        .map(|i| Parcela {
            ym: ini.somar(i32::try_from(i).unwrap_or(i32::MAX)),
            n: i + 1,
            valor: Centavos::de_reais(if i + 1 == cp.parcelas { ultima } else { base }),
        })
        .collect()
}

/// `rotFatura`: "💳 Fatura Nubank (dez/26)".
#[must_use]
pub fn rotulo_fatura(c: &Cartao, ym: AnoMes) -> String {
    format!("💳 Fatura {} ({}/{:02})", c.nome, MESES[ym.mes as usize - 1], ym.ano.rem_euclid(100))
}

/// `sincronizarFaturas`: cada fatura com compras vira uma conta a pagar; enquanto não for paga, valor, vencimento
/// e nome acompanham as compras; fatura sem compras e não paga sai. Devolve se mudou alguma coisa.
pub fn sincronizar_faturas(d: &mut Dados, novo_id: &mut dyn FnMut() -> Id) -> bool {
    let cat_cartao = d.cats.iter().find(|c| sem_acento(&c.nome).contains("cartao")).map(|c| c.id.clone());
    let mut total: Vec<((Id, AnoMes), Centavos)> = Vec::new(); // na ordem em que aparecem, como o Map do original
    for cp in &d.compras {
        for p in parcelas(cp, &d.cartoes) {
            let k = (cp.cartao_id.clone(), p.ym);
            match total.iter_mut().find(|(x, _)| *x == k) {
                Some((_, v)) => *v += p.valor,
                None => total.push((k, p.valor)),
            }
        }
    }
    let mut mudou = false;
    for ((cid, ym), valor) in &total {
        let Some(c) = d.cartoes.iter().find(|x| x.id == *cid) else { continue };
        let (venc, desc) = (venc_fatura(c, *ym), rotulo_fatura(c, *ym));
        match d.contas.iter_mut().find(|x| x.cartao_id.as_ref() == Some(cid) && x.fatura == Some(*ym)) {
            None => {
                let mut f = Conta::nova(novo_id(), desc, *valor, venc);
                f.cat_id.clone_from(&cat_cartao);
                f.banco_id.clone_from(&c.banco_id);
                f.cartao_id = Some(cid.clone());
                f.fatura = Some(*ym);
                d.contas.push(f);
                mudou = true;
            }
            Some(f) if !f.paga && (f.valor != *valor || f.venc != venc || f.desc != desc) => {
                (f.valor, f.venc, f.desc) = (*valor, venc, desc);
                mudou = true;
            }
            Some(_) => {}
        }
    }
    let n = d.contas.len();
    d.contas.retain(|f| match (&f.cartao_id, f.fatura) {
        (None, _) => true,
        _ if f.paga => true,
        (Some(cid), Some(ym)) => total.iter().any(|((c, m), _)| c == cid && *m == ym),
        (Some(_), None) => false,
    });
    mudou || d.contas.len() != n
}

/// `limiteUsado`: parcelas das faturas ainda não pagas.
#[must_use]
pub fn limite_usado(d: &Dados, c: &Cartao) -> Centavos {
    let paga =
        |ym: AnoMes| d.contas.iter().any(|f| f.cartao_id.as_ref() == Some(&c.id) && f.fatura == Some(ym) && f.paga);
    d.compras
        .iter()
        .filter(|cp| cp.cartao_id == c.id)
        .flat_map(|cp| parcelas(cp, &d.cartoes))
        .filter(|p| !paga(p.ym))
        .map(|p| p.valor)
        .sum()
}
