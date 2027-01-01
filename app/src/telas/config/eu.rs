//! Meu Perfil (parte 1): o mural e, pelo lápis, a edição da foto (`cfg.avatar`: um emoji ou uma foto 96×96 em
//! `data:image/jpeg;base64,…`, como o original) e dos dados pessoais (`eu[0]`; o apelido é o `cfg.nome`). A edição só
//! grava em Salvar.

use std::cell::RefCell;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Eu};
use fc_import::comum::{cnpj_valido, cpf_valido};
use fc_report::csv::Cel;
use serde_json::Value;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::telas::contas::ler_data;
use crate::telas::protegido;
use crate::{CfEu, FichaEu, LinhaFichas, Principal, arquivos, servicos};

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

thread_local! {
    /// O avatar escolhido na edição e ainda não salvo.
    static NOVO_AVATAR: RefCell<Option<String>> = const { RefCell::new(None) };
}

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

fn avatar(d: &Dados) -> &str {
    d.cfg.extras.get("avatar").and_then(Value::as_str).unwrap_or("")
}

/// `(emoji, foto)` do avatar; sem nenhum dos dois, o emoji é vazio.
fn partes(a: &str) -> (&str, Option<Image>) {
    if a.starts_with("data:") { ("", foto(a)) } else { (a, None) }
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

/// O campo como aparece na tela.
fn valor(d: &Dados, k: &str) -> String {
    match k {
        "tipo" => if pj(d) { "pj" } else { "pf" }.into(),
        "apelido" => d.cfg.extras.get("nome").and_then(Value::as_str).unwrap_or("").into(),
        "nasc" => ler_data(texto(d, "nasc")).map_or_default(|n| n.format("%d/%m/%Y").to_string()),
        "renda" => d.eu.first().and_then(|x| x.renda).map_or_default(Centavos::numero),
        _ => texto(d, k).to_owned(),
    }
}

/// Os dados com o que foi digitado; o que não mudou fica como está. `Err` com o aviso do primeiro campo errado.
fn com_campos(d: &Dados, campos: &[(&str, String)], novo_avatar: Option<String>) -> Result<Dados, String> {
    let mut novo = d.clone();
    // trocou CPF por CNPJ: o documento antigo precisa ser conferido de novo
    let trocou_tipo = campos.iter().any(|(k, v)| *k == "tipo" && *v != valor(d, k));
    for (k, v) in campos {
        if v.trim() != valor(d, k) || (trocou_tipo && *k == "doc") {
            mudar(&mut novo, k, v)?;
        }
    }
    if let Some(a) = novo_avatar.filter(|a| a != avatar(d)) {
        novo.cfg.extras.insert("avatar".into(), a.into());
    }
    Ok(novo)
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

/// Quantos quadros por linha no mural: até quatro, com as linhas parelhas.
pub(super) fn por_linha(n: usize) -> usize {
    n.div_ceil(n.div_ceil(4).max(1)).max(1)
}

/// Os dados do mural, na ordem. Sem `aberto`, os pessoais nem chegam à tela: vão só as bolinhas.
pub(super) fn fichas(d: &Dados, aberto: bool) -> Vec<FichaEu> {
    let empresa = pj(d);
    let ficha = |pf: &str, de_pj: &str, valor: String, pessoal: bool| {
        let fechada = pessoal && !aberto && !valor.is_empty();
        FichaEu {
            rotulo: if empresa { de_pj } else { pf }.into(),
            valor: if fechada { "••••••".into() } else { valor.into() },
            pessoal,
            fechada,
        }
    };
    let renda = valor(d, "renda");
    let mut l = vec![
        ficha("🪪 CPF", "🪪 CNPJ", valor(d, "doc"), true),
        ficha("🪪 RG", "🪪 Inscrição estadual", valor(d, "rg"), true),
        ficha("📅 Data de nascimento", "📅 Data de abertura", valor(d, "nasc"), true),
        ficha("👤 Apelido", "🏪 Nome fantasia", valor(d, "apelido"), false),
        ficha("🏢 Profissão / onde trabalha", "🏢 Ramo de atividade", valor(d, "profissao"), false),
        ficha(
            "💰 Renda mensal",
            "💰 Faturamento mensal",
            if renda.is_empty() { renda } else { format!("R$ {renda}") },
            true,
        ),
    ];
    if !empresa {
        l.push(ficha("👥 Estado civil", "", valor(d, "estadoCivil"), false));
    }
    l.push(ficha("👤 Tipo", "👤 Tipo", if empresa { "Empresa" } else { "Pessoa física" }.into(), false));
    l
}

/// O nome e as fichas, para "Baixar meus dados".
pub(super) fn para_pdf(d: &Dados) -> Vec<Vec<Cel>> {
    let nome = ("Nome".to_owned(), valor(d, "nomeCompleto"));
    let sem_icone = |r: &str| r.split_once(' ').map_or(r, |x| x.1).to_owned();
    let fichas = fichas(d, true).into_iter().map(|f| (sem_icone(&f.rotulo), f.valor.to_string()));
    std::iter::once(nome).chain(fichas).map(|(a, b)| vec![Cel::Txt(a), Cel::Txt(b)]).collect()
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfEu>();
    let (nome, apelido, profissao) = (valor(d, "nomeCompleto"), valor(d, "apelido"), valor(d, "profissao"));
    let titulo = [nome.as_str(), &apelido, "Seu nome"].into_iter().find(|n| !n.is_empty()).unwrap_or_default();
    // o apelido só aparece de novo se for diferente do nome
    let sub: Vec<&str> = [apelido.as_str(), &profissao].into_iter().filter(|x| !x.is_empty() && *x != titulo).collect();
    c.set_mural_sub(sub.join(" · ").into());
    c.set_mural_nome(titulo.into());
    let itens = fichas(d, protegido::aberto(e));
    c.set_fechado(itens.iter().any(|f| f.fechada));
    c.set_fichas(modelo(
        itens.chunks(por_linha(itens.len())).map(|l| LinhaFichas { itens: modelo(l.to_vec()) }).collect(),
    ));
    if c.get_editando() {
        // o que está digitado e ainda não foi salvo fica
        return;
    }
    c.set_emojis(modelo(EMOJIS.iter().map(|x| (*x).into()).collect()));
    c.set_pj(pj(d));
    c.set_nome_completo(nome.into());
    c.set_apelido(apelido.into());
    c.set_doc(valor(d, "doc").into());
    c.set_rg(valor(d, "rg").into());
    c.set_nasc(valor(d, "nasc").into());
    c.set_profissao(profissao.into());
    c.set_estados(modelo(ESTADO_CIVIL.iter().map(|x| (*x).into()).collect()));
    c.set_estado(
        ESTADO_CIVIL.iter().position(|x| *x == texto(d, "estadoCivil")).map_or(0, |i| i32::try_from(i).unwrap_or(0)),
    );
    c.set_renda(valor(d, "renda").into());
}

/// A foto do perfil no alto de todas as telas. Fora de Meu Perfil, a edição acaba.
pub fn mostrar_topo(ui: &Principal, e: &AppEstado) {
    let c = ui.global::<CfEu>();
    if e.tela != "config" || super::secao(&e.vis) != "eu" {
        parar(ui);
    }
    let (emoji, img) = partes(avatar(&e.dados));
    c.set_avatar_emoji(emoji.into());
    c.set_tem_foto(img.is_some());
    c.set_avatar_foto(img.unwrap_or_default());
}

fn parar(ui: &Principal) {
    ui.global::<CfEu>().set_editando(false);
    NOVO_AVATAR.take();
}

/// O que está nos campos da edição.
fn digitado(ui: &Principal, d: &Dados) -> Result<Dados, String> {
    let c = ui.global::<CfEu>();
    let civil = usize::try_from(c.get_estado()).ok().filter(|i| *i > 0).and_then(|i| ESTADO_CIVIL.get(i));
    let campos = [
        ("tipo", if c.get_pj() { "pj" } else { "pf" }.to_owned()),
        ("nomeCompleto", c.get_nome_completo().into()),
        ("apelido", c.get_apelido().into()),
        ("doc", c.get_doc().into()),
        ("rg", c.get_rg().into()),
        ("nasc", c.get_nasc().into()),
        ("profissao", c.get_profissao().into()),
        ("renda", c.get_renda().into()),
        ("estadoCivil", civil.copied().unwrap_or("").to_owned()),
    ];
    com_campos(d, &campos, NOVO_AVATAR.with_borrow(Clone::clone))
}

/// Se há mudanças em Meu Perfil ainda não salvas (um campo errado também é uma mudança).
pub fn pendente(ui: &Principal, d: &Dados) -> bool {
    ui.global::<CfEu>().get_editando() && digitado(ui, d).as_ref() != Ok(d)
}

/// Passaram os 5 minutos: a edição também fecha, menos quando há algo digitado e ainda não salvo.
pub fn vencer(ui: &Principal, e: &AppEstado) {
    if !pendente(ui, &e.dados) {
        parar(ui);
    }
}

/// Grava tudo e volta ao mural. `false` se algum campo está errado: a edição continua aberta.
fn salvar(ui: &Principal, est: &Estado) -> bool {
    let mut e = est.borrow_mut();
    let novo = match digitado(ui, &e.dados) {
        Ok(n) => n,
        Err(aviso) => {
            servicos::avisar(ui, &aviso);
            return false;
        }
    };
    parar(ui);
    if novo == e.dados {
        mostrar(ui, &e);
    } else {
        e.dados = novo;
        gravar(ui, &mut e);
        servicos::avisar(ui, "💾 Perfil salvo");
    }
    true
}

/// Antes de ir para outra tela com mudanças não salvas; Esc ou clicar fora continua na edição.
pub fn perguntar(ui: &Principal, est: &Estado, seguir: impl FnOnce(&Principal) + 'static) {
    let seguir = std::rc::Rc::new(RefCell::new(Some(seguir)));
    let (fraca, est, depois) = (ui.as_weak(), est.clone(), seguir.clone());
    let fraca2 = ui.as_weak();
    servicos::escolher(
        ui,
        "Há mudanças em Meu Perfil que ainda não foram salvas.",
        ("Salvar", move || {
            if let Some(ui) = fraca.upgrade()
                && salvar(&ui, &est)
                && let Some(seguir) = depois.take()
            {
                seguir(&ui);
            }
        }),
        ("Descartar", move || {
            if let Some(ui) = fraca2.upgrade()
                && let Some(seguir) = seguir.take()
            {
                parar(&ui);
                seguir(&ui);
            }
        }),
    );
}

/// O avatar que está na edição.
fn mostrar_novo(ui: &Principal, a: &str) {
    let c = ui.global::<CfEu>();
    let (emoji, img) = partes(a);
    c.set_novo_emoji(emoji.into());
    c.set_novo_tem_foto(img.is_some());
    c.set_novo_foto(img.unwrap_or_default());
}

fn escolher_avatar(ui: &Principal, a: String) {
    mostrar_novo(ui, &a);
    NOVO_AVATAR.set(Some(a));
}

fn escolher_foto(ui: &Principal) {
    // só em testes (build de depuração): FC_FOTO é a imagem escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_FOTO").ok()).flatten();
    if let Some(p) = teste {
        return usar_foto(ui, std::path::Path::new(&p));
    }
    let janela = arquivos::janela(ui, "FOTO").add_filter("Imagem", &["jpg", "jpeg", "png", "webp"]).pick_file();
    arquivos::escolher(ui, janela, |ui, f| usar_foto(ui, f.path()));
}

fn usar_foto(ui: &Principal, caminho: &std::path::Path) {
    match std::fs::read(caminho).ok().as_deref().and_then(foto_de_arquivo) {
        Some(a) => escolher_avatar(ui, a),
        None => servicos::avisar(ui, "⚠️ Não consegui abrir essa imagem."),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfEu>();
    let fraca = ui.as_weak();
    c.on_emoji(move |x| {
        if let Some(ui) = fraca.upgrade() {
            escolher_avatar(&ui, x.into());
        }
    });
    let fraca = ui.as_weak();
    c.on_escolher_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_foto(&ui);
        }
    });
    let fraca = ui.as_weak();
    c.on_sem_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_avatar(&ui, String::new());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_editar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Editar o seu perfil.", move |ui| {
            let e = est.borrow();
            mostrar(ui, &e);
            mostrar_novo(ui, avatar(&e.dados));
            ui.global::<CfEu>().set_editando(true);
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_abrir(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Mostrar os seus dados pessoais.", move |ui| mostrar(ui, &est.borrow()));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_salvar(move || {
        if let Some(ui) = fraca.upgrade() {
            salvar(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_cancelar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        parar(&ui);
        mostrar(&ui, &est.borrow());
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

        // Salvar: só o que mudou; um campo errado não grava nada; CPF não vira CNPJ
        let d = {
            let mut d = crate::acesso::dados_novos();
            mudar(&mut d, "doc", "52998224725").unwrap();
            mudar(&mut d, "nasc", "07/03/1980").unwrap();
            d
        };
        let tela = |k: &'static str| (k, valor(&d, k));
        let iguais =
            ["tipo", "nomeCompleto", "apelido", "doc", "rg", "nasc", "profissao", "renda", "estadoCivil"].map(tela);
        assert_eq!(com_campos(&d, &iguais, Some(avatar(&d).to_owned())).unwrap(), d, "sem mudar nada, nada muda");
        let com = |k: &'static str, v: &str| com_campos(&d, &[("rg", "123".to_owned()), (k, v.to_owned())], None);
        assert_eq!(valor(&com("renda", "2.047,00").unwrap(), "rg"), "123");
        assert!(com("nasc", "31/02/1980").is_err());
        assert!(com_campos(&d, &[("tipo", "pj".to_owned()), tela("doc")], None).is_err());
        assert_eq!((por_linha(4), por_linha(5), por_linha(7), por_linha(8), por_linha(0)), (4, 3, 4, 4, 1));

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
