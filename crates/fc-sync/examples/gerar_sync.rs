//! Grava um arquivo de sincronização feito pelo Rust (com os dados demo do golden) para o oráculo conferir se o
//! `aplicarSync` do app original aceita: `cargo run -p fc-sync --example gerar_sync -- <pasta>`.

use std::path::PathBuf;

fn main() {
    let pasta = PathBuf::from(std::env::args().nth(1).expect("uso: gerar_sync <pasta>"));
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden/demo/2026-12-15/backup.json");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(raiz).expect("golden")).expect("json");
    let mut d = fc_legacy::formato::dados_de_legado(v).expect("demo");
    d.cfg.dispositivo = Some("rust-oraculo".into());
    std::fs::create_dir_all(&pasta).expect("pasta");
    let salvo = fc_sync::pasta::escrever(&pasta, &d, chrono::Utc::now(), None).expect("escrever");
    println!("{}", pasta.join(fc_sync::pasta::ARQUIVO).display());
    eprintln!("salvoEm {salvo}");
}
