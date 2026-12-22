//! Página da NFC-e no site da SEFAZ (o `nota:buscar` do processo Electron do original):
//! só `http(s)` em domínio `.gov.br`, 20 s de limite, até 3 MB, charset pelo cabeçalho ou pela tag `meta`.

use std::io::Read;
use std::time::Duration;

use reqwest::Url;
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use scraper::{Html, Node};

use crate::comum::{captura, regex};

const LIMITE_BYTES: u64 = 3_000_000;
const TEMPO_LIMITE: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum ErroSefaz {
    #[error("link que não é da SEFAZ")]
    NaoEhSefaz,
    #[error("não consegui falar com a SEFAZ: {0}")]
    Rede(String),
    #[error("SEFAZ respondeu {0}")]
    Status(u16),
    #[error("página grande demais")]
    Grande,
}

/// Endereço aceito: `http(s)` e domínio terminado em `.gov.br`.
#[must_use]
pub fn eh_sefaz(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some_and(|h| h.ends_with(".gov.br"))
}

/// Baixa a página da nota. Redirecionamentos também só podem ir para `.gov.br`.
///
/// # Errors
/// Link fora da SEFAZ, falha de rede, resposta diferente de 2xx ou página acima de 3 MB.
pub fn buscar_pagina_nota(url: &str) -> Result<String, ErroSefaz> {
    let u = Url::parse(url.trim()).map_err(|_| ErroSefaz::NaoEhSefaz)?;
    if !eh_sefaz(&u) {
        return Err(ErroSefaz::NaoEhSefaz);
    }
    baixar(u, eh_sefaz)
}

/// O download em si, com a regra de endereço como parâmetro (os testes usam um servidor local).
pub(crate) fn baixar(u: Url, permitido: fn(&Url) -> bool) -> Result<String, ErroSefaz> {
    let politica = Policy::custom(move |a| {
        if a.previous().len() > 5 || !permitido(a.url()) {
            a.error("redirecionamento para fora da SEFAZ")
        } else {
            a.follow()
        }
    });
    let cliente = Client::builder()
        .timeout(TEMPO_LIMITE)
        .redirect(politica)
        .build()
        .map_err(|e| ErroSefaz::Rede(e.to_string()))?;
    let r = cliente.get(u).send().map_err(|e| ErroSefaz::Rede(e.to_string()))?;
    if !r.status().is_success() {
        return Err(ErroSefaz::Status(r.status().as_u16()));
    }
    let tipo =
        r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let mut buf = Vec::new();
    r.take(LIMITE_BYTES + 1).read_to_end(&mut buf).map_err(|e| ErroSefaz::Rede(e.to_string()))?;
    if buf.len() as u64 > LIMITE_BYTES {
        return Err(ErroSefaz::Grande);
    }
    Ok(decodificar(&buf, &tipo))
}

/// Charset do cabeçalho, senão da tag `meta` nos primeiros 2 KB, senão UTF-8; rótulo desconhecido vira Latin-1.
fn decodificar(buf: &[u8], tipo: &str) -> String {
    let inicio: String = buf.iter().take(2048).map(|b| char::from(*b)).collect();
    let cs = captura(regex!(r"(?i)charset=([\w-]+)"), tipo, 1)
        .map(str::to_owned)
        .or_else(|| captura(regex!(r#"(?i)charset=["']?([\w-]+)"#), &inicio, 1).map(str::to_owned))
        .unwrap_or_else(|| "utf-8".into());
    let enc = encoding_rs::Encoding::for_label(cs.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252);
    enc.decode_with_bom_removal(buf).0.into_owned()
}

/// `htmlParaTexto`: a página em texto, uma linha por bloco, para o leitor genérico de cupom.
#[must_use]
pub fn html_para_texto(html: &str) -> String {
    let doc = Html::parse_document(html);
    let Some(corpo) =
        doc.root_element().children().filter_map(scraper::ElementRef::wrap).find(|e| e.value().name() == "body")
    else {
        return String::new();
    };
    let mut out = String::new();
    texto_de(corpo, &mut out);
    out
}

fn texto_de(el: scraper::ElementRef<'_>, out: &mut String) {
    for filho in el.children() {
        match filho.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(_) => {
                if let Some(e) = scraper::ElementRef::wrap(filho) {
                    if matches!(e.value().name(), "script" | "style") {
                        continue;
                    }
                    texto_de(e, out);
                    match e.value().name() {
                        "td" | "th" | "span" | "label" => out.push(' '),
                        "tr" | "p" | "div" | "li" | "br" | "h1" | "h2" | "h3" | "h4" | "table" => out.push('\n'),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod testes {
    use httpmock::prelude::*;

    use super::*;

    fn local(_: &Url) -> bool {
        true
    }

    #[test]
    fn so_aceita_gov_br() {
        for u in ["https://www.nfce.fazenda.sp.gov.br/qrcode?p=1", "http://nfce.sefaz.rs.gov.br/x"] {
            assert!(eh_sefaz(&Url::parse(u).expect("url")), "{u}");
        }
        for u in
            ["https://gov.br.exemplo.com/x", "ftp://x.gov.br/a", "https://exemplo.com/?a=.gov.br", "https://xgov.br/"]
        {
            assert!(!eh_sefaz(&Url::parse(u).expect("url")), "{u}");
        }
        assert!(matches!(buscar_pagina_nota("http://127.0.0.1/"), Err(ErroSefaz::NaoEhSefaz)));
        assert!(matches!(buscar_pagina_nota("não é link"), Err(ErroSefaz::NaoEhSefaz)));
    }

    #[test]
    fn baixa_com_charset_e_limites() {
        let srv = MockServer::start();
        srv.mock(|w, t| {
            w.path("/latin1");
            t.status(200)
                .header("content-type", "text/html; charset=iso-8859-1")
                .body(b"P\xe3o de A\xe7\xfacar".as_slice());
        });
        srv.mock(|w, t| {
            w.path("/meta");
            t.status(200)
                .header("content-type", "text/html")
                .body(b"<meta charset=\"windows-1252\">Caf\xe9".as_slice());
        });
        srv.mock(|w, t| {
            w.path("/erro");
            t.status(503);
        });
        srv.mock(|w, t| {
            w.path("/grande");
            t.status(200).body(vec![b'a'; 3_000_001]);
        });
        srv.mock(|w, t| {
            w.path("/fora");
            t.status(302).header("location", "http://exemplo.com/");
        });
        let url = |p: &str| Url::parse(&srv.url(p)).expect("url");
        assert_eq!(baixar(url("/latin1"), local).expect("latin1"), "Pão de Açúcar");
        assert!(baixar(url("/meta"), local).expect("meta").ends_with("Café"));
        assert!(matches!(baixar(url("/erro"), local), Err(ErroSefaz::Status(503))));
        assert!(matches!(baixar(url("/grande"), local), Err(ErroSefaz::Grande)));
        let so_local: fn(&Url) -> bool = |u| u.host_str() == Some("127.0.0.1");
        assert!(matches!(baixar(url("/fora"), so_local), Err(ErroSefaz::Rede(_))));
    }

    #[test]
    fn html_em_linhas() {
        let t = html_para_texto(
            "<html><body><script>x()</script><table><tr><td>ARROZ</td><td>5,25</td></tr></table><p>Total</p></body></html>",
        );
        assert_eq!(t, "ARROZ 5,25 \n\nTotal\n");
    }

    /// Manual, com internet: `cargo test -p fc-import sefaz -- --ignored`.
    #[test]
    #[ignore = "usa a internet"]
    fn sefaz_de_verdade() {
        let r =
            buscar_pagina_nota("https://www.nfce.fazenda.sp.gov.br/NFCeConsultaPublica/Paginas/ConsultaQRCode.aspx");
        assert!(!matches!(r, Err(ErroSefaz::NaoEhSefaz)), "{r:?}");
    }
}
