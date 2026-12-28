//! Cotação do dólar no Banco Central (PTAX, compra). Só a data sai do computador, nunca o valor.

use std::time::Duration;

use chrono::{Duration as Dias, NaiveDate};
use reqwest::blocking::Client;

/// A última cotação da resposta: (reais por dólar, dia dela). `None`: nenhuma no período.
///
/// # Errors
/// Resposta que não é o JSON do Banco Central.
pub fn ler_resposta(json: &str) -> Result<Option<(f64, NaiveDate)>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let l = v.get("value").and_then(|l| l.as_array()).ok_or("resposta estranha do Banco Central")?;
    let Some(x) = l.first() else { return Ok(None) };
    let cotacao = x.get("cotacaoCompra").and_then(serde_json::Value::as_f64).filter(|c| *c > 0.0);
    let dia = x.get("dataHoraCotacao").and_then(|t| t.as_str()).and_then(|t| t.get(..10)?.parse().ok());
    Ok(Some((cotacao.ok_or("cotação estranha")?, dia.ok_or("data estranha")?)))
}

/// O dólar do dia ou, sem cotação nele (fim de semana, feriado, hoje cedo), o do último dia útil antes.
///
/// # Errors
/// Sem internet ou resposta estranha.
pub fn dolar(dia: NaiveDate) -> Result<Option<(f64, NaiveDate)>, String> {
    let f = |d: NaiveDate| d.format("%m-%d-%Y");
    let url = format!(
        "https://olinda.bcb.gov.br/olinda/servico/PTAX/versao/v1/odata/CotacaoDolarPeriodo(dataInicial=@a,dataFinalCotacao=@b)?@a='{}'&@b='{}'&$top=1&$orderby=dataHoraCotacao%20desc&$format=json",
        f(dia - Dias::days(10)),
        f(dia)
    );
    let cliente = Client::builder().timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string())?;
    let r =
        cliente.get(url).send().and_then(reqwest::blocking::Response::error_for_status).map_err(|e| e.to_string())?;
    ler_resposta(&r.text().map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resposta_do_banco_central() {
        let j = r#"{"value":[{"cotacaoCompra":5.67720,"cotacaoVenda":5.67790,"dataHoraCotacao":"2026-12-24 11:08:38.123437"}]}"#;
        assert_eq!(ler_resposta(j).unwrap(), Some((5.6772, NaiveDate::from_ymd_opt(2026, 12, 24).unwrap())));
        assert_eq!(ler_resposta(r#"{"value":[]}"#).unwrap(), None);
        assert!(ler_resposta("<html>").is_err());
        assert!(ler_resposta(r#"{"value":[{"cotacaoCompra":0}]}"#).is_err());
    }
}
