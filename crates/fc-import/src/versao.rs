//! Versão nova (`checarAtualizacao` do original): a última release do repositório do app no GitHub.
//! Só o pedido sai do computador; nenhum dado do usuário vai junto.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::blocking::Client;
use sha2::{Digest, Sha256};

const ULTIMA: &str = "https://api.github.com/repos/andrelnicolini/fechou-a-conta-rs/releases/latest";
/// Só o que foi publicado neste projeto pode ser instalado.
const ARQUIVOS: &str = "https://github.com/andrelnicolini/fechou-a-conta-rs/releases/download/";
/// O instalador tem uns 40 MB; muito mais que isso não é ele.
const MAXIMO: u64 = 300 * 1024 * 1024;

/// Uma versão publicada: número ("0.2.0") e a página dela.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publicada {
    pub versao: String,
    pub pagina: String,
    /// O `.msi`, se veio com tudo o que é preciso para conferir antes de abrir.
    pub instalador: Option<Instalador>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instalador {
    pub endereco: String,
    pub tamanho: u64,
    /// SHA-256 em hexadecimal: a "impressão digital" que o GitHub calcula do arquivo publicado.
    pub sha256: String,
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
    let instalador = v.get("assets").and_then(serde_json::Value::as_array).into_iter().flatten().find_map(instalador);
    Ok(Publicada { versao, pagina: campo("html_url").unwrap_or_default(), instalador })
}

fn instalador(a: &serde_json::Value) -> Option<Instalador> {
    let campo = |k: &str| a.get(k).and_then(serde_json::Value::as_str);
    let endereco = campo("browser_download_url")
        .filter(|u| u.starts_with(ARQUIVOS) && Path::new(u).extension().is_some_and(|e| e == "msi"))?;
    let sha256 = campo("digest")?.strip_prefix("sha256:")?.to_ascii_lowercase();
    let tamanho = a.get("size")?.as_u64().filter(|t| (1..=MAXIMO).contains(t))?;
    let certo = sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit());
    certo.then(|| Instalador { endereco: endereco.to_owned(), tamanho, sha256 })
}

/// Baixa o instalador para `destino`. O arquivo só é gravado se tiver o tamanho e o SHA-256 publicados.
///
/// # Errors
/// Sem internet, disco cheio ou um arquivo diferente do publicado.
pub fn baixar(i: &Instalador, destino: &Path) -> Result<(), String> {
    let r = cliente(Duration::from_secs(600))?.get(&i.endereco).send().map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("GitHub respondeu {}", r.status()));
    }
    let mut dados = Vec::new();
    r.take(i.tamanho + 1).read_to_end(&mut dados).map_err(|e| e.to_string())?;
    let sha256 = Sha256::digest(&dados).iter().fold(String::new(), |s, b| s + &format!("{b:02x}"));
    if dados.len() as u64 != i.tamanho || sha256 != i.sha256 {
        return Err("o arquivo baixado não é igual ao publicado".into());
    }
    std::fs::write(destino, dados).map_err(|e| e.to_string())
}

fn cliente(espera: Duration) -> Result<Client, String> {
    // o GitHub recusa pedidos sem User-Agent
    Client::builder().timeout(espera).user_agent("fechou-a-conta").build().map_err(|e| e.to_string())
}

/// A última versão publicada; `None` se ainda não há nenhuma.
///
/// # Errors
/// Sem internet ou resposta estranha.
pub fn ultima() -> Result<Option<Publicada>, String> {
    let r = cliente(Duration::from_secs(10))?;
    let r = r.get(ULTIMA).header("Accept", "application/vnd.github+json").send().map_err(|e| e.to_string())?;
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
        assert!(
            maior("0.10.0", "0.9.3") && maior("0.9.10", "0.9.9") && maior("1.0", "0.9.9") && maior("v0.1.1", "0.1.0")
        );
        assert!(!maior("0.1.0", "0.1.0") && !maior("0.1.0", "0.2.0"));
        let p =
            ler_resposta(r#"{"tag_name":"v0.2.0","html_url":"https://github.com/x/y/releases/tag/v0.2.0"}"#).unwrap();
        assert_eq!(
            p,
            Publicada {
                versao: "0.2.0".into(),
                pagina: "https://github.com/x/y/releases/tag/v0.2.0".into(),
                instalador: None
            }
        );
        assert!(ler_resposta("{}").is_err());
    }

    #[test]
    fn so_aceita_o_instalador_deste_projeto_e_com_como_conferir() {
        let le = |url: &str, digest: &str| {
            let r = serde_json::json!({ "tag_name": "v9.0.0", "assets": [
                { "browser_download_url": url, "size": 5, "digest": digest }
            ] });
            ler_resposta(&r.to_string()).unwrap().instalador
        };
        let (bom, sha) = (format!("{ARQUIVOS}v9.0.0/FechouAConta-9.0.0.msi"), format!("sha256:{}", "a".repeat(64)));
        assert_eq!(le(&bom, &sha).unwrap().sha256, "a".repeat(64));
        assert!(le(&bom, "").is_none() && le(&bom, "sha256:abc").is_none());
        assert!(le("https://github.com/outro/projeto/releases/download/v9/x.msi", &sha).is_none());
        assert!(le(&format!("{ARQUIVOS}v9.0.0/x.exe"), &sha).is_none());
    }

    #[test]
    fn so_grava_o_instalador_igual_ao_publicado() {
        let servidor = httpmock::MockServer::start();
        servidor.mock(|quando, entao| {
            quando.path("/x.msi");
            entao.status(200).body("abc");
        });
        let pasta = tempfile::tempdir().unwrap();
        let destino = pasta.path().join("x.msi");
        let mut i = Instalador {
            endereco: servidor.url("/x.msi"),
            tamanho: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        baixar(&i, &destino).unwrap();
        assert_eq!(std::fs::read(&destino).unwrap(), b"abc");
        std::fs::remove_file(&destino).unwrap();
        i.tamanho = 2;
        assert!(baixar(&i, &destino).is_err());
        (i.tamanho, i.sha256) = (3, "0".repeat(64));
        assert!(baixar(&i, &destino).is_err() && !destino.exists());
    }

    /// Consulta o GitHub de verdade: `cargo test -p fc-import -- --ignored github`.
    #[test]
    #[ignore = "precisa de internet"]
    fn consulta_o_github() {
        println!("{:?}", ultima());
    }
}
