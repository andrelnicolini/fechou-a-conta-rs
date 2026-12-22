//! Texto de PDF (o `textoPdfLegivel` do original): até 5 páginas, uma linha de texto por linha da página,
//! e no fim de cada página os links que ela tem (o QR Code da NFC-e costuma vir também como link).

use lopdf::{Document, Object};

/// Páginas lidas, como no original.
const PAGINAS: usize = 5;

/// Erro ao abrir o PDF (arquivo corrompido, cifrado ou sem texto).
#[derive(Debug, thiserror::Error)]
#[error("não consegui ler o PDF: {0}")]
pub struct ErroPdf(String);

fn links(doc: &Document, pagina: lopdf::ObjectId) -> Vec<String> {
    let uri = |a: &lopdf::Dictionary| -> Option<String> {
        let acao = doc.dereference(a.get(b"A").ok()?).ok()?.1.as_dict().ok()?;
        match doc.dereference(acao.get(b"URI").ok()?).ok()?.1 {
            Object::String(s, _) => Some(String::from_utf8_lossy(s).into_owned()),
            _ => None,
        }
    };
    doc.get_page_annotations(pagina).map_or_else(|_| Vec::new(), |v| v.into_iter().filter_map(uri).collect())
}

/// Texto do PDF, linha por linha (linhas vazias de fora).
///
/// # Errors
/// PDF corrompido ou que a biblioteca não abre.
pub fn texto_pdf(bytes: &[u8]) -> Result<String, ErroPdf> {
    // pdf-extract e lopdf entram em pânico com PDF malformado (achado pelo teste de propriedade): vira erro comum.
    // Depende de `panic = "unwind"` (o padrão); não trocar para "abort" no perfil de release.
    std::panic::catch_unwind(|| extrair(bytes)).map_err(|_| ErroPdf("arquivo malformado".into()))?
}

fn extrair(bytes: &[u8]) -> Result<String, ErroPdf> {
    let paginas = pdf_extract::extract_text_from_mem_by_pages(bytes).map_err(|e| ErroPdf(e.to_string()))?;
    let doc = Document::load_mem(bytes).ok();
    let ids: Vec<lopdf::ObjectId> = doc.as_ref().map_or_else(Vec::new, |d| d.get_pages().into_values().collect());
    let mut linhas = Vec::new();
    for (i, texto) in paginas.iter().take(PAGINAS).enumerate() {
        linhas.extend(texto.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned));
        if let (Some(d), Some(id)) = (&doc, ids.get(i)) {
            linhas.extend(links(d, *id));
        }
    }
    Ok(linhas.join("\n"))
}

#[cfg(test)]
mod testes {
    #[test]
    fn texto_igual_ao_do_original() {
        let raiz = format!("{}/../../fixtures", env!("CARGO_MANIFEST_DIR"));
        for n in ["darf", "fatura-energia"] {
            let b = std::fs::read(format!("{raiz}/entrada/{n}.pdf")).expect("pdf");
            let esperado =
                std::fs::read_to_string(format!("{raiz}/golden/funcoes/textoPdfLegivel/{n}.json")).expect("golden");
            assert_eq!(super::texto_pdf(&b).expect("ler"), esperado, "{n}");
        }
        assert!(super::texto_pdf(b"isto nao e pdf").is_err());
    }
}
