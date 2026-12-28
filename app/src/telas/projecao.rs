//! Tela "Projeção dos próximos 3 meses" (`renderProjecao`): cartões, a tabela mês a mês e as maiores saídas.

use fc_core::data::{AnoMes, MESES_LONGOS};
use fc_core::dinheiro::Centavos;
use fc_core::regras::relatorios::{MesProjecao, projecao};
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use crate::estado::{AppEstado, Estado};
use crate::{LinhaRl, Pj, Principal, Resumo};

/// `nomeMes`: "janeiro/27".
pub fn nome_mes(m: AnoMes) -> String {
    format!("{}/{:02}", MESES_LONGOS[m.mes as usize - 1], m.ano % 100)
}

fn linha(c: Vec<String>, neg: bool, tom: i32) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg, total: false, tom }
}

fn card(rotulo: String, valor: String, detalhe: String) -> Resumo {
    Resumo { rotulo: rotulo.into(), valor: valor.into(), detalhe: detalhe.into(), dinheiro: true, ..Resumo::default() }
}

fn cartoes(bancos: Centavos, meses: &[MesProjecao]) -> Vec<Resumo> {
    let mut v = vec![card("Saldo nos bancos hoje".into(), bancos.to_string(), String::new())];
    v.extend(meses.iter().map(|l| {
        card(
            format!("Sobra / falta em {}", nome_mes(l.mes)),
            l.sobra.to_string(),
            format!("saldo estimado: {}", l.saldo),
        )
    }));
    // o pior mês (o primeiro, em empate), só quando o saldo fica negativo
    if let Some(p) = meses.iter().reduce(|a, b| if b.saldo < a.saldo { b } else { a }).filter(|p| p.saldo.0 < 0) {
        v.push(Resumo {
            rotulo: "⚠️ Atenção".into(),
            valor: nome_mes(p.mes).into(),
            detalhe: format!("o saldo estimado fica em {}", p.saldo).into(),
            dinheiro: false,
            ..Resumo::default()
        });
    }
    v
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (bancos, meses, maiores) = projecao(&e.dados, e.hoje);
    let pj = ui.global::<Pj>();
    pj.set_cards(modelo(cartoes(bancos, &meses)));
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

pub fn ligar(_ui: &Principal, _estado: &Estado) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_do_mes_e_aviso_do_pior_mes() {
        assert_eq!(nome_mes(AnoMes { ano: 2027, mes: 1 }), "janeiro/27");
        let m = |mes, saldo| MesProjecao {
            mes: AnoMes { ano: 2027, mes },
            entradas: Centavos(0),
            estimada: false,
            fixas: Centavos(0),
            parcelas: Centavos(0),
            outras: Centavos(0),
            saidas: Centavos(0),
            sobra: Centavos(0),
            saldo: Centavos(saldo),
        };
        assert_eq!(cartoes(Centavos(0), &[m(1, 100), m(2, 50)]).len(), 3, "sem saldo negativo, sem aviso");
        let c = cartoes(Centavos(0), &[m(1, 100), m(2, -50), m(3, -20)]);
        assert_eq!(c.last().map(|r| r.valor.to_string()), Some("fevereiro/27".into()));
    }
}
