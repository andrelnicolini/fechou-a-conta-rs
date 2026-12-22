//! CSVs idênticos byte a byte aos que o original exporta nas 3 datas (dados demo).

use std::fs;
use std::path::PathBuf;

use chrono::{Datelike, NaiveDate};
use fc_core::regras::analises::mes_de;
use fc_report::csv;

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];

fn golden(rel: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden").join(rel);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn igual(nome: &str, feito: &str, esperado: &str) {
    if feito != esperado {
        let i =
            feito.bytes().zip(esperado.bytes()).position(|(a, b)| a != b).unwrap_or(feito.len().min(esperado.len()));
        let ini = i.saturating_sub(80);
        panic!(
            "{nome}: difere no byte {i}\nfeito:    {:?}\nesperado: {:?}",
            feito.get(ini..i + 80),
            esperado.get(ini..i + 80)
        );
    }
}

#[test]
fn csvs_iguais_ao_original() {
    for data in DATAS {
        let v: serde_json::Value = serde_json::from_str(&golden(&format!("demo/{data}/backup.json"))).expect("json");
        let d = fc_legacy::formato::dados_de_legado(v).expect("demo");
        let hoje: NaiveDate = data.parse().expect("data");
        // o oráculo exporta de 1º/jan do ano anterior a 31/dez do ano de hoje
        let de = NaiveDate::from_ymd_opt(hoje.year() - 1, 1, 1).expect("de");
        let ate = NaiveDate::from_ymd_opt(hoje.year(), 12, 31).expect("ate");
        igual(
            "lancamentos",
            &csv::lancamentos(&d, de, ate, hoje).expect("tem"),
            &golden(&format!("csv/{data}/minhas-contas_DATA_a_DATA.csv")),
        );
        igual(
            "notas",
            &csv::notas_e_itens(&d, de, ate).expect("tem"),
            &golden(&format!("csv/{data}/notas-e-itens_DATA_a_DATA.csv")),
        );
        igual(
            "relatorio",
            &csv::relatorio_mes(&d, mes_de(&d.cfg, hoje), hoje),
            &golden(&format!("csv/{data}/relatorio-MES.csv")),
        );
    }
}
