//! CEP → rua, bairro, cidade e UF pelo ViaCEP (`buscarCep` do original). Só o CEP sai do computador.

use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;

/// O que o ViaCEP devolve e o app usa.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Endereco {
    #[serde(default)]
    pub logradouro: String,
    #[serde(default)]
    pub bairro: String,
    #[serde(default)]
    pub localidade: String,
    #[serde(default)]
    pub uf: String,
}

/// A resposta do ViaCEP: `None` quando o CEP não existe (`{"erro": true}`).
///
/// # Errors
/// Resposta que não é o JSON do ViaCEP.
pub fn ler_resposta(json: &str) -> Result<Option<Endereco>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if v.get("erro").is_some_and(|e| e == true || e == "true") {
        return Ok(None);
    }
    serde_json::from_value(v).map(Some).map_err(|e| e.to_string())
}

/// Busca o CEP (8 dígitos) no ViaCEP, com 7 s de limite como o original.
///
/// # Errors
/// CEP sem 8 dígitos, sem internet ou resposta estranha.
pub fn buscar(cep: &str) -> Result<Option<Endereco>, String> {
    let d: String = cep.chars().filter(char::is_ascii_digit).collect();
    if d.len() != 8 {
        return Err("o CEP tem 8 números".into());
    }
    let cliente = Client::builder().timeout(Duration::from_secs(7)).build().map_err(|e| e.to_string())?;
    let r = cliente.get(format!("https://viacep.com.br/ws/{d}/json/")).send().map_err(|e| e.to_string())?;
    ler_resposta(&r.text().map_err(|e| e.to_string())?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resposta_do_viacep() {
        let j = r#"{"cep":"01001-000","logradouro":"Praça da Sé","complemento":"lado ímpar","bairro":"Sé","localidade":"São Paulo","uf":"SP","ibge":"3550308"}"#;
        let e = ler_resposta(j).unwrap().unwrap();
        assert_eq!(
            (e.logradouro.as_str(), e.bairro.as_str(), e.localidade.as_str(), e.uf.as_str()),
            ("Praça da Sé", "Sé", "São Paulo", "SP")
        );
        assert_eq!(ler_resposta(r#"{"erro": true}"#).unwrap(), None);
        assert_eq!(ler_resposta(r#"{"erro": "true"}"#).unwrap(), None);
        assert!(ler_resposta("<html>").is_err());
        assert!(buscar("123").is_err());
    }
}
