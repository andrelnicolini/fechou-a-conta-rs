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

/// PDFs montam nas 3 datas (o conteúdo é conferido visualmente; ver docs/paridade.md). Com `FC_PDF_SAIDA=<pasta>`
/// grava os arquivos para olhar.
#[test]
fn pdfs_montam() {
    use fc_report::pdf;
    let selo = |b: &fc_core::entidades::Banco| pdf::Selo {
        cor: "#820ad1".into(),
        tinta: "#ffffff".into(),
        letra: b.nome.chars().take(1).collect(),
        svg: String::new(),
    };
    let saida = std::env::var_os("FC_PDF_SAIDA").map(PathBuf::from);
    for data in DATAS {
        let v: serde_json::Value = serde_json::from_str(&golden(&format!("demo/{data}/backup.json"))).expect("json");
        let d = fc_legacy::formato::dados_de_legado(v).expect("demo");
        let hoje: NaiveDate = data.parse().expect("data");
        let m = mes_de(&d.cfg, hoje);
        let feitos = [
            ("mes", pdf::relatorio_mes(&d, m, hoje, hoje, &selo).expect("mes")),
            ("anual", pdf::anual(&d, hoje.year(), hoje).expect("anual")),
            ("fechamento", pdf::fechamento(&d, m, hoje).expect("fechamento")),
        ];
        for (nome, b) in feitos {
            assert!(b.starts_with(b"%PDF-") && b.len() > 5_000, "{nome} {data}");
            if let Some(p) = &saida {
                fs::create_dir_all(p).expect("pasta");
                fs::write(p.join(format!("{nome}-{data}.pdf")), b).expect("grava");
            }
        }
    }
}

#[test]
fn relatorio_automatico() {
    use fc_report::pdf::{mes_do_automatico, salvar_automatico};
    let v: serde_json::Value = serde_json::from_str(&golden("demo/2027-01-01/backup.json")).expect("json");
    let mut d = fc_legacy::formato::dados_de_legado(v).expect("demo");
    let hoje = NaiveDate::from_ymd_opt(2027, 1, 1).expect("data");
    assert_eq!(mes_do_automatico(&d, hoje, false), None, "desligado");
    d.cfg.extras.insert("relAuto".into(), true.into());
    assert_eq!(mes_do_automatico(&d, hoje, true), None, "modo demo não salva");
    let pasta = std::env::temp_dir().join(format!("fc-relauto-{}", std::process::id()));
    let arq = salvar_automatico(&mut d, hoje, false, &pasta).expect("salva").expect("tem mês");
    assert!(arq.ends_with("relatorio-2026-12.pdf") && arq.exists());
    assert_eq!(d.cfg.extras["relAutoFeito"], "2026-12");
    assert_eq!(salvar_automatico(&mut d, hoje, false, &pasta).expect("ok"), None, "uma vez por mês");
    fs::remove_dir_all(pasta).ok();
}
