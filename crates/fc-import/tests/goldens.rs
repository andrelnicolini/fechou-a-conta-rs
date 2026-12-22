//! Cada leitor contra a saída do app original (fixtures/golden/funcoes, gerada pelo oráculo).
//! O original devolve reais; aqui os campos de dinheiro (`valor`, `total`) voltam de centavos antes de comparar.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use fc_import::comum::{acha_chave, chave_valida, parse_data, parse_valor};
use fc_import::documento::{Contexto, ler_documento};
use fc_import::sefaz::ErroSefaz;
use fc_import::{boleto, csv, cupom, itens, nfce, nfe, nfse, ofx, texto};
use serde::Serialize;
use serde_json::Value;

fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn hoje() -> NaiveDate {
    "2026-12-15".parse().expect("data")
}

/// Saída esperada: a corrigida (defeito do original, ver docs/paridade.md) ou a do original.
fn golden(funcao: &str, base: &str) -> Option<String> {
    let arq = |pasta: &str| {
        fs::read_to_string(raiz().join(pasta).join("funcoes").join(funcao).join(format!("{base}.json"))).ok()
    };
    arq("corrigido").or_else(|| arq("golden"))
}

/// Centavos → reais nos campos de dinheiro; números todos como f64.
fn em_reais(v: Value, chave: Option<&str>) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.into_iter()
                .map(|(k, v)| {
                    let v = em_reais(v, Some(&k));
                    (k, v)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.into_iter().map(|v| em_reais(v, None)).collect()),
        Value::Number(n) => {
            let x = n.as_f64().expect("número");
            let x = if matches!(chave, Some("valor" | "total")) { x / 100.0 } else { x };
            serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
        }
        outro => outro,
    }
}

fn iguais(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            (x.as_f64().unwrap_or(f64::NAN) - y.as_f64().unwrap_or(f64::NAN)).abs() < 1e-9
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| iguais(v, w)))
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(v, w)| iguais(v, w)),
        _ => a == b,
    }
}

fn confere<T: Serialize>(funcao: &str, base: &str, saida: &T, falhas: &mut Vec<String>) {
    let Some(esperado) = golden(funcao, base) else { return };
    let esperado: Value = serde_json::from_str(&esperado).unwrap_or(Value::String(esperado));
    let obtido = em_reais(serde_json::to_value(saida).expect("json"), None);
    if !iguais(&obtido, &esperado) {
        falhas.push(format!(
            "{funcao}({base}):\n  esperado {}\n  obtido   {}",
            serde_json::to_string(&esperado).unwrap_or_default(),
            serde_json::to_string(&obtido).unwrap_or_default()
        ));
    }
}

#[test]
fn leitores_iguais_ao_original() {
    let mut falhas = Vec::new();
    let mut entradas: Vec<PathBuf> =
        fs::read_dir(raiz().join("entrada")).expect("entrada").map(|e| e.expect("arquivo").path()).collect();
    entradas.sort();
    for p in entradas {
        let base = p.file_stem().and_then(|s| s.to_str()).expect("nome").to_owned();
        let ext = p.extension().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        let txt = texto::ler_texto(&fs::read(&p).expect("ler"));
        if golden("lerTexto", &base).is_some_and(|g| g != txt) {
            falhas.push(format!("lerTexto({base}): texto diferente"));
        }
        let mime = match ext.as_str() {
            "xml" => "text/xml",
            "pdf" => "application/pdf",
            "html" => "text/html",
            "csv" => "text/csv",
            "ofx" => "application/x-ofx",
            _ => "text/plain",
        };
        let sem_rede = |_: &str| Err(ErroSefaz::NaoEhSefaz);
        let ctx = Contexto { hoje: hoje(), ocr: None, paginas: None, buscar: &sem_rede };
        if matches!(ext.as_str(), "pdf" | "xml" | "txt") {
            let nome = p.file_name().and_then(|s| s.to_str()).unwrap_or_default();
            confere("lerDocumento", &base, &ler_documento(nome, mime, &fs::read(&p).expect("ler"), &ctx), &mut falhas);
        }
        match ext.as_str() {
            "ofx" => confere("parseOFX", &base, &ofx::parse_ofx(&txt), &mut falhas),
            "csv" => confere("parseCSV", &base, &csv::parse_csv(&txt), &mut falhas),
            "xml" => {
                confere("parseNFe", &base, &nfe::parse_nfe(&txt), &mut falhas);
                confere("parseNFSe", &base, &nfse::parse_nfse(&txt), &mut falhas);
                confere("parseCTe", &base, &nfe::parse_cte(&txt), &mut falhas);
            }
            "html" => confere("parseNFCeHtml", &base, &nfce::parse_nfce_html(&txt), &mut falhas),
            "txt" => {
                confere("parseCupomTexto", &base, &cupom::parse_cupom_texto(&txt), &mut falhas);
                confere("parseItens", &base, &itens::parse_itens(&txt), &mut falhas);
                let tipo = texto::tipo_por_texto(&txt, &acha_chave(&txt));
                confere("tipoPorTexto", &base, &tipo, &mut falhas);
                confere("dadosDoTexto", &base, &texto::dados_do_texto(tipo, &txt, hoje()), &mut falhas);
            }
            "json" => {
                let b: serde_json::Map<String, Value> = serde_json::from_str(&txt).expect("boletos");
                let pega = |v: &Value| v.as_str().unwrap_or_default().to_owned();
                let lidos: serde_json::Map<String, Value> = b
                    .iter()
                    .map(|(k, v)| {
                        (k.clone(), serde_json::to_value(boleto::ler_boleto(&pega(v), hoje())).expect("json"))
                    })
                    .collect();
                confere("lerBoleto", &base, &lidos, &mut falhas);
                let linhas: serde_json::Map<String, Value> =
                    b.iter().map(|(k, v)| (k.clone(), Value::String(boleto::linha_digitavel(&pega(v))))).collect();
                confere("linhaDigitavel", &base, &linhas, &mut falhas);
            }
            _ => {}
        }
    }
    assert!(falhas.is_empty(), "{} diferença(s):\n{}", falhas.len(), falhas.join("\n"));
}

#[test]
fn valores_soltos_iguais_ao_original() {
    let ler = |f: &str| -> serde_json::Map<String, Value> {
        serde_json::from_str(&golden(f, "soltos").expect("golden")).expect("json")
    };
    for (entrada, esperado) in ler("parseValor") {
        let v = parse_valor(&entrada);
        assert!(
            esperado.as_f64().map_or(v.is_nan(), |e| (e - v).abs() < 1e-9),
            "parseValor({entrada:?}) = {v}, esperado {esperado}"
        );
    }
    for (entrada, esperado) in ler("parseData") {
        assert_eq!(parse_data(&entrada).map_or(Value::Null, Value::String), esperado, "parseData({entrada:?})");
    }
    for (entrada, esperado) in ler("chaveValida") {
        assert_eq!(Value::Bool(chave_valida(&entrada)), esperado, "chaveValida({entrada:?})");
    }
}
