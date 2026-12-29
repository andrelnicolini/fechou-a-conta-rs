//! O que o original não tem: calendário, previsão e dívidas (Planejamento), patrimônio (Meus Bancos) e metas (Minhas
//! Vendas). O formato dos dados não muda:
//! o que é novo fica em `extras`, que o tablet e os backups já levam.

use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::{Pl, Principal};

pub mod agenda;
pub mod dividas;
pub mod metas;
pub mod patrimonio;

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    match e.vis.as_str() {
        "previsao" => agenda::mostrar_previsao(ui, e),
        "patrimonio" => patrimonio::mostrar(ui, e),
        "dividas" => dividas::mostrar(ui, e),
        "metas" => metas::mostrar(ui, e),
        _ => agenda::mostrar(ui, e),
    }
}

/// Cancelou uma janela ou saiu do perfil: apaga o que ficou digitado.
pub fn limpar(ui: &Principal) {
    let pl = ui.global::<Pl>();
    patrimonio::limpar(&pl);
    dividas::limpar(&pl);
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    agenda::ligar(ui, estado);
    patrimonio::ligar(ui, estado);
    dividas::ligar(ui, estado);
    metas::ligar(ui, estado);
}
