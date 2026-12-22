//! Extrato em CSV, igual a `parseCSV`: separador detectado, cabeçalho procurado nas 20 primeiras linhas,
//! colunas Crédito/Débito, saldo pela coluna ou pelas linhas "SALDO DO DIA".

use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::conciliacao::eh_saldo;

use crate::comum::{acha, centavos, ou, parse_data, parse_valor, regex, round2};
use crate::ofx::{Extrato, LinhaLida, Saldo};

/// `dividirCSV`: separa respeitando aspas.
fn dividir(linha: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut aspas = false;
    for ch in linha.chars() {
        if ch == '"' {
            aspas = !aspas;
        } else if ch == sep && !aspas {
            out.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    out.push(cur.trim().to_owned());
    out
}

/// Índices das colunas achadas no cabeçalho (ou supostas, sem cabeçalho).
struct Colunas {
    data: Option<usize>,
    valor: Option<usize>,
    saldo: Option<usize>,
    cred: Option<usize>,
    deb: Option<usize>,
    desc: Vec<usize>,
}

struct Lida {
    data: Option<String>,
    desc: String,
    valor: f64,
    saldo: f64,
}

/// `saldoFinal`: o saldo do lançamento mais recente (o arquivo pode vir em ordem crescente ou decrescente).
fn saldo_final(lista: &[(&str, f64)]) -> Option<Saldo> {
    let ok: Vec<&(&str, f64)> = lista.iter().filter(|(d, s)| !d.is_empty() && !s.is_nan()).collect();
    let (primeiro, ultimo) = (ok.first()?, ok.last()?);
    let x = if primeiro.0 <= ultimo.0 { ultimo } else { primeiro };
    Some(Saldo { valor: centavos(x.1), data: x.0.to_owned() })
}

#[must_use]
pub fn parse_csv(txt: &str) -> Extrato {
    let brutas: Vec<&str> =
        regex!(r"\r?\n").split(txt).filter_map(Result::ok).filter(|l| !l.trim().is_empty()).collect();
    #[allow(clippy::cast_precision_loss, reason = "contagem de linhas")]
    let metade = brutas.len() as f64 / 2.0;
    let sep = [';', '\t', ',']
        .into_iter()
        .find(|s| {
            #[allow(clippy::cast_precision_loss, reason = "contagem de linhas")]
            let n = brutas.iter().filter(|l| dividir(l, *s).len() >= 3).count() as f64;
            n >= metade
        })
        .unwrap_or(';');
    let rows: Vec<Vec<String>> = brutas.iter().map(|l| dividir(l, sep)).collect();
    let i_cab = rows.iter().take(20).position(|r| {
        r.iter().any(|c| acha(regex!(r"^(data|dt)"), &sem_acento(c)))
            && r.iter().any(|c| acha(regex!(r"valor|quantia|credito|debito"), &sem_acento(c)))
    });
    let Colunas { data, valor, saldo, cred, deb, desc } = if let Some(i) = i_cab {
        let cab: Vec<String> = rows[i].iter().map(|c| sem_acento(c)).collect();
        let col = |p: &str| cab.iter().position(|c| acha(&crate::comum::re(p), c));
        let i_data = col(r"^(data|dt)");
        let valor = cab.iter().position(|c| acha(regex!(r"valor|quantia"), c) && !c.contains("saldo"));
        let desc = (0..cab.len())
            .filter(|j| {
                Some(*j) != i_data
                    && acha(regex!(r"descri|histor|lancamento|detalhe|memo|estabelecimento|titulo"), &cab[*j])
            })
            .collect();
        Colunas { data: i_data, valor, saldo: col(r"^saldo"), cred: col(r"^credito"), deb: col(r"^debito"), desc }
    } else {
        let n = rows.iter().map(Vec::len).max().unwrap_or(0);
        Colunas {
            data: Some(0),
            valor: n.checked_sub(1),
            saldo: None,
            cred: None,
            deb: None,
            desc: (1..n.saturating_sub(1)).collect(),
        }
    };
    let pega = |r: &[String], i: Option<usize>| i.and_then(|i| r.get(i)).map_or("", String::as_str).to_owned();
    let todas: Vec<Lida> = rows
        .iter()
        .skip(i_cab.map_or(0, |i| i + 1))
        .map(|r| {
            let v = if valor.is_some() {
                parse_valor(&pega(r, valor))
            } else {
                round2(ou(parse_valor(&pega(r, cred)), 0.0) - ou(parse_valor(&pega(r, deb)), 0.0).abs())
            };
            Lida {
                data: parse_data(&pega(r, data)),
                desc: desc
                    .iter()
                    .filter_map(|i| r.get(*i))
                    .filter(|s| !s.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" · "),
                valor: v,
                saldo: if saldo.is_some() { parse_valor(&pega(r, saldo)) } else { f64::NAN },
            }
        })
        .filter(|l| l.data.is_some())
        .collect();
    let base: Vec<(&str, f64)> = if saldo.is_some() {
        todas.iter().map(|l| (l.data.as_deref().unwrap_or(""), l.saldo)).collect()
    } else {
        todas
            .iter()
            .filter(|l| eh_saldo(&l.desc) && !l.desc.to_lowercase().contains("anterior"))
            .map(|l| (l.data.as_deref().unwrap_or(""), l.valor))
            .collect()
    };
    let saldo = saldo_final(&base);
    let linhas = todas
        .iter()
        .filter(|l| !eh_saldo(&l.desc) && !l.valor.is_nan() && l.valor != 0.0)
        .map(|l| LinhaLida {
            data: l.data.clone().unwrap_or_default(),
            desc: l.desc.clone(),
            valor: centavos(l.valor),
            fitid: None,
        })
        .collect();
    Extrato { linhas, saldo }
}

#[cfg(test)]
mod testes {
    #[test]
    fn assert_do_original() {
        // console.assert da linha 6894
        assert_eq!(super::parse_csv("Data;Descrição;Valor\n10/12/2026;Aluguel;-1.500,00").linhas.len(), 1);
    }
}
