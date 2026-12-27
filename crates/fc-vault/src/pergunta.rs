//! Pergunta secreta (como no app antigo): a resposta, sem acentos, maiúsculas e espaços repetidos, abre uma cópia
//! da chave do banco.

use zeroize::Zeroizing;

/// As perguntas do app antigo.
pub const PERGUNTAS: [&str; 6] = [
    "Em que cidade sua mãe nasceu?",
    "Qual foi o seu primeiro carro?",
    "Qual o apelido que você tinha na infância?",
    "Qual o nome da sua primeira escola?",
    "Qual o nome do seu melhor amigo de infância?",
    "Qual o nome do seu primeiro animal de estimação?",
];

/// Menos que isso é fácil demais de adivinhar. Vale para respostas novas: as curtas de antes continuam abrindo.
pub const MINIMO: usize = 8;

/// "  São   Paulo " e "sao paulo" viram a mesma resposta.
#[must_use]
pub fn normalizar(resposta: &str) -> Zeroizing<String> {
    let sem: String = resposta
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            x => x,
        })
        .collect();
    Zeroizing::new(sem.split_whitespace().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod testes {
    #[test]
    fn ignora_acento_caixa_e_espacos() {
        assert_eq!(*super::normalizar("  São   PAULO "), "sao paulo");
        assert_eq!(super::normalizar("Conceição"), super::normalizar("conceicao"));
    }
}
