//! Configurações › Listas e telas: "🧱 Colunas visíveis" (`cfg.colsOcultas`, a lista `COLS` do original).
//! Quem esconde a coluna são as telas: `contas::mostrar` e `receb::mostrar` perguntam a `visivel`.

use fc_core::entidades::Dados;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::{CfListas, ColunaVis, Principal, servicos};

/// `COLS`: chave em `colsOcultas` e rótulo.
const COLS: [(&str, &str); 6] = [
    ("contas:info", "Contas: banco / parcelas"),
    ("contas:prazo", "Contas: prazo"),
    ("receb:2", "Entradas: descrição"),
    ("receb:3", "Entradas: previsão"),
    ("receb:4", "Entradas: banco"),
    ("receb:6", "Entradas: situação"),
];

fn ocultas(d: &Dados) -> impl Iterator<Item = &str> {
    d.cfg.extras.get("colsOcultas").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
}

/// A coluna `k` (ex.: "receb:4") aparece? Padrão: todas.
pub fn visivel(d: &Dados, k: &str) -> bool {
    !ocultas(d).any(|x| x == k)
}

fn mudar(d: &mut Dados, k: &str, ver: bool) {
    let mut l: Vec<Value> = ocultas(d).filter(|x| *x != k).map(Value::from).collect();
    if !ver {
        l.push(k.into());
    }
    d.cfg.extras.insert("colsOcultas".into(), Value::Array(l));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    ui.global::<CfListas>().set_cols(modelo(
        COLS.iter().map(|(k, rot)| ColunaVis { rotulo: (*rot).into(), ver: visivel(d, k) }).collect(),
    ));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<CfListas>().on_marcar(move |i, ver| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some((k, _)) = usize::try_from(i).ok().and_then(|i| COLS.get(i)) else { return };
        let mut e = est.borrow_mut();
        mudar(&mut e.dados, k, ver);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "✅ Salvo");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;

    #[test]
    fn esconder_e_mostrar_coluna() {
        let mut d = dados_novos();
        assert!(visivel(&d, "receb:4"));
        mudar(&mut d, "receb:4", false);
        mudar(&mut d, "receb:4", false);
        assert!(!visivel(&d, "receb:4"));
        assert_eq!(d.cfg.extras["colsOcultas"].as_array().unwrap().len(), 1, "não repete");
        mudar(&mut d, "receb:4", true);
        assert!(visivel(&d, "receb:4"));
    }
}
