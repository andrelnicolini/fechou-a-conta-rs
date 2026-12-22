//! `Dados::exemplo()`: conjunto pequeno e fixo que preenche as 17 coleções, para os testes dos outros crates.

use crate::entidades::Dados;

impl Dados {
    /// # Panics
    /// Nunca: o JSON é fixo e testado.
    #[must_use]
    pub fn exemplo() -> Self {
        serde_json::from_str(include_str!("exemplo.json")).expect("exemplo.json cabe em Dados")
    }
}

#[cfg(test)]
mod testes {
    use crate::entidades::Dados;

    #[test]
    fn preenche_as_17_colecoes() {
        let d = Dados::exemplo();
        let v = serde_json::to_value(&d).unwrap();
        for c in crate::entidades::COLECOES {
            assert!(v[c].as_array().is_none_or(|a| !a.is_empty()), "coleção vazia: {c}");
        }
        assert_eq!(d.cfg.dispositivo.as_deref(), Some("exemplo"));
        assert_eq!(serde_json::from_value::<Dados>(v).unwrap(), d);
    }
}
