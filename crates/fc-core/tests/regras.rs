//! Regras de lançamentos, cartão, categorização e conciliação contra os goldens do oráculo, nas 3 datas.

use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Compra, Dados};
use fc_core::id::Id;
use fc_core::regras::cartao::{parcelas, sincronizar_faturas};
use fc_core::regras::categorizacao::sugerir_cat;
use fc_core::regras::conciliacao::{auto_conciliar, candidatos, conciliar, saldo_real};
use fc_core::regras::lancamentos::{gerar_fixas, status_conta, status_receb};
use proptest::prelude::*;
use serde_json::{Map, Value, json};

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
}

fn ler(rel: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(raiz().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))).expect("json")
}

fn demo(data: &str) -> Dados {
    fc_legacy::formato::dados_de_legado(ler(&format!("demo/{data}/backup.json"))).expect("demo")
}

fn hoje(data: &str) -> NaiveDate {
    data.parse().expect("data")
}

fn ids() -> impl FnMut() -> Id {
    let mut n = 0;
    move || {
        n += 1;
        Id(format!("teste{n}"))
    }
}

fn reais(c: Centavos) -> Value {
    json!(c.reais())
}

/// Números comparados como f64 (o golden grava 1850, o Rust pode gravar 1850.0).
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

fn confere(nome: &str, obtido: &Value, esperado: &Value) {
    assert!(iguais(obtido, esperado), "{nome}\n  esperado {esperado}\n  obtido   {obtido}");
}

fn conciliados(d: &Dados) -> Value {
    Value::Object(
        d.extrato
            .iter()
            .map(|l| (l.id.0.clone(), l.conc.as_ref().map_or(Value::Null, |c| json!({"tipo": c.tipo, "id": c.id.0}))))
            .collect(),
    )
}

#[test]
fn situacao_de_contas_e_entradas() {
    for data in DATAS {
        let d = demo(data);
        let contas: Map<String, Value> =
            d.contas.iter().map(|c| (c.id.0.clone(), json!(status_conta(c, hoje(data), d.cfg.alerta)))).collect();
        confere(
            &format!("statusConta {data}"),
            &Value::Object(contas),
            &ler(&format!("regras/{data}/statusConta.json")),
        );
        let receb: Map<String, Value> =
            d.receb.iter().map(|r| (r.id.0.clone(), json!(status_receb(r, hoje(data))))).collect();
        confere(
            &format!("statusReceb {data}"),
            &Value::Object(receb),
            &ler(&format!("regras/{data}/statusReceb.json")),
        );
    }
}

#[test]
fn parcelas_do_oraculo() {
    let d = demo("2026-12-15");
    let mut cartao = d.cartoes[0].clone();
    cartao.id = Id("oraculo".into());
    let casos = ler("regras/parcelas.json");
    let mut cp: Compra = serde_json::from_value(
        json!({"id": "x", "cartaoId": "oraculo", "desc": "x", "valor": 0, "data": "2026-12-05", "parcelas": 1}),
    )
    .expect("compra");
    for caso in casos.as_array().expect("lista") {
        cp.valor = Centavos::de_reais(caso["valor"].as_f64().expect("valor"));
        cp.parcelas = u32::try_from(caso["n"].as_u64().expect("n")).expect("n");
        let obtido: Vec<Value> = parcelas(&cp, std::slice::from_ref(&cartao))
            .iter()
            .map(|p| json!({"n": p.n, "valor": reais(p.valor), "ym": p.ym.to_string()}))
            .collect();
        confere(&format!("parcelas({caso})"), &Value::Array(obtido), &caso["parcelas"]);
    }
}

#[test]
fn parcelas_e_faturas_do_demo() {
    for data in DATAS {
        let mut d = demo(data);
        let por_compra: Map<String, Value> = d
            .compras
            .iter()
            .map(|cp| {
                let ps: Vec<Value> = parcelas(cp, &d.cartoes)
                    .iter()
                    .map(|p| json!({"n": p.n, "valor": reais(p.valor), "ym": p.ym.to_string()}))
                    .collect();
                (cp.id.0.clone(), Value::Array(ps))
            })
            .collect();
        confere(
            &format!("parcelasDemo {data}"),
            &Value::Object(por_compra),
            &ler(&format!("regras/{data}/parcelasDemo.json")),
        );

        // o demo já passou por sincronizarFaturas: rodar de novo não muda nada
        assert!(!sincronizar_faturas(&mut d, &mut ids()), "faturas mudaram em {data}");
        // e sem as faturas em aberto, elas voltam iguais (com id novo)
        d.contas.retain(|c| c.cartao_id.is_none() || c.paga);
        assert!(sincronizar_faturas(&mut d, &mut ids()));
        let resumo = |v: Value| -> Vec<String> {
            let mut l: Vec<String> = v
                .as_array()
                .expect("lista")
                .iter()
                .map(|f| {
                    format!(
                        "{}|{}|{}|{}|{}",
                        f["desc"],
                        f["valor"].as_f64().unwrap_or(0.0),
                        f["venc"],
                        f["paga"],
                        f["cartaoId"]
                    )
                })
                .collect();
            l.sort();
            l
        };
        let obtido: Vec<Value> = d
            .contas
            .iter()
            .filter(|c| c.cartao_id.is_some() || c.fatura.is_some())
            .map(|c| {
                json!({"desc": c.desc, "valor": reais(c.valor), "venc": c.venc.to_string(), "paga": c.paga,
                       "cartaoId": c.cartao_id.as_ref().map(|x| x.0.clone())})
            })
            .collect();
        assert_eq!(resumo(Value::Array(obtido)), resumo(ler(&format!("regras/{data}/faturas.json"))), "faturas {data}");
    }
}

#[test]
fn categorias_sugeridas() {
    for data in DATAS {
        let d = demo(data);
        let esperado = ler(&format!("regras/{data}/sugerirCat.json"));
        for (desc, cat) in esperado.as_object().expect("mapa") {
            assert_eq!(
                sugerir_cat(&d, desc).map_or(Value::Null, |i| Value::String(i.0)),
                *cat,
                "sugerirCat({desc:?}) {data}"
            );
        }
    }
}

#[test]
fn conciliacao_e_saldos() {
    for data in DATAS {
        let mut d = demo(data);
        let pend: Map<String, Value> = (0..d.extrato.len())
            .filter(|i| d.extrato[*i].conc.is_none())
            .map(|i| (d.extrato[i].id.0.clone(), serde_json::to_value(candidatos(&d, i)).expect("json")))
            .collect();
        confere(&format!("candidatos {data}"), &Value::Object(pend), &ler(&format!("regras/{data}/candidatos.json")));
        let saldos: Map<String, Value> =
            d.bancos.iter().map(|b| (b.id.0.clone(), reais(saldo_real(&d, b, hoje(data), hoje(data))))).collect();
        confere(&format!("saldoBanco {data}"), &Value::Object(saldos), &ler(&format!("regras/{data}/saldoBanco.json")));

        // o demo terminou com autoConciliar: o que está ligado bate, e rodar de novo não liga mais nada
        let esperado = ler(&format!("regras/{data}/extratoConciliado.json"));
        confere(&format!("extratoConciliado {data}"), &conciliados(&d), &esperado);
        assert_eq!(auto_conciliar(&mut d), 0, "autoConciliar {data}");
        // desfeitas as ligações, ele liga de novo as mesmas
        for l in &mut d.extrato {
            l.conc = None;
        }
        conciliar(&mut d, true);
        confere(&format!("autoConciliar refeito {data}"), &conciliados(&d), &esperado);
    }
}

#[test]
fn contas_fixas() {
    for data in DATAS {
        let mut d = demo(data);
        let antes = d.contas.len();
        gerar_fixas(&mut d, hoje(data), &mut ids());
        let novas = Dados { contas: d.contas.split_off(antes), ..d.clone() };
        let mut leg = fc_legacy::formato::dados_para_legado(&novas);
        let mut contas = leg.remove("contas").expect("contas");
        for c in contas.as_array_mut().expect("lista") {
            c.as_object_mut().expect("conta").remove("id");
        }
        confere(&format!("gerarFixas {data}"), &contas, &ler(&format!("regras/{data}/gerarFixas.json")));
    }
}

proptest! {
    /// A fórmula das parcelas: a soma dá o total e todas as parcelas, menos a última, são iguais.
    #[test]
    fn parcelas_somam_o_total(cent in 1i64..5_000_000, n in 1u32..=24) {
        let d = demo("2026-12-15");
        let mut cp = d.compras[0].clone();
        cp.valor = Centavos(cent);
        cp.parcelas = n;
        let ps = parcelas(&cp, &d.cartoes);
        prop_assert_eq!(ps.len(), n as usize);
        prop_assert_eq!(ps.iter().map(|p| p.valor).sum::<Centavos>(), Centavos(cent));
        prop_assert!(ps.windows(2).take(ps.len().saturating_sub(2)).all(|w| w[0].valor == w[1].valor));
    }
}

#[test]
fn regras_sem_golden() {
    use fc_core::regras::categorizacao::aprender;
    use fc_core::regras::conciliacao::{Lado, ligar};
    use fc_core::regras::lancamentos::banco_padrao;

    let mut d = demo("2026-12-15");
    let cat = d.cats[0].id.clone();
    assert!(aprender(&mut d, "Padaria Pão Quente 12/12", &cat));
    assert!(!aprender(&mut d, "PADARIA PAO QUENTE 03/01", &cat), "mesma chave e categoria: nada muda");
    assert!(!aprender(&mut d, "ab 123", &cat), "chave curta demais");
    assert_eq!(sugerir_cat(&d, "padaria pao quente centro"), Some(cat.clone()));

    let (b0, b1) = (d.bancos[0].id.clone(), d.bancos[1].id.clone());
    d.cfg.extras.insert("bancoPadrao".into(), json!(b0.0));
    d.cfg.extras.insert("bancoCat".into(), json!({ cat.0.clone(): b1.0 }));
    assert_eq!(banco_padrao(&d.cfg, &d.bancos, Some(&cat)), Some(b1.clone()));
    assert_eq!(banco_padrao(&d.cfg, &d.bancos, None), Some(b0.clone()));
    d.bancos[1].encerrado = Some(true);
    assert_eq!(banco_padrao(&d.cfg, &d.bancos, Some(&cat)), Some(b0), "banco encerrado não vale");

    // pagarAoConciliar desligado: só liga, a conta continua em aberto
    d.cfg.pagar_ao_conciliar = false;
    let i = d.contas.iter().position(|c| !c.paga).expect("conta em aberto");
    let id = d.contas[i].id.clone();
    ligar(&mut d, 0, Lado::Conta, &id);
    assert!(!d.contas[i].paga);
    assert_eq!(d.extrato[0].conc.as_ref().map(|c| c.id.clone()), Some(id));
    assert_eq!(d.contas[i].banco_id, d.extrato[0].banco_id);
}
