//! Tela "Relatório anual" (`renderAnual`): o ano todo a partir de `fc_core::relatorios::anual`, e o PDF.

use std::cell::Cell;

use fc_core::data::{AnoMes, MESES};
use fc_core::dinheiro::Centavos;
use fc_core::regras::relatorios::{Anual, anual};
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use super::detalhe::{chave, com_chave};
use crate::estado::{AppEstado, Estado};
use crate::{An, LinhaRl, Principal, Resumo};

thread_local! {
    /// O ano escolhido nas setas; sem escolha, o do mês no topo.
    static ANO: Cell<Option<i32>> = const { Cell::new(None) };
}

fn ano(e: &AppEstado) -> i32 {
    ANO.with(Cell::get).unwrap_or(e.mes.ano)
}

fn linha(c: Vec<String>, neg: bool, total: bool, tom: i32) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg, total, tom, ..LinhaRl::default() }
}

fn cartoes(a: &Anual, ano: i32) -> Vec<Resumo> {
    let card = |rotulo: &str, v: Centavos, detalhe: String, tipo: &str| Resumo {
        abre: chave(tipo, ano, ""),
        rotulo: rotulo.into(),
        valor: v.to_string().into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        ..Resumo::default()
    };
    vec![
        Resumo { tom: 1, ..card("Entradas no ano", a.entradas, String::new(), "entradas") },
        Resumo { tom: 2, ..card("Saídas no ano", a.saidas, String::new(), "saidas") },
        card("Resultado do ano", a.entradas - a.saidas, String::new(), "mes"),
        Resumo {
            tom: 2,
            ..card(
                "Média de saídas por mês",
                a.media_saidas,
                format!("{} mês(es) com movimento", a.com_movimento),
                "saidas",
            )
        },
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
            let l = linha(
                vec![
                    format!("{}{etq}", super::comum::mes_maiusculo(m.mes.mes)),
                    m.entradas.to_string(),
                    m.saidas.to_string(),
                    r.to_string(),
                    m.acumulado.to_string(),
                ],
                r.0 < 0,
                false,
                if m.acumulado.0 < 0 { -1 } else { 0 },
            );
            com_chave(l, "mes", m.mes, "")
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
    // um valor que não couber desce inteiro para baixo do R$
    let rs = |v: Centavos| v.to_string().replace('\u{a0}', " ");
    let an = ui.global::<An>();
    an.set_ano(ano.to_string().into());
    an.set_cards(modelo(cartoes(&a, ano)));
    an.set_colunas(modelo(colunas));
    an.set_eixo(modelo(eixo));
    an.set_meses(modelo(meses(&a)));
    // o ano inteiro numa tabela só ou, na janela estreita, um semestre em cada
    let cats = |de: usize, ate: usize| {
        let l = a.categorias.iter().map(|(nome, mes, total)| {
            let c = std::iter::once(nome.clone())
                .chain(mes.iter().take(ate).skip(de).map(|v| if v.0 == 0 { "—".into() } else { rs(*v) }))
                .chain((ate == 12).then(|| rs(*total)));
            com_chave(linha(c.collect(), false, false, 0), "cat", ano, nome)
        });
        modelo(l.collect())
    };
    an.set_cats(cats(0, 12));
    an.set_cats1(cats(0, 6));
    an.set_cats2(cats(6, 12));
    an.set_fontes(modelo(
        a.fontes
            .iter()
            .map(|g| {
                let l = linha(vec![g.nome.clone(), g.previsto.to_string(), g.realizado.to_string()], false, false, 0);
                com_chave(l, "fonte", ano, &g.nome)
            })
            .collect(),
    ));
    an.set_lojas(modelo(
        a.lojas
            .iter()
            .take(12)
            .map(|(k, v, n)| {
                let l = linha(vec![k.clone(), format!("{n} compra(s)"), v.to_string()], false, false, 0);
                com_chave(l, "loja", ano, k)
            })
            .collect(),
    ));
}

fn pdf(ui: &Principal, est: &Estado) {
    let (res, ano) = {
        let e = est.borrow();
        let ano = ano(&e);
        (fc_report::pdf::anual(&e.dados, ano, chrono::Local::now().date_naive()), ano)
    };
    super::relatorio::salvar_pdf(ui, &format!("relatorio-anual-{ano}.pdf"), res);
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
            let e = est.clone();
            super::protegido::para_pdf(&ui, &est, move |ui| pdf(ui, &e));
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
        assert_eq!(cartoes(&a, 2026).len(), 4);
        if a.melhor.is_some() {
            use slint::Model;
            assert!((0..12).any(|i| l[i].c.row_data(0).is_some_and(|t| t.contains("melhor mês"))));
        }
    }
}
