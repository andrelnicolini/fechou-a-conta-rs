//! Uma pasta por tela: cada passo 13 mexe só no seu `src/telas/<tela>.rs` e `ui/telas/<tela>.slint`.

use crate::Principal;
use crate::estado::Estado;

pub mod anual;
pub mod aplic;
pub mod assinaturas;
pub mod bancos;
pub mod cadastros;
pub mod cartoes;
pub mod categorias;
pub mod comissoes;
pub mod comparar;
pub mod compras;
pub mod comprovante;
pub mod comum;
pub mod config;
pub mod contas;
pub mod detalhe;
pub mod dolar;
pub mod entradas;
pub mod envio;
pub mod extrato;
pub mod extratos;
pub mod fechamento;
pub mod frase;
pub mod gastos;
pub mod imposto;
pub mod lojas;
pub mod motivos;
pub mod notas;
pub mod pagar;
pub mod pagas;
pub mod painel;
pub mod pedidos;
pub mod pix;
pub mod planejar;
pub mod plataformas;
pub mod produtos;
pub mod projecao;
pub mod protegido;
pub mod receb;
pub mod relatorio;
pub mod saldos;
pub mod sobre;
pub mod transferir;

/// Chamado uma vez pelo `main.rs`, depois de montar a janela.
pub fn ligar_todas(ui: &Principal, estado: &Estado) {
    protegido::ligar(ui);
    painel::ligar(ui, estado);
    contas::ligar(ui, estado);
    pagar::ligar(ui, estado);
    receb::ligar(ui, estado);
    comissoes::ligar(ui, estado);
    cartoes::ligar(ui, estado);
    bancos::ligar(ui, estado);
    pix::ligar(ui, estado);
    aplic::ligar(ui, estado);
    transferir::ligar(ui, estado);
    saldos::ligar(ui, estado);
    extratos::ligar(ui, estado);
    extrato::ligar(ui, estado);
    fechamento::ligar(ui, estado);
    relatorio::ligar(ui, estado);
    anual::ligar(ui, estado);
    comparar::ligar(ui, estado);
    cadastros::ligar(ui, estado);
    notas::ligar(ui, estado);
    envio::ligar(ui, estado);
    gastos::ligar(ui, estado);
    lojas::ligar(ui, estado);
    planejar::ligar(ui, estado);
    imposto::ligar(ui, estado);
    compras::ligar(ui, estado);
    assinaturas::ligar(ui, estado);
    pedidos::ligar(ui, estado);
    produtos::ligar(ui, estado);
    dolar::ligar(ui, estado);
    detalhe::ligar(ui, estado);
    sobre::ligar(ui, estado);
    config::ligar(ui, estado);
}

/// Redesenha a tela aberta com o estado atual; chamado pelo `main::mostrar` a cada mudança.
pub fn mostrar(ui: &Principal, e: &crate::estado::AppEstado) {
    cadastros::mostrar(ui, e);
    transferir::mostrar(ui, e);
    match e.tela {
        "contas" => {
            contas::mostrar(ui, e);
            receb::mostrar(ui, e);
        }
        "comissoes" if e.vis == "produtos" => produtos::mostrar(ui, e),
        "comissoes" => {
            comissoes::mostrar(ui, e);
            if e.vis == "plataformas" {
                plataformas::mostrar(ui, e);
            }
        }
        "bancos" => bancos::mostrar(ui, e),
        "aplic" => aplic::mostrar(ui, e),
        "cartoes" => cartoes::mostrar(ui, e),
        "lojas" => lojas::mostrar(ui, e),
        "gastos" => gastos::mostrar(ui, e),
        "notas" => notas::mostrar(ui, e),
        "painel" => painel::mostrar(ui, e),
        "relatorio" => relatorio::mostrar(ui, e),
        "config" => config::mostrar(ui, e),
        "imposto" => imposto::mostrar(ui, e),
        "compras" if e.vis == "marketplace" => pedidos::mostrar(ui, e),
        "compras" => compras::mostrar(ui, e),
        "planejar" => planejar::mostrar(ui, e),
        "sobre" => sobre::mostrar(ui, e),
        "comparar" => comparar::mostrar(ui, e),
        "anual" => anual::mostrar(ui, e),
        "fechamento" => fechamento::mostrar(ui, e),
        "saldos" => saldos::mostrar(ui, e),
        "extratos" => extratos::mostrar(ui, e),
        "extrato" => extrato::mostrar(ui, e),
        _ => {}
    }
    detalhe::mostrar(ui, e);
}
