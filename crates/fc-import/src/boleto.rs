//! Boleto: linha digitável bancária (47 dígitos: valor e vencimento) ou de concessionária/guia (48, começa com 8).
//! `confere` testa os dígitos verificadores; sem eles, um número trocado viraria outro valor.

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

/// Dígito do módulo 10: pesos 2 e 1 a partir do fim, somando os algarismos de cada produto.
fn mod10(d: &str) -> u32 {
    let soma: u32 = d
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let p = u32::from(b - b'0') * if i % 2 == 0 { 2 } else { 1 };
            p / 10 + p % 10
        })
        .sum();
    (10 - soma % 10) % 10
}

/// Resto da soma do módulo 11, com pesos de 2 a 9 a partir do fim.
fn resto11(d: &str) -> u32 {
    d.bytes().rev().zip((2..=9).cycle()).map(|(b, peso)| u32::from(b - b'0') * peso).sum::<u32>() % 11
}

/// Todos os dígitos verificadores da linha digitável batem? Um número digitado errado deixa de bater.
#[must_use]
pub fn confere(linha: &str) -> bool {
    let d = so_digitos(linha);
    let dv = |i: usize| u32::from(d.as_bytes()[i] - b'0');
    match d.len() {
        47 => {
            let campos = mod10(&d[..9]) == dv(9) && mod10(&d[10..20]) == dv(20) && mod10(&d[21..31]) == dv(31);
            // o dígito geral cobre também o vencimento e o valor
            let codigo = [&d[..4], &d[33..], &d[4..9], &d[10..20], &d[21..31]].concat();
            let geral = match 11 - resto11(&codigo) {
                0 | 10 | 11 => 1,
                n => n,
            };
            campos && geral == dv(32)
        }
        48 => (0..4).all(|i| {
            let bloco = &d[i * 12..i * 12 + 11];
            let certo = if matches!(&d[2..3], "6" | "7") {
                mod10(bloco)
            } else {
                match resto11(bloco) {
                    0 | 1 => 0,
                    r => 11 - r,
                }
            };
            certo == dv(i * 12 + 11)
        }),
        _ => false,
    }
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
    const BANCO: &str = "99991234596789012345767890123457412000000015990";
    const GUIA_10: &str = "836000000015599012345675890123456786901234567898";
    const GUIA_11: &str = "838000000017599012345670890123456785901234567894";

    #[test]
    fn assert_do_original() {
        // console.assert da linha 5222
        assert_eq!(super::linha_digitavel("23793.38128 60000.000003 00000.000400 1 84340000010000").len(), 47);
    }

    #[test]
    fn um_numero_errado_nao_confere() {
        // exemplos inventados, com os dígitos calculados fora daqui pela regra da FEBRABAN
        for certa in [BANCO, GUIA_10, GUIA_11] {
            assert!(super::confere(certa), "{certa}");
            for i in 0..certa.len() {
                let mut b = certa.as_bytes().to_vec();
                b[i] = b'0' + (b[i] - b'0' + 1) % 10;
                // o "tipo de valor" das guias escolhe a própria conta: trocar ele pode dar outra linha válida
                if !(certa.len() == 48 && i == 2) {
                    assert!(!super::confere(std::str::from_utf8(&b).unwrap()), "posição {i} de {certa}");
                }
            }
        }
        assert!(!super::confere("123"));
    }
}
