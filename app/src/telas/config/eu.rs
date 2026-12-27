//! Configurações › Meu perfil (parte 1): "🖼️ Foto ou avatar" (`cfg.avatar`: um emoji ou uma foto 96×96 em
//! `data:image/jpeg;base64,…`, como o original) e "🪪 Dados pessoais" (`eu[0]`; o apelido é o `cfg.nome`).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Eu};
use fc_import::comum::{cnpj_valido, cpf_valido};
use serde_json::Value;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::telas::contas::ler_data;
use crate::{CfEu, Principal, servicos};

/// `EMOJIS_AV`.
const EMOJIS: [&str; 40] = [
    "🙂",
    "😎",
    "👩",
    "👨",
    "👵",
    "👴",
    "🧑‍💼",
    "👶",
    "👤",
    "🐶",
    "🐱",
    "🐾",
    "🐟",
    "🧸",
    "🐷",
    "🏠",
    "🏢",
    "💰",
    "⭐",
    "❤️",
    "👑",
    "💎",
    "🚀",
    "🌸",
    "🌳",
    "☀️",
    "🌙",
    "🎵",
    "🎮",
    "⚽",
    "🎨",
    "📷",
    "📖",
    "☕",
    "🚗",
    "🏍️",
    "🚲",
    "✈️",
    "🏖️",
    "🏔️",
];
/// O select do estado civil (o índice 0 é "—").
const ESTADO_CIVIL: [&str; 7] =
    ["—", "Casado(a)", "Divorciado(a)", "Separado(a)", "Solteiro(a)", "União estável", "Viúvo(a)"];
const PREFIXO_FOTO: &str = "data:image/jpeg;base64,";

/// Foto escolhida → quadrado do meio, 96×96, JPEG 85% (o `arqAvatar` do original).
fn foto_de_arquivo(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let lado = img.width().min(img.height());
    let quadrado = img.crop_imm((img.width() - lado) / 2, (img.height() - lado) / 2, lado, lado);
    let pequena = quadrado.resize_exact(96, 96, image::imageops::FilterType::Triangle).to_rgb8();
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85).encode_image(&pequena).ok()?;
    Some(format!("{PREFIXO_FOTO}{}", STANDARD.encode(jpg)))
}

/// A foto do `cfg.avatar` para mostrar (`None` se é emoji, vazio ou não abre).
pub fn foto(avatar: &str) -> Option<Image> {
    let b64 = avatar.strip_prefix("data:image/")?.split_once(";base64,")?.1;
    let img = image::load_from_memory(&STANDARD.decode(b64).ok()?).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h)))
}

/// `(emoji, foto)` do avatar; sem nenhum dos dois, o emoji é vazio.
pub fn avatar(d: &Dados) -> (String, Option<Image>) {
    let a = d.cfg.extras.get("avatar").and_then(Value::as_str).unwrap_or("");
    if a.starts_with("data:") { (String::new(), foto(a)) } else { (a.to_owned(), None) }
}

fn eu_mut(d: &mut Dados) -> &mut Eu {
    if d.eu.is_empty() {
        d.eu.push(Eu::default());
    }
    &mut d.eu[0]
}

fn texto<'a>(d: &'a Dados, k: &str) -> &'a str {
    d.eu.first().and_then(|e| e.extras.get(k)).and_then(Value::as_str).unwrap_or("")
}

fn pj(d: &Dados) -> bool {
    texto(d, "tipo") == "pj"
}

/// `encaixa`: só os dígitos, na máscara (`#` = dígito).
pub(super) fn mascara(v: &str, m: &str) -> String {
    let mut dig = v.chars().filter(char::is_ascii_digit);
    let mut out = String::new();
    for c in m.chars() {
        if c == '#' {
            match dig.next() {
                Some(x) => out.push(x),
                None => break,
            }
        } else if dig.clone().next().is_some() {
            out.push(c);
        }
    }
    out
}

/// Um campo do formulário (`fEu` change). `Err` com o aviso quando não salva.
fn mudar(d: &mut Dados, k: &str, v: &str) -> Result<(), String> {
    let v = v.trim();
    match k {
        "apelido" => {
            d.cfg.extras.insert("nome".into(), v.into());
            return Ok(());
        }
        "renda" => {
            let r = if v.is_empty() {
                None
            } else {
                Some(Centavos::ler(v).ok_or("⚠️ Valor inválido: use só números, como 1.234,56.")?)
            };
            eu_mut(d).renda = r.filter(|c| c.0 > 0);
            return Ok(());
        }
        _ => {}
    }
    let guardar = match k {
        "doc" if !v.is_empty() => {
            let (ok, m, nome) = if pj(d) {
                (cnpj_valido(v), "##.###.###/####-##", "CNPJ")
            } else {
                (cpf_valido(v), "###.###.###-##", "CPF")
            };
            if !ok {
                return Err(format!("⚠️ {nome} inválido: confira os números (não foi salvo)."));
            }
            mascara(v, m)
        }
        "nasc" if !v.is_empty() => {
            // aceita também só os 8 dígitos (07031980)
            let v = if v.len() == 8 && v.chars().all(|c| c.is_ascii_digit()) {
                mascara(v, "##/##/####")
            } else {
                v.to_owned()
            };
            ler_data(&v).ok_or("⚠️ Escreva a data como dd/mm/aaaa.")?.format("%Y-%m-%d").to_string()
        }
        _ => v.to_owned(),
    };
    eu_mut(d).extras.insert(k.into(), guardar.into());
    Ok(())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfEu>();
    c.set_emojis(modelo(EMOJIS.iter().map(|x| (*x).into()).collect()));
    c.set_pj(pj(d));
    c.set_nome_completo(texto(d, "nomeCompleto").into());
    c.set_apelido(d.cfg.extras.get("nome").and_then(Value::as_str).unwrap_or("").into());
    c.set_doc(texto(d, "doc").into());
    c.set_rg(texto(d, "rg").into());
    c.set_nasc(ler_data(texto(d, "nasc")).map_or_default(|n| n.format("%d/%m/%Y").to_string()).into());
    c.set_profissao(texto(d, "profissao").into());
    c.set_estados(modelo(ESTADO_CIVIL.iter().map(|x| (*x).into()).collect()));
    c.set_estado(
        ESTADO_CIVIL.iter().position(|x| *x == texto(d, "estadoCivil")).map_or(0, |i| i32::try_from(i).unwrap_or(0)),
    );
    c.set_renda(d.eu.first().and_then(|x| x.renda).map_or_default(Centavos::numero).into());
}

/// A foto do perfil, no alto de todas as telas e em Meu Perfil.
pub fn mostrar_avatar(ui: &Principal, d: &Dados) {
    let c = ui.global::<CfEu>();
    let (emoji, img) = avatar(d);
    c.set_avatar_emoji(emoji.into());
    c.set_tem_foto(img.is_some());
    c.set_avatar_foto(img.unwrap_or_default());
}

fn salvar_avatar(ui: &Principal, est: &Estado, a: String, aviso: &str) {
    let mut e = est.borrow_mut();
    e.dados.cfg.extras.insert("avatar".into(), a.into());
    gravar(ui, &mut e);
    if !aviso.is_empty() {
        servicos::avisar(ui, aviso);
    }
}

fn escolher_foto(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_FOTO é a imagem escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_FOTO").ok()).flatten();
    let Some(caminho) = teste.map(std::path::PathBuf::from).or_else(|| {
        rfd::FileDialog::new().set_title("FOTO").add_filter("Imagem", &["jpg", "jpeg", "png", "webp"]).pick_file()
    }) else {
        return;
    };
    match std::fs::read(&caminho).ok().as_deref().and_then(foto_de_arquivo) {
        Some(a) => salvar_avatar(ui, est, a, "🖼️ Foto salva"),
        None => servicos::avisar(ui, "⚠️ Não consegui abrir essa imagem."),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfEu>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_emoji(move |x| {
        if let Some(ui) = fraca.upgrade() {
            salvar_avatar(&ui, &est, x.into(), "");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_escolher_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_foto(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_sem_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            salvar_avatar(&ui, &est, String::new(), "");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_campo(move |k, v| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let antes = e.dados.clone();
        match mudar(&mut e.dados, &k, &v) {
            Ok(()) if e.dados == antes => {}
            Ok(()) => {
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "💾 Salvo");
            }
            Err(aviso) => servicos::avisar(&ui, &aviso),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_estado_civil(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let v = usize::try_from(i).ok().filter(|i| *i > 0).and_then(|i| ESTADO_CIVIL.get(i)).copied().unwrap_or("");
        let mut e = est.borrow_mut();
        eu_mut(&mut e.dados).extras.insert("estadoCivil".into(), v.into());
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "💾 Salvo");
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_tipo(move |empresa| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        eu_mut(&mut e.dados).extras.insert("tipo".into(), if empresa { "pj" } else { "pf" }.into());
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "💾 Salvo");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campos_mascaras_e_foto() {
        let mut d = crate::acesso::dados_novos();
        assert!(mudar(&mut d, "doc", "529.982.247-24").is_err(), "dígito errado");
        mudar(&mut d, "doc", "52998224725").unwrap();
        assert_eq!(texto(&d, "doc"), "529.982.247-25");
        mudar(&mut d, "tipo", "pj").unwrap();
        mudar(&mut d, "doc", "11222333000181").unwrap();
        assert_eq!(texto(&d, "doc"), "11.222.333/0001-81");
        mudar(&mut d, "nasc", "07/03/1980").unwrap();
        assert_eq!(texto(&d, "nasc"), "1980-03-07");
        mudar(&mut d, "nasc", "08031980").unwrap();
        assert_eq!(texto(&d, "nasc"), "1980-03-08");
        assert!(mudar(&mut d, "nasc", "31/02/1980").is_err());
        mudar(&mut d, "renda", "9.200,00").unwrap();
        assert_eq!(d.eu[0].renda, Some(Centavos(920_000)));
        mudar(&mut d, "apelido", " Ana ").unwrap();
        assert_eq!(d.cfg.extras["nome"], "Ana");
        assert_eq!(mascara("123", "#####-###"), "123");

        let mut png = Vec::new();
        image::RgbImage::from_pixel(300, 200, image::Rgb([200, 30, 30]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let a = foto_de_arquivo(&png).unwrap();
        assert!(a.starts_with(PREFIXO_FOTO));
        let img = foto(&a).unwrap();
        assert_eq!((img.size().width, img.size().height), (96, 96));
    }
}
