//! Orçamentos, previsão de saldo negativo, lembretes e texto do aviso diário contra os goldens das 3 datas.

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, NaiveDate, Utc};
use fc_core::data::AnoMes;
use fc_core::entidades::Dados;
use fc_core::regras::analises::{orcamentos, previsao_negativa};
use fc_core::regras::avisos::{em_silencio, lembrete_saldos, lembretes_fontes, texto_aviso};
use serde_json::{Value, json};

const DATAS: [(&str, &str); 3] = [
    ("2026-12-15", "2026-12-15T10:00:00-03:00"),
    ("2026-12-31", "2026-12-31T23:30:00-03:00"),
    ("2027-01-01", "2027-01-01T08:00:00-03:00"),
];

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
}

fn ler_txt(rel: &str) -> String {
    fs::read_to_string(raiz().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn ler(rel: &str) -> Value {
    serde_json::from_str(&ler_txt(rel)).expect("json")
}

fn demo(data: &str) -> Dados {
    fc_legacy::formato::dados_de_legado(ler(&format!("demo/{data}/backup.json"))).expect("demo")
}

fn perto(a: &Value, b: &Value) -> bool {
    (a.as_f64().unwrap_or(f64::NAN) - b.as_f64().unwrap_or(f64::NAN)).abs() < 1e-9
}

#[test]
fn avisos_iguais_ao_original() {
    for (data, iso) in DATAS {
        let d = demo(data);
        let hoje: NaiveDate = data.parse().expect("data");
        let agora: DateTime<Utc> = DateTime::parse_from_rfc3339(iso).expect("iso").with_timezone(&Utc);

        let orc = orcamentos(&d, AnoMes::de(hoje));
        let esperado = ler(&format!("regras/{data}/orcamentos.json"));
        let esperado = esperado.as_array().expect("lista");
        assert_eq!(orc.len(), esperado.len(), "orçamentos {data}");
        for (o, e) in orc.iter().zip(esperado) {
            assert_eq!(json!(o.cat.id.0), e["cat"], "{data}");
            assert!(
                perto(&json!(o.gasto.reais()), &e["gasto"]) && perto(&json!(o.pct), &e["pct"]),
                "orçamento {data}: {o:?} × {e}"
            );
        }

        let prev: Vec<Value> = previsao_negativa(&d, hoje)
            .iter()
            .map(|x| json!({"id": x.banco.id.0, "d": x.data.to_string(), "saldo": x.saldo.reais()}))
            .collect();
        let esperado: Vec<Value> = ler(&format!("regras/{data}/previsaoNegativa.json"))
            .as_array()
            .expect("lista")
            .iter()
            .map(|x| json!({"id": x["b"]["id"], "d": x["d"], "saldo": x["saldo"].as_f64()}))
            .collect();
        assert_eq!(prev, esperado, "previsaoNegativa {data}");

        let fontes: Vec<Value> = lembretes_fontes(&d, hoje).iter().map(|f| json!(f.id.0)).collect();
        let esperado: Vec<Value> = ler(&format!("regras/{data}/lembretesFontes.json"))
            .as_array()
            .expect("lista")
            .iter()
            .map(|f| f["id"].clone())
            .collect();
        assert_eq!(fontes, esperado, "lembretesFontes {data}");

        let ls = lembrete_saldos(&d, hoje).map_or(Value::Null, |l| json!({"m": l.mes.to_string(), "faltam": l.faltam}));
        assert_eq!(ls, ler(&format!("regras/{data}/lembreteSaldos.json")), "lembreteSaldos {data}");

        assert_eq!(
            texto_aviso(&d, hoje, agora, true),
            ler_txt(&format!("regras/{data}/textoAviso.json")),
            "textoAviso {data}"
        );
    }
}

#[test]
fn horario_silencioso() {
    let mut d = demo("2026-12-15");
    assert!(!em_silencio(&d, "23:00"), "sem horário definido");
    d.cfg.silencio_de = "22:00".into();
    d.cfg.silencio_ate = "08:00".into();
    assert!(
        em_silencio(&d, "23:10") && em_silencio(&d, "07:59") && !em_silencio(&d, "08:00") && !em_silencio(&d, "12:00")
    );
    d.cfg.silencio_de = "12:00".into();
    d.cfg.silencio_ate = "14:00".into();
    assert!(em_silencio(&d, "13:00") && !em_silencio(&d, "14:00"));
}
