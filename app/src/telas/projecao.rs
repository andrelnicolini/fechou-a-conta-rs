//! Os próximos 3 meses (`renderProjecao`), no fim de Planejamento › Previsão: mês a mês e as maiores saídas.

use fc_core::data::AnoMes;
use fc_core::regras::relatorios::projecao;
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use crate::estado::AppEstado;
use crate::{LinhaRl, Pj, Principal};

/// `nomeMes`: "Janeiro/27".
fn nome_mes(m: AnoMes) -> String {
    format!("{}/{:02}", super::comum::mes_maiusculo(m.mes), m.ano % 100)
}

fn linha(c: Vec<String>, neg: bool, tom: i32) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg, total: false, tom, ..LinhaRl::default() }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (_, meses, maiores) = projecao(&e.dados, e.hoje);
    let pj = ui.global::<Pj>();
    pj.set_meses(modelo(
        meses
            .iter()
            .map(|l| {
                let ent = format!("{}{}", l.entradas, if l.estimada { " *" } else { "" });
                // as contas fixas saíram do app: as antigas entram em "Outras contas"
                let c = [l.parcelas, l.fixas + l.outras, l.saidas, l.sobra, l.saldo].map(|v| v.to_string());
                linha(
                    [nome_mes(l.mes), ent].into_iter().chain(c).collect(),
                    l.sobra.0 < 0,
                    if l.saldo.0 < 0 { -1 } else { 0 },
                )
            })
            .collect(),
    ));
    pj.set_maiores(modelo(
        maiores
            .into_iter()
            .map(|x| {
                let tipo = if x.tipo == "Fixa" { "Conta" } else { x.tipo };
                linha(vec![nome_mes(x.mes), x.desc, tipo.into(), x.valor.to_string()], false, 0)
            })
            .collect(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_do_mes() {
        assert_eq!(nome_mes(AnoMes { ano: 2027, mes: 1 }), "Janeiro/27");
    }
}
