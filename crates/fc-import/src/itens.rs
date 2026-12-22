//! Itens digitados à mão ("Arroz; 25,90" por linha), igual a `parseItens`.

use crate::comum::{Item, centavos, parse_valor, regex};

#[must_use]
pub fn parse_itens(txt: &str) -> Vec<Item> {
    regex!(r"\r?\n")
        .split(txt)
        .filter_map(Result::ok)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (desc, valor) = match l.rfind(';') {
                Some(i) => (&l[..i], parse_valor(&l[i + 1..])),
                None => (l, f64::NAN),
            };
            Item {
                desc: desc.trim().to_owned(),
                qtd: 1.0,
                un: None,
                valor: centavos(if valor.is_nan() { 0.0 } else { valor }),
            }
        })
        .collect()
}
