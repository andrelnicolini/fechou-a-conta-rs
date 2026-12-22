//! Ids de texto, preservados do app original (ADR 0004).

use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(pub String);

impl Id {
    /// Id novo no formato de `uid()`: milissegundos em base 36 + 5 caracteres sorteados.
    /// `sorteio` vem de fora para o domínio continuar puro.
    #[must_use]
    pub fn novo(agora_ms: u64, sorteio: u64) -> Self {
        let mut s = base36(agora_ms);
        let mut r = base36(sorteio % 36u64.pow(5));
        while r.len() < 5 {
            r.insert(0, '0');
        }
        s.push_str(&r);
        Self(s)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn base36(mut n: u64) -> String {
    const D: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut v = Vec::new();
    loop {
        v.push(D[usize::try_from(n % 36).unwrap_or(0)]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    v.reverse();
    String::from_utf8(v).unwrap_or_default()
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Id {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn formato_de_uid() {
        let id = Id::novo(1_781_528_400_000, 35);
        assert_eq!(id.as_str(), format!("{}0000z", base36(1_781_528_400_000)));
        assert_eq!(id.as_str().len(), base36(1_781_528_400_000).len() + 5);
        assert_eq!(base36(0), "0");
        assert_eq!(base36(36), "10");
    }
}
