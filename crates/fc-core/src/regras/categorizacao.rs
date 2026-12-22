//! Regras de `categorizacao`: chave da descrição e categorias aprendidas.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// `semAcento`: sem acentos, minúsculas, sem espaços nas pontas.
#[must_use]
pub fn sem_acento(s: &str) -> String {
    let t: String = s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase();
    t.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_owned()
}

/// `chaveDesc`: descrição sem números e pontuação, para "PIX ENEL 12/11" e "Pix Enel 10/12" virarem a mesma chave.
#[must_use]
pub fn chave_desc(desc: &str) -> String {
    let base = sem_acento(desc);
    let trocado: String =
        base.chars().map(|c| if c.is_ascii_digit() || "/.,:;()*#_-".contains(c) { ' ' } else { c }).collect();
    let junto = trocado.split_whitespace().collect::<Vec<_>>().join(" ");
    // slice(0, 60) do JS conta unidades UTF-16
    let mut n = 0;
    junto
        .chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= 60
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn chave_igual_ao_original() {
        assert_eq!(chave_desc("PIX ENEL 12/11"), chave_desc("Pix Enel 10/12")); // console.assert da linha 6897
        let g: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../fixtures/golden/funcoes/chaveDesc/soltos.json")).unwrap();
        for (d, v) in g {
            assert_eq!(chave_desc(&d), v.as_str().unwrap(), "{d:?}");
        }
        assert_eq!(sem_acento("  Água São João  "), "agua sao joao");
    }
}
