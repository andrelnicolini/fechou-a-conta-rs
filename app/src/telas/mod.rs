//! Uma pasta por tela: cada passo 13 mexe só no seu `src/telas/<tela>.rs` e `ui/telas/<tela>.slint`.

use crate::Principal;
use crate::estado::Estado;

pub mod anual;
pub mod aplic;
pub mod bancos;
pub mod cartoes;
pub mod categorias;
pub mod comissoes;
pub mod comparar;
mod comum;
pub mod config;
pub mod contas;
pub mod entradas;
pub mod envio;
pub mod extrato;
pub mod fechamento;
pub mod gastos;
pub mod lojas;
pub mod motivos;
pub mod notas;
pub mod painel;
pub mod pix;
pub mod projecao;
pub mod receb;
pub mod relatorio;
pub mod saldos;
pub mod sobre;

/// Chamado uma vez pelo `main.rs`, depois de montar a janela.
pub fn ligar_todas(ui: &Principal, estado: &Estado) {
    painel::ligar(ui, estado);
    contas::ligar(ui, estado);
    receb::ligar(ui, estado);
    comissoes::ligar(ui, estado);
    cartoes::ligar(ui, estado);
    bancos::ligar(ui, estado);
    pix::ligar(ui, estado);
    aplic::ligar(ui, estado);
    saldos::ligar(ui, estado);
    extrato::ligar(ui, estado);
    fechamento::ligar(ui, estado);
    relatorio::ligar(ui, estado);
    anual::ligar(ui, estado);
    projecao::ligar(ui, estado);
    comparar::ligar(ui, estado);
    entradas::ligar(ui, estado);
    categorias::ligar(ui, estado);
    motivos::ligar(ui, estado);
    notas::ligar(ui, estado);
    envio::ligar(ui, estado);
    gastos::ligar(ui, estado);
    lojas::ligar(ui, estado);
    sobre::ligar(ui, estado);
    config::ligar(ui, estado);
}

/// Redesenha a tela aberta com o estado atual; chamado pelo `main::mostrar` a cada mudança.
pub fn mostrar(ui: &Principal, e: &crate::estado::AppEstado) {
    match e.tela {
        "contas" => contas::mostrar(ui, e),
        "receb" => receb::mostrar(ui, e),
        "entradas" => entradas::mostrar(ui, e),
        "categorias" => categorias::mostrar(ui, e),
        "comissoes" => comissoes::mostrar(ui, e),
        "bancos" => bancos::mostrar(ui, e),
        "pix" => pix::mostrar(ui, e),
        "aplic" => aplic::mostrar(ui, e),
        "cartoes" => cartoes::mostrar(ui, e),
        "lojas" => lojas::mostrar(ui, e),
        "gastos" => gastos::mostrar(ui, e),
        "notas" => notas::mostrar(ui, e),
        "painel" => painel::mostrar(ui, e),
        "relatorio" => relatorio::mostrar(ui, e),
        "config" => config::mostrar(ui, e),
        "sobre" => sobre::mostrar(ui, e),
        "motivos" => motivos::mostrar(ui, e),
        "projecao" => projecao::mostrar(ui, e),
        "comparar" => comparar::mostrar(ui, e),
        "anual" => anual::mostrar(ui, e),
        "fechamento" => fechamento::mostrar(ui, e),
        "saldos" => saldos::mostrar(ui, e),
        "extrato" => extrato::mostrar(ui, e),
        _ => {}
    }
}
