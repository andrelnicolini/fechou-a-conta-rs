//! As abas "Etiquetas" (Meu Fechamento › Relatórios; a das assinaturas está em `assinaturas.rs`) e "Garantias" (Notas Fiscais).

use fc_core::data::{data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::no_mes;
use fc_core::regras::compras::{garantias, por_etiqueta};
use slint::ComponentHandle;

use super::comum::{confirmar_exclusao, gravar, modelo};
use super::gastos::nome_prod;
use crate::estado::{AppEstado, Estado};
use crate::{Cx, LinhaEtq, LinhaGar, Principal, Resumo, servicos};

pub(super) fn card(rot: &str, valor: String, det: String, dinheiro: bool) -> Resumo {
    Resumo { rotulo: rot.into(), valor: valor.into(), detalhe: det.into(), dinheiro, tom: 0, ..Resumo::default() }
}

/// "▲ 12%" ou "▼ 8%".
pub(super) fn variacao(antes: Centavos, agora: Centavos) -> String {
    let p = (agora.0 - antes.0) * 100 / antes.0.max(1);
    format!("{} {}%", if agora > antes { "▲" } else { "▼" }, p.abs())
}

fn mostrar_etiquetas(cx: &Cx, e: &AppEstado) {
    let d = &e.dados;
    let mes = por_etiqueta(d, |x| no_mes(&d.cfg, x, e.mes));
    let tudo = por_etiqueta(d, |_| true);
    cx.set_etiquetas(modelo(
        tudo.into_iter()
            .zip(mes)
            .map(|(t, m)| LinhaEtq {
                nome: t.0.into(),
                n: super::comum::quantas(t.1, "lançamento", "lançamentos").into(),
                mes: m.2.to_string().into(),
                total: t.2.to_string().into(),
            })
            .collect(),
    ));
}

fn mostrar_garantias(cx: &Cx, e: &AppEstado) {
    let l = garantias(&e.dados);
    cx.set_garantias(modelo(
        l.into_iter()
            .map(|g| {
                let falta = dias(e.hoje, g.ate);
                LinhaGar {
                    id: format!("{}:{}", g.conta.as_str(), g.item).into(),
                    produto: nome_prod(&g.produto).into(),
                    loja: nome_prod(&g.loja).into(),
                    comprado: data_br(g.comprado).into(),
                    ate: data_br(g.ate).into(),
                    sit: match falta {
                        ..0 => "Acabou".into(),
                        0 => "Acaba hoje".into(),
                        1 => "Falta 1 dia".into(),
                        n => format!("Faltam {n} dias").into(),
                    },
                    urgente: (0..=30).contains(&falta),
                }
            })
            .collect(),
    ));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let cx = ui.global::<Cx>();
    match e.vis.as_str() {
        "assinaturas" | "assinaturas-cad" => super::assinaturas::mostrar(&cx, e),
        "etiquetas" => mostrar_etiquetas(&cx, e),
        "garantias" => mostrar_garantias(&cx, e),
        _ => {}
    }
}

fn tirar_garantia(d: &mut Dados, id: &str) -> bool {
    let Some((conta, item)) = id.rsplit_once(':') else { return false };
    let Ok(item) = item.parse::<usize>() else { return false };
    d.contas
        .iter_mut()
        .find(|c| c.id == Id(conta.to_owned()))
        .and_then(|c| c.nota.as_mut()?.itens.as_mut()?.get_mut(item))
        .is_some_and(|i| i.extras.remove("garantia").is_some())
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cx = ui.global::<Cx>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cx.on_tirar_garantia(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        confirmar_exclusao(&ui, "Tirar a garantia deste produto? A nota fica como está.", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            if tirar_garantia(&mut e.dados, &id) {
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "🗑️ Garantia tirada");
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tira_a_garantia_uma_vez() {
        let mut d: Dados = serde_json::from_value(serde_json::json!({ "contas": [
            { "id": "3", "desc": "Loja", "valor": 1, "venc": "2026-12-01", "nota": { "itens": [{ "desc": "Fone", "valor": 2_200, "garantia": "2027-01-01" }] } }
        ]}))
        .unwrap();
        assert_eq!(variacao(Centavos(2_500), Centavos(2_200)), "▼ 12%");
        assert!(tirar_garantia(&mut d, "3:0") && !tirar_garantia(&mut d, "3:0") && !tirar_garantia(&mut d, "3:9"));
    }
}
