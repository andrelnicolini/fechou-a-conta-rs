//! Versão nova (`checarAtualizacao` do original): a última release do repositório do app no GitHub.
//! Só o pedido sai do computador; nenhum dado do usuário vai junto.

use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::Client;

const ULTIMA: &str = "https://api.github.com/repos/andrelnicolini/fechou-a-conta-rs/releases/latest";

/// Uma versão publicada: número ("0.2.0") e a página dela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publicada {
    pub versao: String,
    pub pagina: String,
}

/// `versaoMaior`: "0.10.0" > "0.9.3" (compara número a número; o que falta conta como 0).
#[must_use]
pub fn maior(nova: &str, atual: &str) -> bool {
    let partes = |v: &str| -> [u64; 3] {
        let mut n = [0; 3];
        for (i, p) in v.trim_start_matches('v').split('.').take(3).enumerate() {
            n[i] = p.parse().unwrap_or(0);
        }
        n
    };
    partes(nova) > partes(atual)
}

/// A resposta de `releases/latest`.
///
/// # Errors
/// JSON que não é o do GitHub.
pub fn ler_resposta(json: &str) -> Result<Publicada, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let campo = |k: &str| v.get(k).and_then(serde_json::Value::as_str).map(str::to_owned);
    let versao = campo("tag_name").ok_or("resposta sem tag_name")?.trim_start_matches('v').to_owned();
    Ok(Publicada { versao, pagina: campo("html_url").unwrap_or_default() })
}

/// A última versão publicada; `None` se ainda não há nenhuma.
///
/// # Errors
/// Sem internet ou resposta estranha.
pub fn ultima() -> Result<Option<Publicada>, String> {
    let cliente = Client::builder()
        .timeout(Duration::from_secs(10))
        // o GitHub recusa pedidos sem User-Agent
        .user_agent("fechou-a-conta")
        .build()
        .map_err(|e| e.to_string())?;
    let r = cliente.get(ULTIMA).header("Accept", "application/vnd.github+json").send().map_err(|e| e.to_string())?;
    if r.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(format!("GitHub respondeu {}", r.status()));
    }
    ler_resposta(&r.text().map_err(|e| e.to_string())?).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compara_versoes_e_le_a_release() {
        assert!(maior("0.10.0", "0.9.3") && maior("1.0", "0.9.9") && maior("v0.1.1", "0.1.0"));
        assert!(!maior("0.1.0", "0.1.0") && !maior("0.1.0", "0.2.0"));
        let p =
            ler_resposta(r#"{"tag_name":"v0.2.0","html_url":"https://github.com/x/y/releases/tag/v0.2.0"}"#).unwrap();
        assert_eq!(
            p,
            Publicada { versao: "0.2.0".into(), pagina: "https://github.com/x/y/releases/tag/v0.2.0".into() }
        );
        assert!(ler_resposta("{}").is_err());
    }

    /// Consulta o GitHub de verdade: `cargo test -p fc-import -- --ignored github`.
    #[test]
    #[ignore = "precisa de internet"]
    fn consulta_o_github() {
        println!("{:?}", ultima());
    }
}
