//! Configurações › Comportamento e atalhos: "⌨️ Atalhos de teclado" (`cfg.atalhosOff`). As opções simples da seção
//! ficam no quadro comum de opções (config.rs).

use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::registro::ATALHOS;
use crate::telas::comum::{gravar, modelo};
use crate::{CfAtalhos, ColunaVis, Principal, servicos};

/// Liga ou desliga o atalho `k` em `atalhosOff`.
fn mudar(d: &mut fc_core::entidades::Dados, k: &str, ligado: bool) {
    let mut l: Vec<Value> = d
        .cfg
        .extras
        .get("atalhosOff")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|x| *x != k)
        .cloned()
        .collect();
    if !ligado {
        l.push(k.into());
    }
    d.cfg.extras.insert("atalhosOff".into(), Value::Array(l));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let off = e.atalhos_desligados();
    ui.global::<CfAtalhos>().set_lista(modelo(
        ATALHOS
            .iter()
            .map(|(k, teclas, oque)| ColunaVis {
                rotulo: format!("{teclas}  —  {oque}").into(),
                ver: !off.iter().any(|x| x == k),
            })
            .collect(),
    ));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<CfAtalhos>().on_marcar(move |i, ligado| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some((k, _, _)) = usize::try_from(i).ok().and_then(|i| ATALHOS.get(i)) else { return };
        let mut e = est.borrow_mut();
        mudar(&mut e.dados, k, ligado);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "✅ Salvo");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desligar_e_religar_atalho() {
        let mut d = crate::acesso::dados_novos();
        mudar(&mut d, "ctrlK", false);
        mudar(&mut d, "esc", false);
        mudar(&mut d, "ctrlK", true);
        assert_eq!(d.cfg.extras["atalhosOff"], serde_json::json!(["esc"]));
    }
}
