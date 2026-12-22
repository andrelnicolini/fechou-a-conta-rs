//! Leitura de documentos com o que o Windows já tem: o OCR (`Windows.Media.Ocr`, sem internet) e o desenho de
//! páginas de PDF (`Windows.Data.Pdf`, para PDF escaneado). O resto é o leitor único do `fc-import`.

use chrono::NaiveDate;
use fc_import::documento::{Contexto, Leitura, ler_documento};

/// Tipo MIME pela extensão (o diálogo de arquivos só dá o nome).
#[must_use]
pub fn mime(nome: &str) -> &'static str {
    let ext = nome.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    match ext.as_str() {
        "xml" => "text/xml",
        "pdf" => "application/pdf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "heic" | "heif" => "image/heic",
        "tif" | "tiff" => "image/tiff",
        _ => "application/octet-stream",
    }
}

/// `lerDocumento` com OCR, páginas de PDF e a consulta à SEFAZ. Demora (OCR, rede): chamar fora da interface.
#[must_use]
pub fn ler(nome: &str, bytes: &[u8], hoje: NaiveDate) -> Leitura {
    let ocr = |b: &[u8]| ocr(b);
    let paginas = |b: &[u8], n: usize| paginas_pdf(b, n);
    let ctx =
        Contexto { hoje, ocr: Some(&ocr), paginas: Some(&paginas), buscar: &fc_import::sefaz::buscar_pagina_nota };
    ler_documento(nome, mime(nome), bytes, &ctx)
}

/// Texto da imagem pelo OCR do Windows. O Windows não dá a confiança: vai 0 (a conferência não mostra).
#[cfg(windows)]
#[must_use]
pub fn ocr(bytes: &[u8]) -> Option<(String, u8)> {
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    let img = image::load_from_memory(bytes).ok()?;
    let max = OcrEngine::MaxImageDimension().ok()?;
    let img = if img.width() > max || img.height() > max {
        img.resize(max, max, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut px = rgba.into_raw();
    for p in px.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // RGBA → BGRA
    }
    let bmp = SoftwareBitmap::CreateWithAlpha(
        BitmapPixelFormat::Bgra8,
        i32::try_from(w).ok()?,
        i32::try_from(h).ok()?,
        BitmapAlphaMode::Premultiplied,
    )
    .ok()?;
    let escrita = DataWriter::new().ok()?;
    escrita.WriteBytes(&px).ok()?;
    bmp.CopyFromBuffer(&escrita.DetachBuffer().ok()?).ok()?;
    let motor = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let res = motor.RecognizeAsync(&bmp).ok()?.join().ok()?;
    let linhas: Vec<String> =
        res.Lines().ok()?.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string_lossy()).collect();
    Some((linhas.join("\n"), 0))
}

#[cfg(not(windows))]
#[must_use]
pub fn ocr(_bytes: &[u8]) -> Option<(String, u8)> {
    None
}

/// As primeiras `n` páginas do PDF como PNG, no dobro do tamanho (o OCR lê melhor). Vazio se não abrir.
#[cfg(windows)]
#[must_use]
pub fn paginas_pdf(bytes: &[u8], n: usize) -> Vec<Vec<u8>> {
    desenhar_pdf(bytes, n).unwrap_or_default()
}

#[cfg(windows)]
fn desenhar_pdf(bytes: &[u8], n: usize) -> windows::core::Result<Vec<Vec<u8>>> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
    let entrada = InMemoryRandomAccessStream::new()?;
    let escrita = DataWriter::CreateDataWriter(&entrada)?;
    escrita.WriteBytes(bytes)?;
    escrita.StoreAsync()?.join()?;
    escrita.FlushAsync()?.join()?;
    escrita.DetachStream()?;
    entrada.Seek(0)?;
    let doc = PdfDocument::LoadFromStreamAsync(&entrada)?.join()?;
    let mut paginas = Vec::new();
    for i in 0..doc.PageCount()?.min(u32::try_from(n).unwrap_or(u32::MAX)) {
        let pag = doc.GetPage(i)?;
        let opcoes = PdfPageRenderOptions::new()?;
        opcoes.SetBitmapEncoderId(BitmapEncoder::PngEncoderId()?)?;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "largura da página em pixels, positiva e pequena"
        )]
        opcoes.SetDestinationWidth((pag.Size()?.Width * 2.0) as u32)?;
        let saida = InMemoryRandomAccessStream::new()?;
        pag.RenderWithOptionsToStreamAsync(&saida, &opcoes)?.join()?;
        let tam = u32::try_from(saida.Size()?).unwrap_or(u32::MAX);
        let leitura = DataReader::CreateDataReader(&saida.GetInputStreamAt(0)?)?;
        leitura.LoadAsync(tam)?.join()?;
        let mut png = vec![0; tam as usize];
        leitura.ReadBytes(&mut png)?;
        paginas.push(png);
    }
    Ok(paginas)
}

#[cfg(not(windows))]
#[must_use]
pub fn paginas_pdf(_bytes: &[u8], _n: usize) -> Vec<Vec<u8>> {
    Vec::new()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn mime_pela_extensao() {
        assert_eq!(mime("Nota.XML"), "text/xml");
        assert_eq!(mime("cupom.jpeg"), "image/jpeg");
        assert_eq!(mime("sem-extensao"), "application/octet-stream");
    }

    /// O Windows desenha a página do PDF e o OCR lê o texto dela (precisa de um idioma de OCR instalado).
    #[cfg(windows)]
    #[test]
    fn ocr_do_windows_le_uma_imagem() {
        let pdf =
            std::fs::read(format!("{}/../fixtures/entrada/darf.pdf", env!("CARGO_MANIFEST_DIR"))).expect("darf.pdf");
        let paginas = paginas_pdf(&pdf, 1);
        assert_eq!(paginas.len(), 1, "o Windows desenhou a 1ª página");
        let (texto, _) = ocr(&paginas[0]).expect("OCR");
        assert!(!texto.trim().is_empty(), "o OCR leu algum texto");
    }
}
