//! Tela "Comparar meses" (`renderComparar`): mês A × mês B por categoria e por loja. Sem escolha, A é o mês
//! anterior ao do topo e B o próprio.

use std::cell::Cell;

use fc_core::data::{AnoMes, MESES};
use fc_core::dinheiro::Centavos;
use fc_core::regras::analises::resumo_mes;
use fc_core::regras::relatorios::{LinhaComparada, comparar, variacao_pct};
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use super::detalhe::com_chave;
use crate::estado::{AppEstado, Estado};
use crate::{Cp, LinhaRl, Principal, Resumo};

thread_local! {
    static MESES_AB: Cell<Option<(AnoMes, AnoMes)>> = const { Cell::new(None) };
}

fn nome(m: AnoMes) -> String {
    format!("{}/{:02}", MESES[m.mes as usize - 1], m.ano % 100)
}

fn escolhidos(e: &AppEstado) -> (AnoMes, AnoMes) {
    MESES_AB.with(Cell::get).unwrap_or((e.mes.somar(-1), e.mes))
}

/// `dif`: diferença com sinal ("+" quando gastou mais) e variação ("▲ 12%", "novo" ou "—").
fn dif(a: Centavos, b: Centavos) -> (String, String) {
    let d = b - a;
    let sinal = if d.0 > 0 { "+" } else { "" };
    let var = match variacao_pct(a, b) {
        Some(p) => {
            let seta = match d.0.cmp(&0) {
                std::cmp::Ordering::Greater => "▲ ",
                std::cmp::Ordering::Less => "▼ ",
                std::cmp::Ordering::Equal => "",
            };
            format!("{seta}{p:.0}%")
        }
        None if b.0 != 0 => "novo".into(),
        None => "—".into(),
    };
    (format!("{sinal}{d}"), var)
}

/// `tipo`: "cat" ou "loja"; `meses`: os dois, para o extrato que abre no clique.
fn linhas(v: Vec<LinhaComparada>, tipo: &str, meses: &str) -> Vec<LinhaRl> {
    v.into_iter()
        .map(|(k, a, b)| {
            let (d, var) = dif(a, b);
            let c = [k.clone(), a.to_string(), b.to_string(), d, var];
            let l = LinhaRl {
                c: modelo(c.into_iter().map(SharedString::from).collect()),
                neg: b > a,
                total: false,
                tom: 0,
                ..LinhaRl::default()
            };
            com_chave(l, tipo, meses, &k)
        })
        .collect()
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (a, b) = escolhidos(e);
    let (ra, rb) = (resumo_mes(&e.dados, a), resumo_mes(&e.dados, b));
    let card = |rotulo: &str, x: Centavos, y: Centavos, detalhe: String| Resumo {
        rotulo: rotulo.into(),
        valor: format!("{x} → {y}").into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        ..Resumo::default()
    };
    let (cats, lojas) = comparar(&e.dados, a, b);
    let meses = if a == b { a.to_string() } else { format!("{a},{b}") };
    let cp = ui.global::<Cp>();
    cp.set_nome_a(nome(a).into());
    cp.set_nome_b(nome(b).into());
    cp.set_cards(modelo(vec![
        Resumo { tom: 1, ..card("Entradas", ra.entradas, rb.entradas, format!("{} → {}", nome(a), nome(b))) },
        Resumo { tom: 2, ..card("Saídas", ra.saidas, rb.saidas, format!("diferença: {}", rb.saidas - ra.saidas)) },
        card("Sobra", ra.entradas - ra.saidas, rb.entradas - rb.saidas, String::new()),
    ]));
    cp.set_cats(modelo(linhas(cats, "cat", &meses)));
    cp.set_lojas(modelo(linhas(lojas, "loja", &meses)));
}

fn redesenhar(ui: &Principal, est: &Estado, novo: impl FnOnce(&AppEstado) -> (AnoMes, AnoMes)) {
    let e = est.borrow();
    MESES_AB.with(|c| c.set(Some(novo(&e))));
    mostrar(ui, &e);
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cp = ui.global::<Cp>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cp.on_mudar(move |qual, passo| {
        let Some(ui) = fraca.upgrade() else { return };
        redesenhar(&ui, &est, |e| {
            let (a, b) = escolhidos(e);
            if qual == 0 { (a.somar(passo), b) } else { (a, b.somar(passo)) }
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cp.on_anterior(move || {
        if let Some(ui) = fraca.upgrade() {
            redesenhar(&ui, &est, |e| (e.mes.somar(-1), e.mes));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cp.on_ano_passado(move || {
        if let Some(ui) = fraca.upgrade() {
            redesenhar(&ui, &est, |e| (e.mes.somar(-12), e.mes));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diferenca_e_variacao() {
        let r = |x: i64| Centavos(x * 100);
        assert_eq!(dif(r(100), r(150)), ("+R$\u{a0}50,00".into(), "▲ 50%".into()));
        assert_eq!(dif(r(200), r(150)), ("-R$\u{a0}50,00".into(), "▼ 25%".into()));
        assert_eq!(dif(r(0), r(10)), ("+R$\u{a0}10,00".into(), "novo".into()));
        assert_eq!(dif(r(0), r(0)).1, "—");
        assert_eq!(dif(r(10), r(10)).1, "0%");
        assert_eq!(nome(AnoMes { ano: 2026, mes: 11 }), "nov/26");
    }
}
