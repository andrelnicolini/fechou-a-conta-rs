//! Configurações (`cfg`). Os campos que as regras usam são tipados; o resto (~80 chaves de aparência, menu,
//! avisos…) fica em `extras` até a tela que o usa ser portada. Os padrões são os de `CFG_PADRAO` do original.

use std::sync::LazyLock;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use serde_with::skip_serializing_none;

use crate::dinheiro::Centavos;
use crate::entidades::Extras;

/// Constantes do app original gravadas pelo oráculo (`tools/oraculo`).
pub static CONSTANTES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../fixtures/golden/constantes.json")).expect("constantes.json válido")
});

/// `CFG_PADRAO` do original, em reais (formato legado).
#[must_use]
pub fn padrao_legado() -> &'static Map<String, Value> {
    CONSTANTES["CFG_PADRAO"].as_object().expect("CFG_PADRAO é objeto")
}

/// Configurações deste aparelho que não vão para o outro na sincronização (`CFG_LOCAL`).
pub const CFG_LOCAL: [&str; 15] = [
    "pin",
    "pastaSync",
    "ultimaSync",
    "dispositivo",
    "pastaBackup",
    "ultimoBackup",
    "ultimoAviso",
    "syncHist",
    "mudouDesdeSync",
    "pastaRel",
    "relAutoFeito",
    "ultimoExport",
    "versaoVista",
    "atualizacaoVista",
    "vistaContas",
];

/// Chaves de `cfg` que guardam dinheiro (em reais no legado). `metaMes` não entra: é valor **ou** porcentagem.
pub const CAMPOS_DINHEIRO: [&str; 2] = ["limiteNeg", "orcTotal"];

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// "Vence logo" com quantos dias.
    pub alerta: u32,
    /// Conciliação: dias de diferença aceitos.
    pub janela: u32,
    /// Dia em que o mês financeiro começa (1 a 28).
    pub dia_inicio: u32,
    /// Avisar quando o saldo ficar abaixo de (0 = só negativo).
    pub limite_neg: Centavos,
    /// Teto de gastos do mês (0 = sem teto).
    pub orc_total: Centavos,
    /// Avisar quando o cartão usar este % do limite.
    pub cartao_pct: u32,
    /// "fatura" ou "compra": em que mês as compras no cartão contam nos orçamentos.
    pub cartao_mes: String,
    pub pagar_ao_conciliar: bool,
    pub saldo_com_aplic: bool,
    pub agrupar_sub: bool,
    /// Renda comprometida saudável até (%).
    pub renda_limite: u32,
    /// "dia", "vespera" ou "alerta".
    pub aviso_quando: String,
    /// "HH:MM".
    pub hora_aviso: String,
    pub silencio_de: String,
    pub silencio_ate: String,
    /// Separador do CSV do relatório.
    pub csv_sep: String,
    pub conciliar_dias: u32,
    pub backup_dias: u32,
    /// Id deste aparelho na sincronização.
    pub dispositivo: Option<String>,
    pub mudou_desde_sync: Option<bool>,
    pub demo_pronto: Option<bool>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Como `carregar()`: o que foi salvo por cima de `CFG_PADRAO`. Recebe o formato nativo (dinheiro em centavos).
///
/// # Errors
/// Se um campo tipado vier com tipo errado.
pub fn com_padrao<'de, D: Deserializer<'de>>(d: D) -> Result<Config, D::Error> {
    let salvo = Map::deserialize(d)?;
    let mut tudo = padrao_nativo();
    tudo.extend(salvo);
    serde_json::from_value(Value::Object(tudo)).map_err(serde::de::Error::custom)
}

/// `CFG_PADRAO` com os campos de dinheiro já em centavos.
fn padrao_nativo() -> Map<String, Value> {
    let mut m = padrao_legado().clone();
    for k in CAMPOS_DINHEIRO {
        if let Some(v) = m.get_mut(k) {
            *v = Value::from(Centavos::de_reais(v.as_f64().unwrap_or(0.0)).0);
        }
    }
    m
}

impl Default for Config {
    fn default() -> Self {
        serde_json::from_value(Value::Object(padrao_nativo())).expect("CFG_PADRAO cabe na Config")
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn padroes_do_original() {
        let c = Config::default();
        assert_eq!((c.alerta, c.janela, c.dia_inicio, c.cartao_pct, c.renda_limite), (3, 10, 1, 80, 70));
        assert_eq!(c.csv_sep, ";");
        assert!(c.pagar_ao_conciliar && c.agrupar_sub && !c.saldo_com_aplic);
        assert_eq!(c.extras["menuOrdem"][0], "painel");
    }

    #[test]
    fn cfg_local_igual_ao_original() {
        let original: Vec<&str> =
            CONSTANTES["CFG_LOCAL"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(original, CFG_LOCAL);
    }

    #[test]
    fn salvo_por_cima_do_padrao() {
        let c: Config = com_padrao(serde_json::json!({ "alerta": 5, "tema": "escuro" })).unwrap();
        assert_eq!(c.alerta, 5);
        assert_eq!(c.janela, 10);
        assert_eq!(c.extras["tema"], "escuro");
    }
}
