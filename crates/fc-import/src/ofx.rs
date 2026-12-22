//! Extrato OFX (SGML, tags sem fechamento), igual a `parseOFX`. O fuso de `DTPOSTED` é ignorado, como no original.

use fc_core::regras::conciliacao::eh_saldo;
use serde::Serialize;

use crate::comum::{acha, captura, centavos, fatia, parse_float, re, regex, round2};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinhaLida {
    pub data: String,
    pub desc: String,
    pub valor: fc_core::dinheiro::Centavos,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fitid: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Saldo {
    pub valor: fc_core::dinheiro::Centavos,
    pub data: String,
}

/// Lançamentos (sem linhas de saldo nem valores zerados) e o saldo final informado pelo banco.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Extrato {
    pub linhas: Vec<LinhaLida>,
    pub saldo: Option<Saldo>,
}

fn data8(d: &str) -> String {
    format!("{}-{}-{}", fatia(d, 0, 4), fatia(d, 4, 6), fatia(d, 6, 8))
}

#[must_use]
pub fn parse_ofx(txt: &str) -> Extrato {
    let mut linhas = Vec::new();
    for bloco in regex!(r"(?i)<STMTTRN>([\s\S]*?)</STMTTRN>").captures_iter(txt).filter_map(Result::ok) {
        let b = bloco.get(1).map_or("", |m| m.as_str());
        let tag = |t: &str| {
            captura(&re(&format!(r"(?i)<{t}>([^<\r\n]*)")), b, 1).map_or(String::new(), |s| s.trim().to_owned())
        };
        let data = data8(&tag("DTPOSTED"));
        let desc = Some(tag("MEMO")).filter(|m| !m.is_empty()).unwrap_or_else(|| tag("NAME"));
        let valor = round2(parse_float(&tag("TRNAMT").replacen(',', ".", 1)));
        if acha(regex!(r"^\d{4}-\d{2}-\d{2}$"), &data) && !valor.is_nan() && valor != 0.0 && !eh_saldo(&desc) {
            linhas.push(LinhaLida { data, desc, valor: centavos(valor), fitid: Some(tag("FITID")) });
        }
    }
    let saldo = regex!(r"(?i)<LEDGERBAL>[\s\S]*?<BALAMT>([^<\r\n]+)[\s\S]*?<DTASOF>(\d{8})")
        .captures(txt)
        .ok()
        .flatten()
        .and_then(|c| {
            let v = round2(parse_float(&c[1].trim().replacen(',', ".", 1)));
            (!v.is_nan()).then(|| Saldo { valor: centavos(v), data: data8(&c[2]) })
        });
    Extrato { linhas, saldo }
}

#[cfg(test)]
mod testes {
    #[test]
    fn assert_do_original() {
        // console.assert da linha 6895
        let e = super::parse_ofx(
            "<OFX><STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261210120000[-3:BRT]<TRNAMT>-99.90<FITID>A1<MEMO>Internet</STMTTRN>",
        );
        assert_eq!(e.linhas[0].valor.0, -9990);
        assert_eq!(e.linhas[0].data, "2026-12-10");
    }
}
