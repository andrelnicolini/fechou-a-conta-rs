//! Modo demonstração contra o backup que o original gerou nas 3 datas, ignorando os ids sorteados.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;
use fc_core::demo::semear_demo;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use serde_json::Value;

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];

fn golden(data: &str) -> Dados {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/golden/demo/{data}/backup.json"));
    let v: Value = serde_json::from_str(&fs::read_to_string(p).expect("golden")).expect("json");
    fc_legacy::formato::dados_de_legado(v).expect("demo")
}

/// Troca cada id pelo número da ordem em que aparece (campo "id"), em todo o documento.
fn sem_ids(d: &Dados) -> Value {
    fn coletar(v: &Value, ids: &mut HashMap<String, usize>) {
        match v {
            Value::Object(o) => {
                if let Some(Value::String(s)) = o.get("id") {
                    let n = ids.len();
                    ids.entry(s.clone()).or_insert(n);
                }
                o.values().for_each(|x| coletar(x, ids));
            }
            Value::Array(a) => a.iter().for_each(|x| coletar(x, ids)),
            _ => {}
        }
    }
    fn trocar(v: &mut Value, ids: &HashMap<String, usize>) {
        match v {
            Value::String(s) => {
                if let Some(n) = ids.get(s.as_str()) {
                    *s = format!("#{n}");
                }
            }
            Value::Object(o) => o.values_mut().for_each(|x| trocar(x, ids)),
            Value::Array(a) => a.iter_mut().for_each(|x| trocar(x, ids)),
            _ => {}
        }
    }
    let mut v = serde_json::to_value(d).expect("serializa");
    let mut ids = HashMap::new();
    coletar(&v, &mut ids);
    trocar(&mut v, &ids);
    v
}

#[test]
fn demo_igual_ao_original() {
    for data in DATAS {
        let esperado = golden(data);
        // base: o que existia antes de semearDemo (categorias, fontes, perfil, lojas da migração), sem o que ele cria
        let mut d = esperado.clone();
        for k in &mut d.cats {
            k.limite = None;
        }
        for p in &mut d.plats {
            p.lembrete = None;
        }
        d.regras.clear();
        d.cfg.demo_pronto = None;
        let hoje: NaiveDate = data.parse().expect("data");
        let mut n = 0;
        semear_demo(&mut d, hoje, &mut || {
            n += 1;
            Id(format!("teste{n}"))
        });
        // diferença de propósito: conciliar guarda o dia do extrato como dia do pagamento (o original só em nota)
        for c in d.contas.iter_mut().filter(|c| c.nota.is_none()) {
            c.paga_em = None;
        }
        // e o dia em que a entrada caiu
        for r in &mut d.receb {
            r.extras.remove("recebidoEm");
        }
        // o apelido, o final e a bandeira do cartão são da 0.9.2
        for c in &mut d.cartoes {
            c.extras.clear();
        }
        let (a, b) = (sem_ids(&d), sem_ids(&esperado));
        for k in a.as_object().expect("objeto").keys() {
            assert_eq!(a[k], b[k], "{data}: coleção {k}");
        }
    }
}
