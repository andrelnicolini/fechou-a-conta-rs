//! Código de recuperação: 24 caracteres em base32 (120 bits), mostrado uma vez, em grupos de 4.

use std::fmt;

use rand::Rng;
use secrecy::{ExposeSecret, SecretString};
use zeroize::Zeroizing;

const ALFABETO: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// O código só sai daqui formatado para mostrar ao usuário.
pub struct CodigoRecuperacao(SecretString);

impl CodigoRecuperacao {
    pub(crate) fn gerar() -> Self {
        let mut bytes = Zeroizing::new([0u8; 24]);
        rand::rng().fill_bytes(bytes.as_mut());
        let s: String = bytes.iter().map(|b| char::from(ALFABETO[usize::from(b & 31)])).collect(); // 256 % 32 == 0: sem viés
        Self(s.into())
    }

    /// Sem hífens nem espaços, em maiúsculas: a forma usada para derivar a chave.
    pub(crate) fn normalizado(&self) -> Zeroizing<String> {
        normalizar(self.0.expose_secret())
    }

    /// "ABCD-EFGH-IJKL-MNOP-QRST-UVWX", para mostrar uma única vez.
    #[must_use]
    pub fn para_mostrar(&self) -> Zeroizing<String> {
        let s = self.0.expose_secret();
        Zeroizing::new(
            s.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap_or_default()).collect::<Vec<_>>().join("-"),
        )
    }
}

impl fmt::Debug for CodigoRecuperacao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CodigoRecuperacao(***)")
    }
}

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
    use super::*;

    #[test]
    fn formato() {
        let c = CodigoRecuperacao::gerar();
        let n = c.normalizado();
        assert_eq!(n.len(), 24);
        assert!(n.bytes().all(|b| ALFABETO.contains(&b)));
        let m = c.para_mostrar();
        assert_eq!(m.len(), 29);
        assert_eq!(normalizar(&m.to_lowercase()), n);
        assert_ne!(CodigoRecuperacao::gerar().normalizado(), n);
    }
}
