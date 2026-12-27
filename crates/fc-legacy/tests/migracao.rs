//! Passo 8: importar e exportar no formato do app antigo.

use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_legacy::descobrir::{Tipo, backups_por_perfil};
use fc_legacy::exportar::pacote_sync;
use fc_legacy::importar::{Origem, importar};
use serde_json::{Value, json};

fn golden(rel: &str) -> Value {
    let p = format!("{}/../../fixtures/golden/{rel}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn ids() -> impl FnMut() -> Id {
    let mut n = 0;
    move || {
        n += 1;
        Id(format!("novo{n}"))
    }
}

fn sem_nulos(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.retain(|_, x| !x.is_null());
            o.values_mut().for_each(sem_nulos);
        }
        Value::Array(a) => a.iter_mut().for_each(sem_nulos),
        _ => {}
    }
}

#[test]
fn sync_v5_importar_e_exportar_da_o_mesmo() {
    for data in ["2026-12-15", "2026-12-31", "2027-01-01"] {
        let mut original = golden(&format!("demo/{data}/sync.json"));
        let (d, rel, origem) = importar(original.clone(), &mut ids()).unwrap();
        assert_eq!(origem, Origem::SyncV5);
        assert!(rel.correcoes.is_empty(), "{:?}", rel.correcoes);
        assert!(rel.referencias_quebradas.is_empty(), "{:?}", rel.referencias_quebradas);
        assert_eq!(d.cfg.dispositivo.as_deref(), Some("novo1"));
        let mut volta = Value::Object(pacote_sync(&d, chrono::Utc::now()));
        for v in [&mut original, &mut volta] {
            let o = v.as_object_mut().unwrap();
            o.remove("salvoEm");
            o.remove("dispositivo");
            sem_nulos(v);
        }
        assert_eq!(original, volta, "{data}");
    }
}

#[test]
fn backup_demo_passa_pelo_banco_sem_perda() {
    let (d, rel, origem) = importar(golden("demo/2026-12-15/backup.json"), &mut ids()).unwrap();
    assert_eq!(origem, Origem::BackupV4);
    assert_eq!(rel.perfil.as_deref(), Some("Principal"));
    assert_eq!(rel.por_colecao[0], ("contas".to_owned(), d.contas.len()));
    assert!(d.cfg.extras["pin"].is_null());
    let dir = tempfile::tempdir().unwrap();
    let chave = secrecy::SecretBox::new(Box::new([2u8; 32]));
    let mut b = fc_store::Base::abrir(&dir.path().join("dados.db"), &chave).unwrap();
    b.gravar_dados(&d).unwrap();
    assert_eq!(b.carregar_dados().unwrap(), d);
}

#[test]
fn local_storage_do_oraculo_e_igual_ao_backup() {
    let (ls, _, origem) = importar(golden("demo/2026-12-15/localStorage.json"), &mut ids()).unwrap();
    assert_eq!(origem, Origem::LocalStorage);
    let (mut bk, _, _) = importar(golden("demo/2026-12-15/backup.json"), &mut ids()).unwrap();
    // euDados() cria o "Meu perfil" vazio só na memória: o backup tem [{}] e o localStorage, []
    bk.eu.retain(|e| *e != fc_core::entidades::Eu::default());
    assert_eq!(ls, bk);
}

#[test]
fn correcoes_do_carregar() {
    let antigo = json!({
        "versao": 4,
        "contas": [{ "id": "a", "desc": "Luz", "valor": 10.005, "venc": "2026-12-10", "paga": false, "catId": "sumiu" }],
        "receb": [{ "id": "r", "valor": 100, "data": "2026-12-05", "recebido": true, "origem": "Feira" }],
        "plats": [{ "id": "p", "nome": "Outra", "cor": "#64748b", "icone": "📥" }],
        "extrato": [
            { "id": "e1", "data": "2026-12-01", "desc": "SALDO DO DIA", "valor": 0, "conc": null },
            { "id": "e2", "data": "2026-12-01", "desc": "PADARIA", "valor": -5 }
        ],
        "cfg": { "pin": "abc", "pastaSync": "C:/x", "painelOrdem": ["cards", "alertas"] }
    });
    let (d, rel, _) = importar(antigo, &mut ids()).unwrap();
    assert_eq!(d.cats.len(), 12, "categorias padrão");
    assert!(d.cats.iter().all(|c| c.cor.is_some() && c.icone.is_some()));
    let fontes: Vec<&str> = d.plats.iter().map(|p| p.nome.as_str()).collect();
    assert_eq!(fontes, ["Salário", "Férias", "13º salário", "Outra", "Feira"]);
    assert_eq!(d.extrato.len(), 1);
    assert_eq!(d.contas[0].valor.0, 1001);
    assert_eq!(rel.arredondados, 1);
    assert_eq!(rel.referencias_quebradas, ["contas.catId → cats: 1 sem destino"]);
    assert!(d.cfg.extras["pin"].is_null() && d.cfg.extras["pastaSync"].is_null());
    let painel = d.cfg.extras["painelOrdem"].as_array().unwrap();
    assert_eq!(&painel[..4], &[json!("cards"), json!("alertas"), json!("bi"), json!("medidor")]);
    assert!(rel.to_string().contains("contas: 1"));
}

#[test]
fn uma_linha_ruim_nao_impede_as_outras() {
    let conta = |id: &str, valor: Value| json!({ "id": id, "desc": id, "valor": valor, "venc": "2026-12-10" });
    let v = json!({ "versao": 4, "contas": [conta("Luz", 100.into()), conta("Torta", json!({})), conta("Gás", 50.into())] });
    let (d, rel, _) = importar(v.clone(), &mut ids()).unwrap();
    assert_eq!(d.contas.iter().map(|c| c.desc.as_str()).collect::<Vec<_>>(), ["Luz", "Gás"]);
    assert!(rel.correcoes[0].contains("Torta"), "{:?}", rel.correcoes);
    // na troca com o tablet, perder um registro calado seria pior: ali continua sendo erro
    assert!(fc_legacy::formato::dados_de_legado(v).is_err());
}

#[test]
fn backups_agrupados_por_perfil() {
    let dir = tempfile::tempdir().unwrap();
    let grava = |nome: &str, v: Value| std::fs::write(dir.path().join(nome), v.to_string()).unwrap();
    grava("minhas-contas-2026-12-14_080000.json", json!({ "versao": 4, "perfil": "Principal", "contas": [] }));
    grava("minhas-contas-2026-12-15_090000.json", json!({ "versao": 4, "perfil": "Principal", "contas": [] }));
    grava("minhas-contas-2026-12-15_100000.json", json!({ "versao": 4, "perfil": "Empresa", "contas": [] }));
    grava("minhas-contas-backup-2026-12-01.json", json!({ "versao": 4, "contas": [] }));
    std::fs::write(dir.path().join("minhas-contas-2026-12-16_000000.json"), "{\"versao\":4,").unwrap(); // pela metade
    std::fs::write(dir.path().join("outro.json"), "{}").unwrap();
    let g = backups_por_perfil(dir.path());
    assert_eq!(g.len(), 3);
    let p = &g[&Some("Principal".to_owned())];
    assert_eq!(p.len(), 2);
    assert!(p[0].caminho.ends_with("minhas-contas-2026-12-15_090000.json"), "mais novo primeiro");
    assert_eq!(g[&Some("Empresa".to_owned())].len(), 1);
    assert_eq!(g[&None][0].tipo, Tipo::Manual);
    let _ = Dados::default();
}
