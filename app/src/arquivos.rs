//! As janelas "Abrir" e "Salvar" do Windows e a abertura de arquivos no programa deles. Abertas na thread da interface,
//! de dentro de um clique, essas janelas disputam as mensagens com a tela: o processador dispara, a janela não aparece
//! e o app congela. Aqui cada uma roda na thread dela, presa à janela do app.

use std::cell::Cell;
use std::ffi::OsString;
use std::path::PathBuf;

use rfd::{AsyncFileDialog, FileHandle};
use slint::ComponentHandle;

use crate::{Principal, servicos, trabalho};

thread_local! {
    /// Já há uma janela de arquivo aberta: o segundo clique não abre outra.
    static ABERTA: Cell<bool> = const { Cell::new(false) };
}

/// A janela, com o título e na frente do app.
pub fn janela(ui: &Principal, titulo: &str) -> AsyncFileDialog {
    AsyncFileDialog::new().set_title(titulo).set_parent(&ui.window().window_handle())
}

/// Espera a pessoa escolher, sem prender a tela, e roda `depois`. Nada acontece se ela desistir.
pub fn escolher<T: 'static>(
    ui: &Principal,
    resposta: impl Future<Output = Option<T>> + 'static,
    depois: impl FnOnce(&Principal, T) + 'static,
) {
    if ABERTA.replace(true) {
        return;
    }
    let fraca = ui.as_weak();
    let tarefa = slint::spawn_local(async move {
        let escolha = resposta.await;
        ABERTA.set(false);
        if let (Some(x), Some(ui)) = (escolha, fraca.upgrade()) {
            depois(&ui, x);
        }
    });
    if tarefa.is_err() {
        ABERTA.set(false);
    }
}

pub fn caminho(f: &FileHandle) -> PathBuf {
    f.path().to_path_buf()
}

/// Abre um arquivo, pasta ou endereço no programa dele. Avisa só se não deu.
pub fn abrir(ui: &Principal, alvo: impl Into<OsString>) {
    let (alvo, fraca) = (alvo.into(), ui.as_weak());
    trabalho::em_segundo_plano(
        move || open::that_detached(alvo),
        move |r| {
            if let (Err(erro), Some(ui)) = (r, fraca.upgrade()) {
                servicos::avisar(&ui, &format!("⚠️ Não consegui abrir: {erro}"));
            }
        },
    );
}
