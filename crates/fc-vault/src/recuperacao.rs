//! Código de recuperação dos perfis antigos (24 caracteres em base32). Não se gera mais: só abre arquivos da
//! versão 1 até a pessoa escolher a pergunta secreta.

use zeroize::Zeroizing;

/// O que o usuário digitou → forma canônica (aceita minúsculas, hífens e espaços; 0→O, 1→I, 8→B).
pub(crate) fn normalizar(digitado: &str) -> Zeroizing<String> {
    Zeroizing::new(
        digitado
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| match c.to_ascii_uppercase() {
                '0' => 'O',
                '1' => 'I',
                '8' => 'B',
                x => x,
            })
            .collect(),
    )
}

#[cfg(test)]
mod testes {
    #[test]
    fn aceita_minusculas_e_hifens() {
        assert_eq!(*super::normalizar("abcd-1o8b efgh"), "ABCDIOBBEFGH");
    }
}
