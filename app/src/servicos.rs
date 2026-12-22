//! Serviços comuns às telas: aviso (toast), confirmação e sons. Rodam na thread da interface.
#![allow(dead_code, reason = "usado pelas telas a partir do passo 12b")]

use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, Timer};

use crate::Principal;

thread_local! {
    static TEMPO_AVISO: Timer = Timer::default();
    static AO_CONFIRMAR: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
}

/// Mostra um aviso embaixo da janela por 3,5 s (o `toast` do original). Um aviso novo substitui o anterior.
pub fn avisar(ui: &Principal, texto: &str) {
    ui.set_aviso(texto.into());
    ui.set_aviso_visivel(true);
    let fraca = ui.as_weak();
    TEMPO_AVISO.with(|t| {
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(3500), move || {
            if let Some(ui) = fraca.upgrade() {
                ui.set_aviso_visivel(false);
            }
        });
    });
}

/// Pergunta antes de uma ação; `sim` só roda se a pessoa confirmar.
pub fn confirmar(ui: &Principal, texto: &str, sim: impl FnOnce() + 'static) {
    AO_CONFIRMAR.with(|c| *c.borrow_mut() = Some(Box::new(sim)));
    ui.set_confirmar_texto(texto.into());
    ui.set_confirmar_visivel(true);
}

/// Liga a resposta do diálogo de confirmação (chamado uma vez pelo `main.rs`).
pub fn ligar(ui: &Principal) {
    let fraca = ui.as_weak();
    ui.on_confirmar_resposta(move |sim| {
        if let Some(ui) = fraca.upgrade() {
            ui.set_confirmar_visivel(false);
        }
        let acao = AO_CONFIRMAR.with(|c| c.borrow_mut().take());
        if let Some(acao) = acao.filter(|_| sim) {
            acao();
        }
    });
}

/// Sons do original (`tocar`): pagar, receber, erro…
#[derive(Clone, Copy, Debug)]
pub enum Som {
    Pago,
    Recebido,
    Erro,
}

/// shortcut: sem som ainda; o passo 12c toca os sons (com o liga/desliga `sons` das Configurações).
pub fn tocar(_som: Som) {}
