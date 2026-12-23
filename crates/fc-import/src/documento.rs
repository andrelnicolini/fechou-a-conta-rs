//! Leitor único de documentos (`lerDocumento` e `lerCupom` do original): XML, PDF ou foto → dados para conferir.
//! O OCR e a consulta à SEFAZ entram como funções, para a tela escolher (e os testes simularem).

use chrono::NaiveDate;
use fc_core::dinheiro::Centavos;
use fc_core::regras::categorizacao::sem_acento;
use serde::Serialize;

use crate::comum::{Documento, acha, acha_chave, chave_valida, cnpj_valido, cpf_valido, num, regex, round2, soma};
use crate::cupom::parse_cupom_texto;
use crate::danfe::itens_danfe;
use crate::fatura::itens_fatura;
use crate::nfce::parse_nfce_html;
use crate::nfe::{parse_cte, parse_nfe};
use crate::nfse::parse_nfse;
use crate::pdf::texto_pdf;
use crate::qr::{info_qr, ler_qr};
use crate::sefaz::{ErroSefaz, html_para_texto};
use crate::texto::{dados_do_texto, ler_texto, tipo_por_texto};

/// OCR: texto de uma imagem e a confiança (0 a 100).
pub type Ocr<'a> = &'a dyn Fn(&[u8]) -> Option<(String, u8)>;

/// As primeiras `n` páginas de um PDF desenhadas como imagem (PNG), como o `paginasPdf` do original.
pub type Paginas<'a> = &'a dyn Fn(&[u8], usize) -> Vec<Vec<u8>>;

/// O que o leitor precisa de fora.
pub struct Contexto<'a> {
    pub hoje: NaiveDate,
    /// `None` = sem OCR neste aparelho.
    pub ocr: Option<Ocr<'a>>,
    /// `None` = sem como desenhar PDF neste aparelho (PDF escaneado fica com o pouco texto que tiver).
    pub paginas: Option<Paginas<'a>>,
    /// Página da nota na SEFAZ (normalmente `sefaz::buscar_pagina_nota`).
    pub buscar: &'a dyn Fn(&str) -> Result<String, ErroSefaz>,
}

/// Resultado da leitura, com os campos que precisam ser conferidos.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Leitura {
    /// "xml", "pdf", "qr", "ocr" ou "" (não leu).
    pub origem: &'static str,
    pub tipo: String,
    pub d: Documento,
    pub duvidas: Vec<&'static str>,
    pub erro: Option<String>,
    #[serde(skip)]
    pub conf: u8,
    #[serde(skip)]
    pub texto: String,
    /// Imagem para a prévia da conferência: a própria foto ou a 1ª página do PDF.
    #[serde(skip)]
    pub previa: Vec<u8>,
}

fn num_da_chave(k: &str) -> String {
    if k.len() == 44 && k.bytes().all(|b| b.is_ascii_digit()) { num(&k[25..34]).to_string() } else { String::new() }
}

fn cheio(s: Option<&String>) -> bool {
    s.is_some_and(|s| !s.is_empty())
}

fn com_total(d: &Documento) -> bool {
    d.total.is_some_and(|t| t.0 > 0)
}

/// `{ ...a, ...b }` só com os campos de `b` que têm valor (o filtro `v && …` do original).
fn sobrepor(a: Documento, b: Documento) -> Documento {
    let pega = |x: Option<String>, y: Option<String>| if cheio(y.as_ref()) { y } else { x };
    let total = if com_total(&b) { b.total } else { a.total };
    Documento {
        loja: pega(a.loja, b.loja),
        cnpj: pega(a.cnpj, b.cnpj),
        cidade: pega(a.cidade, b.cidade),
        itens: if b.itens.is_empty() { a.itens } else { b.itens },
        data: pega(a.data, b.data),
        total,
        chave: pega(a.chave, b.chave),
        modelo: pega(a.modelo, b.modelo),
        url: pega(a.url, b.url),
        numero: pega(a.numero, b.numero),
        obs: pega(a.obs, b.obs),
        venc: pega(a.venc, b.venc),
    }
}

/// `lerCupom`: foto ou PDF do cupom → dados da nota; `None` se não achar QR Code nem chave.
#[must_use]
pub fn ler_cupom(bytes: &[u8], pdf: bool, ctx: &Contexto<'_>) -> Option<Documento> {
    let legivel = if pdf { texto_pdf(bytes).unwrap_or_default() } else { String::new() };
    let lido = if legivel.is_empty() { None } else { parse_cupom_texto(&legivel) };
    let txt = if pdf { legivel } else { ler_qr(bytes).unwrap_or_default() };
    let url = regex!(r#"https?://[^\s()<>"'\\]+"#)
        .find_iter(&txt)
        .filter_map(Result::ok)
        .map(|m| m.as_str())
        .find(|u| acha(regex!(r"\d{44}"), u))
        .unwrap_or_default()
        .to_owned();
    let chave = lido.as_ref().and_then(|l| l.chave.clone()).filter(|c| !c.is_empty()).unwrap_or_else(|| {
        let achada = regex!(r"\d{44}")
            .find(&url)
            .ok()
            .flatten()
            .or_else(|| regex!(r"\d{4}(?: ?\d{4}){10}").find(&txt).ok().flatten());
        achada.map_or(String::new(), |m| m.as_str().replace(' ', ""))
    });
    let Some(q) = info_qr(if acha(regex!(r"\d{44}"), &url) { &url } else { &chave }) else {
        return lido.filter(com_total).map(|l| {
            let chave = l.chave.clone().filter(|c| !c.is_empty()).unwrap_or_else(|| {
                let total = l.total.unwrap_or_default().reais();
                format!("CUPOM-{}-{}-{total}", l.cnpj.as_deref().unwrap_or(""), l.data.as_deref().unwrap_or(""))
            });
            Documento { modelo: Some("NFC-e".into()), url: Some(String::new()), chave: Some(chave), ..l }
        });
    };
    let mut n = Documento {
        chave: Some(q.chave.clone()),
        cnpj: Some(q.cnpj.clone()),
        modelo: Some(q.modelo.into()),
        url: Some(url.clone()),
        loja: Some(String::new()),
        cidade: Some(String::new()),
        data: Some(String::new()),
        total: Some(Centavos::ZERO),
        ..Documento::default()
    };
    if let Some(l) = lido.filter(com_total) {
        let cnpj = if cheio(l.cnpj.as_ref()) { l.cnpj.clone() } else { Some(q.cnpj.clone()) };
        let tem_itens = !l.itens.is_empty();
        n = Documento { chave: Some(q.chave.clone()), cnpj, modelo: n.modelo, url: n.url, numero: n.numero, ..l };
        if tem_itens {
            return Some(n); // o próprio PDF já tem tudo
        }
    }
    // QR em contingência traz o valor: chave|versão|ambiente|dia|valor|…
    let p: Vec<&str> = url.split_once("p=").map_or("", |(_, r)| r.split("p=").next().unwrap_or(r)).split('|').collect();
    if p.len() >= 8 && num(p[4]) > 0.0 {
        n.total = Some(Centavos::de_reais(round2(num(p[4]))));
    }
    if !url.is_empty()
        && let Ok(html) = (ctx.buscar)(&url)
        && let Some(d) = parse_nfce_html(&html).or_else(|| parse_cupom_texto(&html_para_texto(&html))).filter(com_total)
    {
        let cnpj = if cheio(d.cnpj.as_ref()) { d.cnpj.clone() } else { Some(q.cnpj) };
        n = Documento { chave: n.chave, cnpj, modelo: n.modelo, url: n.url, numero: n.numero, ..d };
    }
    Some(n)
}

/// `fecharLeitura`: campos que faltaram, ou que vieram do OCR (que erra números), ficam marcados para conferir.
fn fechar(mut r: Leitura) -> Leitura {
    let d = &r.d;
    let mut falta: Vec<&'static str> = Vec::new();
    for (campo, ok) in [("loja", cheio(d.loja.as_ref())), ("total", com_total(d)), ("data", cheio(d.data.as_ref()))] {
        if !ok {
            falta.push(campo);
        }
    }
    if let Some(c) = d.cnpj.as_deref().filter(|c| !c.is_empty())
        && !(if c.len() == 14 { cnpj_valido(c) } else { cpf_valido(c) })
    {
        falta.push("cnpj");
    }
    if r.origem == "ocr" {
        falta.extend(["total", "data"]);
        if cheio(d.cnpj.as_ref()) {
            falta.push("cnpj");
        }
        if matches!(r.tipo.as_str(), "Boleto" | "Guia" | "Fatura") {
            falta.push("venc");
        }
    }
    if !d.itens.is_empty() && (soma(&d.itens).0 - d.total.unwrap_or_default().0).abs() > 1 {
        falta.push("total");
    }
    let mut vistos = Vec::new();
    falta.retain(|c| {
        if vistos.contains(c) {
            false
        } else {
            vistos.push(*c);
            true
        }
    });
    r.duvidas = falta;
    r
}

/// `lerDocumento`. `nome` e `mime` decidem o tipo de arquivo, como no original.
#[must_use]
pub fn ler_documento(nome: &str, mime: &str, bytes: &[u8], ctx: &Contexto<'_>) -> Leitura {
    let xml = acha(regex!(r"(?i)xml"), mime) || acha(regex!(r"(?i)\.xml$"), nome);
    let pdf = acha(regex!(r"(?i)pdf"), mime) || acha(regex!(r"(?i)\.pdf$"), nome);
    let img =
        acha(regex!(r"(?i)^image/"), mime) || acha(regex!(r"(?i)\.(jpe?g|png|webp|bmp|gif|heic|heif|tiff?)$"), nome);
    let mut r = Leitura { tipo: "Nota".into(), conf: 100, ..Leitura::default() };
    if xml {
        let t = ler_texto(bytes);
        r.origem = "xml";
        let Some(n) = parse_nfe(&t).or_else(|| parse_cte(&t)).or_else(|| parse_nfse(&t)) else {
            r.texto = t;
            r.erro = Some("Este XML não é de NF-e, NFC-e, CT-e nem NFS-e. Preencha os dados abaixo.".into());
            return r;
        };
        r.texto = t;
        r.tipo = n.modelo.clone().filter(|m| !m.is_empty()).unwrap_or_else(|| "Nota".into());
        let numero = n
            .numero
            .clone()
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| num_da_chave(n.chave.as_deref().unwrap_or("")));
        r.d = Documento { numero: Some(numero), ..n };
        return fechar(r);
    }
    if !pdf && !img {
        r.erro = Some("O app lê XML, PDF e fotos. Este arquivo fica só anexado: preencha os dados.".into());
        return r;
    }
    let mut qr = String::new();
    if pdf {
        r.texto = texto_pdf(bytes).unwrap_or_default();
        r.origem = "pdf";
        let pouco = pouco_texto(&r.texto);
        let paginas = ctx.paginas.map_or_else(Vec::new, |f| f(bytes, if pouco { 3 } else { 1 }));
        if pouco && !paginas.is_empty() {
            // PDF escaneado: só imagem
            r.origem = "ocr";
            let mut partes = Vec::new();
            for p in &paginas {
                if let Some((t, conf)) = ctx.ocr.and_then(|ocr| ocr(p)) {
                    partes.push(t);
                    r.conf = r.conf.min(conf);
                }
                if qr.is_empty() {
                    qr = ler_qr(p).unwrap_or_default();
                }
            }
            r.texto = partes.join("\n");
        }
        r.previa = paginas.into_iter().next().unwrap_or_default();
    } else {
        r.previa = bytes.to_vec();
        qr = ler_qr(bytes).unwrap_or_default();
        if acha(regex!(r"\d{44}"), &qr) {
            r.origem = "qr";
        } else if let Some((texto, conf)) = ctx.ocr.and_then(|ocr| ocr(bytes)) {
            (r.texto, r.conf, r.origem) = (texto, conf, "ocr");
        } else {
            r.origem = "ocr";
        }
    }
    let chave =
        regex!(r"\d{44}").find(&qr).ok().flatten().map_or_else(|| acha_chave(&r.texto), |m| m.as_str().to_owned());
    let valida = chave_valida(&chave);
    r.tipo = tipo_por_texto(&r.texto, if valida { &chave } else { "" }).into();
    if r.tipo == "NFC-e"
        && matches!(r.origem, "qr" | "pdf")
        && let Some(n) = ler_cupom(bytes, pdf, ctx)
    {
        if com_total(&n) {
            let numero = num_da_chave(n.chave.as_deref().unwrap_or(""));
            r.d = Documento { numero: Some(numero), ..n };
            return fechar(r);
        }
        r.d = n; // achou a chave, mas a SEFAZ não respondeu: o resto vem do texto, se houver
    }
    let mut do_texto = dados_do_texto(&r.tipo, &r.texto, ctx.hoje);
    if r.origem == "pdf" {
        let itens = match r.tipo.as_str() {
            "NF-e" => itens_danfe(bytes, &r.texto),
            "Fatura" => itens_fatura(bytes, do_texto.total.unwrap_or_default()),
            _ => Vec::new(),
        };
        if !itens.is_empty() {
            do_texto.itens = itens;
        }
    }
    r.d = sobrepor(do_texto, std::mem::take(&mut r.d));
    if valida {
        if !cheio(r.d.cnpj.as_ref()) {
            r.d.cnpj = Some(chave[6..20].to_owned());
        }
        if !cheio(r.d.numero.as_ref()) {
            r.d.numero = Some(num_da_chave(&chave));
        }
        r.d.chave = Some(chave);
    }
    fechar(r)
}

/// "Pouco texto" do original: menos de 120 letras e números (sinal de PDF escaneado).
#[must_use]
pub fn pouco_texto(t: &str) -> bool {
    sem_acento(t).chars().filter(|c| !c.is_whitespace()).count() < 120
}

#[cfg(test)]
mod testes {
    use super::*;

    const URL: &str =
        "https://www.nfce.fazenda.sp.gov.br/qrcode?p=35261211222333000181650010000008911000012346|2|1|1|abc";

    fn png(texto: &str) -> Vec<u8> {
        let img = qrcode::QrCode::new(texto).expect("qr").render::<image::Luma<u8>>().module_dimensions(6, 6).build();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).expect("png");
        out.into_inner()
    }

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 15).expect("data")
    }

    #[test]
    fn foto_do_qr_consulta_a_sefaz() {
        let html =
            std::fs::read_to_string(format!("{}/../../fixtures/entrada/nfce-sp.html", env!("CARGO_MANIFEST_DIR")))
                .expect("html");
        let pagina = parse_nfce_html(&html).expect("página");
        let buscar = |u: &str| if u == URL { Ok(html.clone()) } else { Err(ErroSefaz::NaoEhSefaz) };
        let ctx = Contexto { hoje: hoje(), ocr: None, paginas: None, buscar: &buscar };
        let r = ler_documento("cupom.png", "image/png", &png(URL), &ctx);
        assert_eq!((r.origem, r.tipo.as_str()), ("qr", "NFC-e"));
        assert_eq!(r.d.chave.as_deref(), Some("35261211222333000181650010000008911000012346"));
        assert_eq!(r.d.total, pagina.total);
        assert_eq!(r.d.itens, pagina.itens);
        assert_eq!(r.d.url.as_deref(), Some(URL));
        assert_eq!(r.d.numero.as_deref(), Some("891"));
    }

    #[test]
    fn sefaz_fora_do_ar_deixa_conferir() {
        let buscar = |_: &str| Err(ErroSefaz::Status(503));
        let ctx = Contexto { hoje: hoje(), ocr: None, paginas: None, buscar: &buscar };
        let r = ler_documento("cupom.png", "image/png", &png(URL), &ctx);
        assert_eq!(r.d.cnpj.as_deref(), Some("11222333000181"));
        assert!(r.duvidas.contains(&"total"), "{:?}", r.duvidas);
    }

    #[test]
    fn foto_sem_qr_vai_para_o_ocr() {
        let ocr = |_: &[u8]| Some(("RECIBO\nRecebi de Fulano a importância de R$ 120,00\n10/12/2026".to_owned(), 80));
        let buscar = |_: &str| Err(ErroSefaz::NaoEhSefaz);
        let ctx = Contexto { hoje: hoje(), ocr: Some(&ocr), paginas: None, buscar: &buscar };
        let r = ler_documento("foto.jpg", "image/jpeg", &png("sem chave"), &ctx);
        assert_eq!((r.origem, r.tipo.as_str(), r.conf), ("ocr", "Recibo", 80));
        assert_eq!(r.d.total, Some(Centavos(12000)));
        assert!(r.duvidas.contains(&"total") && r.duvidas.contains(&"data"));
        assert!(!r.previa.is_empty(), "a foto vira a prévia");
    }

    #[test]
    fn pdf_escaneado_desenha_as_paginas_e_passa_o_ocr() {
        let ocr = |_: &[u8]| {
            Some((
                "RECIBO\nRecebi de Fulano a importância de R$ 120,00\n10/12/2026\nJose da Silva - CPF 529.982.247-25"
                    .to_owned(),
                70,
            ))
        };
        let paginas = |_: &[u8], n: usize| {
            assert_eq!(n, 3, "escaneado: até 3 páginas");
            vec![png("pagina 1")]
        };
        let buscar = |_: &str| Err(ErroSefaz::NaoEhSefaz);
        let ctx = Contexto { hoje: hoje(), ocr: Some(&ocr), paginas: Some(&paginas), buscar: &buscar };
        let r = ler_documento("recibo.pdf", "application/pdf", b"%PDF-1.4 sem texto", &ctx);
        assert_eq!((r.origem, r.tipo.as_str(), r.conf), ("ocr", "Recibo", 70));
        assert_eq!(r.d.total, Some(Centavos(12000)));
        assert!(!r.previa.is_empty(), "a 1ª página vira a prévia");
        assert_eq!(r.d.loja.as_deref(), Some("Jose da Silva"), "sem o traço antes do CPF");
    }
}
