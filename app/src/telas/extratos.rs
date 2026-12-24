//! Tela "Extratos das contas" (não existe no original): os lançamentos do banco, importados do CSV ou OFX, por conta e
//! mês, com o saldo depois de cada um. Ligar cada lançamento a uma conta do app fica em "Conciliação bancária".

use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, LinhaExtrato};
use fc_core::id::Id;
use slint::ComponentHandle;

use super::comum::{maior_palavra, modelo, opcoes};
use crate::estado::{AppEstado, Estado};
use crate::{Et, LinhaEt, Principal};

/// Os lançamentos da conta, do mais antigo para o mais novo, com o saldo depois de cada um; `None` se nenhum arquivo
/// trouxe saldo. O saldo volta do próximo que veio num arquivo: assim um mês não importado no meio não estraga os de
/// antes dele.
fn com_saldo<'a>(d: &'a Dados, banco: &Id) -> Vec<(&'a LinhaExtrato, Option<Centavos>)> {
    let mut v: Vec<(&LinhaExtrato, Option<Centavos>)> = d
        .extrato
        .iter()
        .filter(|l| l.banco_id.as_ref() == Some(banco))
        .map(|l| (l, l.extras.get("saldo").and_then(|s| serde_json::from_value(s.clone()).ok())))
        .collect();
    v.sort_by_key(|x| x.0.data);
    // o que foi importado antes de o app guardar o saldo na linha: vale o do último extrato
    if let Some(s) = d.bancos.iter().find(|b| b.id == *banco).and_then(|b| b.saldo_extrato.as_ref())
        && let Some(x) = v.iter_mut().rfind(|x| x.0.data <= s.data)
    {
        x.1 = x.1.or(Some(s.valor));
    }
    let mut depois = None;
    for x in v.iter_mut().rev() {
        x.1 = x.1.or(depois);
        depois = x.1.map(|s| s - x.0.valor);
    }
    // os mais novos que o último saldo conhecido
    let mut antes = None;
    for x in &mut v {
        x.1 = x.1.or(antes.map(|s: Centavos| s + x.0.valor));
        antes = x.1;
    }
    v
}

fn banco_escolhido(ui: &Principal, d: &Dados) -> Option<Id> {
    let i = usize::try_from(ui.global::<Et>().get_banco()).unwrap_or(0);
    d.bancos.get(i).or(d.bancos.first()).map(|b| b.id.clone())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let et = ui.global::<Et>();
    et.set_bancos(opcoes(d.bancos.iter().map(|b| b.nome.as_str().into()).collect()));
    let Some(banco) = banco_escolhido(ui, d) else {
        et.set_linhas(modelo(Vec::new()));
        et.set_vazio("Cadastre suas contas bancárias primeiro (Cadastros › Contas bancárias).".into());
        return;
    };
    et.set_banco(d.bancos.iter().position(|b| b.id == banco).and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
    let linhas: Vec<_> = com_saldo(d, &banco).into_iter().filter(|x| AnoMes::de(x.0.data) == e.mes).collect();
    et.set_vazio(format!("Nenhum lançamento desta conta em {}: importe o arquivo do banco.", e.rotulo_mes()).into());
    et.set_largo(maior_palavra(linhas.iter().map(|x| x.0.desc.as_str())));
    let soma = |sinal: i64| linhas.iter().map(|x| x.0.valor).filter(|v| v.0 * sinal > 0).sum::<Centavos>();
    et.set_entrou(soma(1).to_string().into());
    et.set_saiu(soma(-1).to_string().into());
    et.set_linhas(modelo(
        linhas
            .into_iter()
            .map(|(l, s)| LinhaEt {
                data: data_br(l.data, "%d/%m/%Y").into(),
                desc: l.desc.as_str().into(),
                valor: l.valor.to_string().into(),
                neg: l.valor.0 < 0,
                saldo: s.map_or_else(|| "—".into(), |s| s.to_string().into()),
            })
            .collect(),
    ));
}

/// "Ver o extrato", em Saldos do mês: abre já na conta.
pub fn abrir(ui: &Principal, estado: &Estado, banco: &str) {
    let i = estado.borrow().dados.bancos.iter().position(|b| b.id.as_str() == banco);
    ui.global::<Et>().set_banco(i.and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
    ui.invoke_ir_para("extratos".into(), "".into());
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let et = ui.global::<Et>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_filtrar(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_importar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let banco = banco_escolhido(&ui, &est.borrow().dados);
        super::extrato::escolher_e_importar(&ui, &est, banco);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::Extras;

    fn linha(data: &str, valor: i64, saldo: Option<i64>) -> LinhaExtrato {
        let mut extras = Extras::default();
        if let Some(s) = saldo {
            extras.insert("saldo".into(), s.into());
        }
        LinhaExtrato {
            id: crate::acesso::novo_id(),
            banco_id: Some(Id("b".into())),
            data: data.parse().unwrap(),
            desc: String::new(),
            valor: Centavos(valor),
            fitid: None,
            conc: None,
            extras,
        }
    }

    #[test]
    fn saldo_depois_de_cada_lancamento() {
        let extrato = vec![
            linha("2026-12-10", -5_000, Some(45_000)),
            linha("2026-10-02", 10_000, None),
            linha("2026-10-05", -3_000, Some(20_000)),
            // novembro não foi importado
            linha("2026-12-01", 20_000, None),
            linha("2026-12-15", 1_000, None),
        ];
        let mut d = Dados { extrato, ..Dados::default() };
        let s: Vec<_> = com_saldo(&d, &Id("b".into())).iter().map(|x| x.1.unwrap().0).collect();
        assert_eq!(s, [23_000, 20_000, 50_000, 45_000, 46_000]);
        d.extrato.iter_mut().for_each(|l| l.extras.clear());
        assert!(com_saldo(&d, &Id("b".into())).iter().all(|x| x.1.is_none()), "sem saldo em arquivo nenhum");
        assert_eq!(com_saldo(&d, &Id("outro".into())).len(), 0);
    }
}
