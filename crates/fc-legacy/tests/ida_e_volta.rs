//! O backup demo de cada data do oráculo vira `Dados` e volta idêntico, sem nenhum campo caindo em `extras`.

use fc_core::entidades::Dados;
use fc_legacy::formato::{dados_de_legado, dados_para_legado};
use serde_json::Value;

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];

fn backup(data: &str) -> Value {
    let p = format!("{}/../../fixtures/golden/demo/{data}/backup.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

/// Campo `null` e campo ausente são a mesma coisa para o app original (o Rust não grava `null`).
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
fn backup_demo_ida_e_volta() {
    for data in DATAS {
        let mut original = backup(data);
        let d = dados_de_legado(original.clone()).unwrap();
        let mut volta = Value::Object(dados_para_legado(&d));
        let o = original.as_object_mut().unwrap();
        o.remove("versao");
        o.remove("perfil");
        sem_nulos(&mut original);
        sem_nulos(&mut volta);
        for (k, v) in original.as_object().unwrap() {
            assert_eq!(Some(v), volta.get(k), "{data}: coleção {k} mudou na ida e volta");
        }
        assert_eq!(original, volta, "{data}");
    }
}

#[test]
fn todo_campo_do_demo_e_tipado() {
    let d: Dados = dados_de_legado(backup("2026-12-15")).unwrap();
    let mut soltos = Vec::new();
    let mut ver = |onde: &str, e: &fc_core::entidades::Extras| soltos.extend(e.keys().map(|k| format!("{onde}.{k}")));
    for c in &d.contas {
        ver("contas", &c.extras);
        if let Some(n) = &c.nota {
            ver("contas.nota", &n.extras);
            n.itens.iter().flatten().for_each(|i| ver("contas.nota.itens", &i.extras));
        }
        c.anexos.iter().flatten().for_each(|a| ver("contas.anexos", &a.extras));
    }
    d.receb.iter().for_each(|x| ver("receb", &x.extras));
    for b in &d.bancos {
        ver("bancos", &b.extras);
        b.saldo_extrato.iter().chain(&b.saldo_real).for_each(|s| ver("bancos.saldo", &s.extras));
    }
    for a in &d.aplic {
        ver("aplic", &a.extras);
        a.movs.iter().for_each(|m| ver("aplic.movs", &m.extras));
    }
    d.pix.iter().for_each(|x| ver("pix", &x.extras));
    for l in &d.extrato {
        ver("extrato", &l.extras);
        if let Some(c) = &l.conc {
            ver("extrato.conc", &c.extras);
            c.antes.iter().for_each(|a| ver("extrato.conc.antes", &a.extras));
        }
    }
    d.cats.iter().for_each(|x| ver("cats", &x.extras));
    d.plats.iter().for_each(|x| ver("plats", &x.extras));
    d.fixas.iter().for_each(|x| ver("fixas", &x.extras));
    d.regras.iter().for_each(|x| ver("regras", &x.extras));
    d.cartoes.iter().for_each(|x| ver("cartoes", &x.extras));
    d.compras.iter().for_each(|x| ver("compras", &x.extras));
    d.lojas.iter().for_each(|x| ver("lojas", &x.extras));
    d.favs.iter().for_each(|x| ver("favs", &x.extras));
    d.saldos.iter().for_each(|x| ver("saldos", &x.extras));
    assert!(soltos.is_empty(), "campos sem tipo: {soltos:?}");
}

#[test]
fn campo_desconhecido_nao_se_perde() {
    let v = serde_json::json!({ "contas": [{ "id": "a", "desc": "Luz", "valor": 10.5, "venc": "2026-12-10", "paga": false, "novo": { "x": 1 } }] });
    let d = dados_de_legado(v).unwrap();
    assert_eq!(d.contas[0].valor.0, 1050);
    let volta = dados_para_legado(&d);
    assert_eq!(volta["contas"][0]["novo"]["x"], 1);
    assert_eq!(volta["contas"][0]["valor"], 10.5);
}

#[test]
fn prazo_da_meta_e_um_mes() {
    let v = serde_json::json!({ "aplic": [{ "id": "a", "nome": "Viagem", "tipo": "Caixinha", "meta": 8000, "prazo": "2027-06", "movs": [] }] });
    let d = dados_de_legado(v).unwrap();
    assert_eq!(d.aplic[0].prazo.map(|m| m.to_string()).as_deref(), Some("2027-06"));
    assert_eq!(dados_para_legado(&d)["aplic"][0]["prazo"], "2027-06");
}
