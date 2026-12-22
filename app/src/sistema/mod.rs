//! Integração com o Windows: bandeja, abrir com o Windows, notificações, uma instância só e `--minimizado`.
//! Interface pronta e chamada pelo `main.rs`; o passo 14 preenche cada função (este arquivo é dele).

/// Como o app foi aberto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abertura {
    /// `--minimizado`: aberto pelo Windows na inicialização, vai direto para a bandeja.
    pub minimizado: bool,
}

#[must_use]
pub fn abertura(args: impl IntoIterator<Item = String>) -> Abertura {
    Abertura { minimizado: args.into_iter().any(|a| a == "--minimizado") }
}

/// `true` se esta é a única instância aberta; se já há outra, ela é trazida para frente e esta deve sair.
/// shortcut: sempre `true` até o passo 14 (trava por mutex nomeado do Windows).
#[must_use]
pub fn uma_instancia() -> bool {
    true
}

/// Ícone na bandeja com "Abrir" e "Sair". shortcut: vazio até o passo 14.
pub fn iniciar_bandeja() {}

/// Liga ou desliga "abrir com o Windows". shortcut: vazio até o passo 14.
#[allow(dead_code)]
pub fn abrir_com_windows(_ligar: bool) {}

/// Notificação do Windows (avisos de vencimento). shortcut: vazio até o passo 14.
#[allow(dead_code)]
pub fn notificar(_titulo: &str, _texto: &str) {}

#[cfg(test)]
mod testes {
    #[test]
    fn le_minimizado() {
        assert!(super::abertura(["app".into(), "--minimizado".into()]).minimizado);
        assert!(!super::abertura(["app".into()]).minimizado);
    }
}
