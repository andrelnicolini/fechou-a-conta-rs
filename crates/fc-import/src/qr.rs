//! QR Code de foto (o `lerQR` do original, que usava jsQR) e o que o QR da NFC-e diz (`infoQR`).

use image::GenericImageView;
use image::imageops::FilterType;

use crate::comum::{acha, fatia, regex};

/// O original reduz a foto para no máximo 1.600 px no lado maior antes de procurar o QR.
const LADO_MAX: u32 = 1600;

/// Texto do primeiro QR Code achado na imagem; `None` se a imagem não abre ou não tem QR legível.
#[must_use]
pub fn ler_qr(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let (l, a) = img.dimensions();
    let img = if l.max(a) > LADO_MAX { img.resize(LADO_MAX, LADO_MAX, FilterType::Triangle) } else { img };
    let mut prep = rqrr::PreparedImage::prepare(img.to_luma8());
    prep.detect_grids().into_iter().find_map(|g| g.decode().ok().map(|(_, texto)| texto))
}

/// O que o QR Code do cupom traz: a chave de 44 dígitos e o link da SEFAZ.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoQr {
    pub chave: String,
    pub cnpj: String,
    pub modelo: &'static str,
    /// Link da SEFAZ ("" se o texto não é um link).
    pub url: String,
}

/// `infoQR`: `None` se o texto não tem uma sequência de 44 dígitos.
#[must_use]
pub fn info_qr(txt: &str) -> Option<InfoQr> {
    let chave = regex!(r"\d{44}").find(txt).ok().flatten()?.as_str().to_owned();
    Some(InfoQr {
        cnpj: fatia(&chave, 6, 20),
        modelo: if fatia(&chave, 20, 22) == "65" { "NFC-e" } else { "NF-e" },
        url: if acha(regex!(r"(?i)^https?://"), txt) { txt.trim().to_owned() } else { String::new() },
        chave,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    const URL: &str =
        "https://www.nfce.fazenda.sp.gov.br/qrcode?p=35261211222333000181650010000008911000012346|2|1|1|abc";

    fn png(texto: &str, escala: u32) -> Vec<u8> {
        let img = qrcode::QrCode::new(texto)
            .expect("qr")
            .render::<image::Luma<u8>>()
            .module_dimensions(escala, escala)
            .build();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).expect("png");
        out.into_inner()
    }

    #[test]
    fn le_qr_de_imagem() {
        assert_eq!(ler_qr(&png(URL, 6)).as_deref(), Some(URL));
        // foto grande: passa pela redução para 1.600 px
        assert_eq!(ler_qr(&png(URL, 60)).as_deref(), Some(URL));
        assert_eq!(ler_qr(b"nao e imagem"), None);
    }

    #[test]
    fn info_do_qr() {
        let i = info_qr(URL).expect("info");
        assert_eq!(i.chave, "35261211222333000181650010000008911000012346");
        assert_eq!((i.cnpj.as_str(), i.modelo), ("11222333000181", "NFC-e"));
        assert_eq!(i.url, URL);
        assert_eq!(
            info_qr("35261211222333000181550010000008911000012346").map(|i| (i.modelo, i.url)),
            Some(("NF-e", String::new()))
        );
        assert_eq!(info_qr("123"), None);
    }
}
