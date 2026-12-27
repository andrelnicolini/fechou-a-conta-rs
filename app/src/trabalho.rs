//! Trabalho pesado (abrir o cofre, ler documentos, gerar PDF, sincronizar) fora da thread da interface: roda numa
//! thread própria e devolve o resultado para a interface com `slint::invoke_from_event_loop`.
#![allow(dead_code, reason = "usado pelas telas a partir do passo 12b")]

/// Roda `tarefa` em outra thread e depois `depois(resultado)` na thread da interface.
pub fn em_segundo_plano<T: Send + 'static>(
    tarefa: impl FnOnce() -> T + Send + 'static,
    depois: impl FnOnce(T) + Send + 'static,
) {
    std::thread::spawn(move || {
        // a falha já foi para o `erros.txt`; sem o aviso, a tela esperaria para sempre
        let Ok(r) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(tarefa)) else {
            let _ = slint::invoke_from_event_loop(crate::acesso::tela::tarefa_falhou);
            return;
        };
        // só falha se o laço da interface já terminou (app fechando): aí não há a quem devolver
        let _ = slint::invoke_from_event_loop(move || depois(r));
    });
}
