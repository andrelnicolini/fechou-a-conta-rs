//! Configurações › Listas e telas: "🧱 Colunas visíveis" (`cfg.colsOcultas`, a lista `COLS` do original).
//! Quem esconde a coluna é `contas::mostrar`, que pergunta a `visivel`.

use fc_core::entidades::Dados;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::{CfListas, ColunaVis, Principal, servicos};

/// `COLS`: chave em `colsOcultas` e rótulo.
const COLS: [(&str, &str); 2] =
    [("contas:info", "Contas agrupadas: banco e parcelas"), ("contas:prazo", "Contas agrupadas: prazo")];

fn ocultas(d: &Dados) -> impl Iterator<Item = &str> {
    d.cfg.extras.get("colsOcultas").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
}

/// A coluna `k` (ex.: "contas:prazo") aparece? Padrão: todas.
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
        assert!(visivel(&d, "contas:prazo"));
        mudar(&mut d, "contas:prazo", false);
        mudar(&mut d, "contas:prazo", false);
        assert!(!visivel(&d, "contas:prazo"));
        assert_eq!(d.cfg.extras["colsOcultas"].as_array().unwrap().len(), 1, "não repete");
        mudar(&mut d, "contas:prazo", true);
        assert!(visivel(&d, "contas:prazo"));
    }
}
