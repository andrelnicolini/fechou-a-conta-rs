//! Tela "Relatório anual" (`renderAnual`): o ano todo a partir de `fc_core::relatorios::anual`, e o PDF.

use std::cell::Cell;

use fc_core::data::{AnoMes, MESES, MESES_LONGOS};
use fc_core::dinheiro::Centavos;
use fc_core::regras::relatorios::{Anual, anual};
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use crate::estado::{AppEstado, Estado};
use crate::{An, LinhaRl, Principal, Resumo, servicos};

thread_local! {
    /// O ano escolhido nas setas; sem escolha, o do mês no topo.
    static ANO: Cell<Option<i32>> = const { Cell::new(None) };
}

fn ano(e: &AppEstado) -> i32 {
    ANO.with(Cell::get).unwrap_or(e.mes.ano)
}

fn linha(c: Vec<String>, neg: bool, total: bool, tom: i32) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg, total, tom }
}

fn cartoes(a: &Anual) -> Vec<Resumo> {
    let card = |rotulo: &str, v: Centavos, detalhe: String| Resumo {
        rotulo: rotulo.into(),
        valor: v.to_string().into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        ..Resumo::default()
    };
    vec![
        card("Entradas no ano", a.entradas, String::new()),
        card("Saídas no ano", a.saidas, String::new()),
        card("Resultado do ano", a.entradas - a.saidas, String::new()),
        card("Média de saídas por mês", a.media_saidas, format!("{} mês(es) com movimento", a.com_movimento)),
    ]
}

/// "Mês a mês" com as etiquetas de melhor e pior mês e a linha de total.
fn meses(a: &Anual) -> Vec<LinhaRl> {
    let mut v: Vec<LinhaRl> = a
        .meses
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let etq = if a.melhor == Some(i) {
                "  🏆 melhor mês"
            } else if a.pior == Some(i) && a.pior != a.melhor {
                "  pior mês"
            } else {
                ""
            };
            let r = m.entradas - m.saidas;
            linha(
                vec![
                    format!("{}{etq}", MESES_LONGOS[i]),
                    m.entradas.to_string(),
                    m.saidas.to_string(),
                    r.to_string(),
                    m.acumulado.to_string(),
                ],
                r.0 < 0,
                false,
                if m.acumulado.0 < 0 { -1 } else { 0 },
            )
        })
        .collect();
    let r = a.entradas - a.saidas;
    v.push(linha(
        vec!["Total".into(), a.entradas.to_string(), a.saidas.to_string(), r.to_string(), String::new()],
        r.0 < 0,
        true,
        0,
    ));
    v
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let ano = ano(e);
    let a = anual(&e.dados, ano);
    let serie: Vec<_> = a.meses.iter().map(|m| (m.mes, m.entradas, m.saidas)).collect();
    let (colunas, eixo) =
        super::painel::grafico_meses(&serie, AnoMes::de(e.hoje), |m| MESES[m.mes as usize - 1].to_owned());
    let an = ui.global::<An>();
    an.set_ano(ano.to_string().into());
    an.set_cards(modelo(cartoes(&a)));
    an.set_colunas(modelo(colunas));
    an.set_eixo(modelo(eixo));
    an.set_meses(modelo(meses(&a)));
    an.set_cats(modelo(
        a.categorias
            .iter()
            .map(|(nome, mes, total)| {
                let c = std::iter::once(nome.clone())
                    .chain(mes.iter().map(|v| if v.0 == 0 { "—".into() } else { v.numero() }))
                    .chain(std::iter::once(total.numero()));
                linha(c.collect(), false, false, 0)
            })
            .collect(),
    ));
    an.set_fontes(modelo(
        a.fontes
            .iter()
            .map(|g| linha(vec![g.nome.clone(), g.previsto.to_string(), g.realizado.to_string()], false, false, 0))
            .collect(),
    ));
    an.set_lojas(modelo(
        a.lojas
            .iter()
            .take(12)
            .map(|(k, v, n)| linha(vec![k.clone(), format!("{n} compra(s)"), v.to_string()], false, false, 0))
            .collect(),
    ));
}

fn pdf(ui: &Principal, est: &Estado) {
    let (res, ano) = {
        let e = est.borrow();
        let ano = ano(&e);
        (fc_report::pdf::anual(&e.dados, ano, chrono::Local::now().date_naive()), ano)
    };
    match res {
        Ok(bytes) => {
            let nome = format!("relatorio-anual-{ano}.pdf");
            if let Some(caminho) = super::relatorio::salvar_como(ui, &nome, "PDF", "pdf", &bytes) {
                servicos::avisar(ui, "📄 PDF salvo");
                if std::env::var_os("FC_SALVAR").is_none() {
                    let _ = open::that_detached(&caminho);
                }
            }
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ Não consegui gerar o PDF: {erro}")),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let an = ui.global::<An>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    an.on_passo(move |p| {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        ANO.with(|c| c.set(Some(ano(&e) + p)));
        mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    an.on_pdf(move || {
        if let Some(ui) = fraca.upgrade() {
            pdf(&ui, &est);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ano_do_exemplo_tem_total_e_etiquetas() {
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let d = crate::acesso::dados_demo(hoje);
        let a = anual(&d, 2026);
        let l = meses(&a);
        assert_eq!(l.len(), 13, "12 meses e o total");
        assert!(l[12].total);
        assert_eq!(cartoes(&a).len(), 4);
        if a.melhor.is_some() {
            use slint::Model;
            assert!((0..12).any(|i| l[i].c.row_data(0).is_some_and(|t| t.contains("melhor mês"))));
        }
    }
}
