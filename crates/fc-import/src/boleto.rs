//! Boleto: linha digitável bancária (47 dígitos: valor e vencimento) ou de concessionária/guia (48, começa com 8).
//! Como no original, o dígito verificador **não** é conferido.

use chrono::NaiveDate;
use fc_core::data::{add_dias, dias};
use fc_core::dinheiro::Centavos;
use serde::Serialize;

use crate::comum::{regex, so_digitos};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Boleto {
    pub valor: Option<Centavos>,
    pub venc: Option<String>,
}

/// `lerBoleto`. `hoje` decide entre as duas datas possíveis do fator de vencimento (recomeçou em 22/02/2025).
#[must_use]
pub fn ler_boleto(txt: &str, hoje: NaiveDate) -> Option<Boleto> {
    let d = so_digitos(txt);
    if d.len() == 47 {
        let fator: i64 = d[33..37].parse().unwrap_or(0);
        let valor = Centavos(d[37..].parse().unwrap_or(0));
        let venc = (fator >= 1000).then(|| {
            let base = |s: &str| s.parse::<NaiveDate>().expect("data fixa");
            let a = add_dias(base("1997-10-07"), fator);
            let b = add_dias(base("2025-02-22"), fator - 1000);
            if dias(hoje, a).abs() < dias(hoje, b).abs() { a } else { b }.to_string()
        });
        return Some(Boleto { valor: Some(valor), venc });
    }
    if d.len() == 48 && d.starts_with('8') {
        let cod: String = [0, 12, 24, 36].iter().map(|i| &d[*i..i + 11]).collect();
        let valor = matches!(&cod[2..3], "6" | "7").then(|| Centavos(cod[4..15].parse().unwrap_or(0)));
        return Some(Boleto { valor, venc: None });
    }
    None
}

/// `linhaDigitavel`: a primeira sequência do texto que forma uma linha digitável de boleto ou de guia.
#[must_use]
pub fn linha_digitavel(t: &str) -> String {
    regex!(r"\d[\d .-]{44,70}\d")
        .find_iter(t)
        .filter_map(Result::ok)
        .map(|m| so_digitos(m.as_str()))
        .find(|d| d.len() == 47 || d.len() == 48 && d.starts_with('8'))
        .unwrap_or_default()
}

#[cfg(test)]
mod testes {
    #[test]
    fn assert_do_original() {
        // console.assert da linha 5222
        assert_eq!(super::linha_digitavel("23793.38128 60000.000003 00000.000400 1 84340000010000").len(), 47);
    }
}
