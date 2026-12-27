//! Aparência do notebook (o `aplicarVisual` do original): temas prontos, claro/escuro/automático, cor de destaque e do
//! menu, as 24 fontes, tamanho da letra, espaço entre linhas, alto contraste, menos animações e zoom. `visual()` é
//! pura (testada sem janela); `aplicar()` copia o resultado para o global `Tema` do Slint.

use fc_core::entidades::Extras;
use serde_json::Value;
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use crate::estado::Estado;
use crate::{Amostra, Aparencia, Palette, Principal, TemaPronto, servicos};

/// Tema pronto: `[id, nome, tema, destaque, corMenu]` (o `TEMAS` do original).
pub const TEMAS: [[&str; 5]; 20] = [
    ["ameixa", "Ameixa", "escuro", "#c084fc", "#1f1030"],
    ["areia", "Areia e oliva", "claro", "#65772d", "#3f4a1c"],
    ["corporativo", "Azul corporativo", "claro", "#1d4ed8", "#0b1f44"],
    ["cafe", "Café com leite", "claro", "#8b5e34", "#3e2723"],
    ["ceu", "Céu claro", "claro", "#0ea5e9", "#075985"],
    ["neutro", "Cinza neutro", "claro", "#475569", "#1f2937"],
    ["cobre", "Cobre escuro", "escuro", "#fb923c", "#231308"],
    ["floresta-noite", "Floresta à noite", "escuro", "#22c55e", "#0a1f14"],
    ["grafite", "Grafite e âmbar", "escuro", "#f59e0b", "#18181b"],
    ["lavanda", "Lavanda", "claro", "#7c3aed", "#3b2a63"],
    ["menta", "Menta", "claro", "#0d9488", "#134e4a"],
    ["noite", "Noite azul", "escuro", "#3b82f6", "#0f172a"],
    ["oceano", "Oceano", "claro", "#0284c7", "#0c4a6e"],
    ["petroleo", "Petróleo", "escuro", "#2dd4bf", "#06262b"],
    ["oled", "Preto total (OLED)", "escuro", "#34d399", "#000000"],
    ["rosa", "Rosa chá", "claro", "#db2777", "#831843"],
    ["terracota", "Terracota", "claro", "#c2410c", "#7c2d12"],
    ["floresta", "Verde floresta", "claro", "#16a34a", "#14532d"],
    ["vinho-noite", "Vinho à noite", "escuro", "#fb7185", "#2a0a12"],
    ["vinho", "Vinho elegante", "claro", "#9f1239", "#4c0519"],
];

/// Fundo de cada tema pronto: `[id, fundo, superfície, borda, texto, apagado]` (`[data-paleta]` do CSS original).
const PALETAS: [[&str; 6]; 20] = [
    ["ameixa", "#140d1c", "#1e1529", "#352645", "#ede6f5", "#a898b8"],
    ["areia", "#f6f2e7", "#fffdf7", "#e6dfcb", "#2e321d", "#6f6c55"],
    ["cafe", "#f7f3ee", "#fffdfa", "#e6dbce", "#33231a", "#73604f"],
    ["ceu", "#f0f8fd", "#ffffff", "#d3e8f4", "#0c2d42", "#50697a"],
    ["cobre", "#15100c", "#201914", "#3a2e25", "#f1e8e1", "#ad9c8e"],
    ["corporativo", "#f1f4f9", "#ffffff", "#dbe2ec", "#0b1f44", "#5a6880"],
    ["floresta", "#eef5f0", "#ffffff", "#d5e5da", "#12301f", "#557062"],
    ["floresta-noite", "#0c1510", "#142019", "#26382d", "#e3efe7", "#93ab9c"],
    ["grafite", "#121212", "#1c1c1e", "#2e2e31", "#ececec", "#a1a1aa"],
    ["lavanda", "#f4f2fb", "#fdfcff", "#e2ddf2", "#251d3d", "#6b6485"],
    ["menta", "#edf7f5", "#ffffff", "#cfe6e1", "#10302c", "#4f6f6a"],
    ["neutro", "#f3f4f6", "#ffffff", "#dfe3e8", "#1f2937", "#5b6573"],
    ["noite", "#0b1220", "#131c2e", "#22304a", "#e5ecf6", "#94a3b8"],
    ["oceano", "#ecf3fa", "#ffffff", "#d3e2f0", "#0f2a44", "#536b82"],
    ["oled", "#000000", "#0a0a0a", "#1f1f1f", "#f2f2f2", "#9a9a9a"],
    ["petroleo", "#0a1719", "#112326", "#22393d", "#e1eff0", "#8fa9ac"],
    ["rosa", "#fbf1f5", "#ffffff", "#f0d9e3", "#3d1226", "#7d5567"],
    ["terracota", "#f9f2ec", "#fffdfb", "#ecdccd", "#3b2013", "#7a5d4c"],
    ["vinho", "#f7f1ee", "#fffcfa", "#e9dcd5", "#3b1f24", "#7c5c62"],
    ["vinho-noite", "#170d10", "#221418", "#3d262c", "#f3e6e9", "#b3979d"],
];
const CLARO: [&str; 5] = ["#f4f6f8", "#ffffff", "#e2e7ec", "#0f2a3a", "#5f7180"];
const ESCURO: [&str; 5] = ["#0d1820", "#15232d", "#24363f", "#e6eef3", "#93a5b3"];

/// `[nome no app, família dentro do .ttf, cópia só com maiúsculas (tools/gerar-maiusculas.py)]`: nas fontes variáveis o nome da família vem com a instância padrão
/// ("Montserrat Thin"), mas o Slint aplica o peso pedido.
pub const FONTES: [[&str; 3]; 24] = [
    ["Cinzel", "Cinzel", "Caixa Alta 01"],
    ["Comfortaa", "Comfortaa", "Caixa Alta 02"],
    ["Cormorant Garamond", "Cormorant Garamond Light", "Caixa Alta 03"],
    ["DM Sans", "DM Sans 9pt", "Caixa Alta 04"],
    ["EB Garamond", "EB Garamond", "Caixa Alta 05"],
    ["Figtree", "Figtree Light", "Caixa Alta 06"],
    ["Inter", "Inter", "Caixa Alta 07"],
    ["Josefin Sans", "Josefin Sans Thin", "Caixa Alta 08"],
    ["Jost", "Jost", "Caixa Alta 09"],
    ["Lexend", "Lexend", "Caixa Alta 10"],
    ["Lora", "Lora", "Caixa Alta 11"],
    ["Manrope", "Manrope ExtraLight", "Caixa Alta 12"],
    ["Montserrat", "Montserrat Thin", "Caixa Alta 13"],
    ["Nunito Sans", "Nunito Sans 12pt ExtraLight 12pt", "Caixa Alta 14"],
    ["Outfit", "Outfit Thin", "Caixa Alta 15"],
    ["Playfair Display", "Playfair Display", "Caixa Alta 16"],
    ["Plus Jakarta Sans", "Plus Jakarta Sans", "Caixa Alta 17"],
    ["Quicksand", "Quicksand Light", "Caixa Alta 18"],
    ["Raleway", "Raleway Thin", "Caixa Alta 19"],
    ["Red Hat Display", "Red Hat Display", "Caixa Alta 20"],
    ["Rubik", "Rubik Light", "Caixa Alta 21"],
    ["Sora", "Sora", "Caixa Alta 22"],
    ["Urbanist", "Urbanist", "Caixa Alta 23"],
    ["Work Sans", "Work Sans", "Caixa Alta 24"],
];
/// A fonte padrão em `FONTES`.
const INTER: usize = 6;
/// Tamanhos da letra no notebook (`tamPc`), padrão 12.
pub const TAMANHOS: [u32; 6] = [10, 11, 12, 13, 14, 16];
pub const DENSIDADES: [[&str; 2]; 3] = [
    ["compacto", "Compacto — cabe mais na tela"],
    ["normal", "Normal"],
    ["confortavel", "Confortável — mais fácil de ler"],
];
pub const ZOOMS: [u32; 4] = [90, 100, 110, 125];
/// Cores dos botões e da barra (`CORES` e `CORES_MENU` do original).
pub const CORES: [&str; 10] =
    ["#16a34a", "#0d9488", "#0284c7", "#4f46e5", "#9333ea", "#db2777", "#dc2626", "#ea580c", "#ca8a04", "#0d4159"];
pub const CORES_MENU: [&str; 12] = [
    "#0d4159", "#111827", "#1e293b", "#14532d", "#134e4a", "#312e81", "#4c1d95", "#831843", "#7f1d1d", "#f8fafc",
    "#e2e8f0", "#fef3c7",
];

/// Cores em `0xRRGGBB` e medidas em px lógicos.
#[derive(Debug, Clone, PartialEq)]
pub struct Visual {
    pub escuro: bool,
    pub fundo: u32,
    pub superficie: u32,
    pub borda: u32,
    pub texto: u32,
    pub apagado: u32,
    pub destaque: u32,
    pub sobre_destaque: u32,
    pub menu_fundo: u32,
    pub menu_texto: u32,
    pub fonte: &'static str,
    pub tamanho: f32,
    /// Espaço em cima e embaixo de cada linha das tabelas (3, 6 ou 11 px, como no CSS original).
    pub linha: f32,
    pub menos_anim: bool,
    pub dicas: bool,
}

pub fn hex(s: &str) -> Option<u32> {
    let s = s.strip_prefix('#')?;
    match s.len() {
        6 => u32::from_str_radix(s, 16).ok(),
        3 => u32::from_str_radix(s, 16).ok().map(|v| {
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            ((r * 0x11) << 16) | ((g * 0x11) << 8) | (b * 0x11)
        }),
        _ => None,
    }
}

fn canais(c: u32) -> [f32; 3] {
    let [_, r, g, b] = c.to_be_bytes();
    [r, g, b].map(f32::from)
}

/// `corTexto` do original: preto ou branco, o que tiver mais contraste sobre `c`.
#[must_use]
pub fn cor_texto(cor: u32) -> u32 {
    let lin = canais(cor).map(|v| {
        let v = v / 255.0;
        if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let lum = 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
    if 1.05 / (lum + 0.05) >= (lum + 0.05) / 0.05 { 0xff_ffff } else { 0x0b_0b0b }
}

/// `color-mix(in srgb, a p%, b)`.
fn misturar(a: u32, b: u32, p: f32) -> u32 {
    let (a, b) = (canais(a), canais(b));
    let c: [u32; 3] = std::array::from_fn(|i| {
        let v = (a[i] * p + b[i] * (1.0 - p)).round().clamp(0.0, 255.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "já limitado a 0..=255")]
        let v = v as u32;
        v
    });
    c[0] << 16 | c[1] << 8 | c[2]
}

fn texto<'a>(x: &'a Extras, chave: &str) -> Option<&'a str> {
    x.get(chave).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn ligado(x: &Extras, chave: &str) -> bool {
    x.get(chave).and_then(Value::as_bool).unwrap_or(false)
}

fn numero(x: &Extras, chave: &str) -> Option<f64> {
    x.get(chave).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
}

/// Aparência a partir do `cfg` (chaves em `extras`), como o `aplicarVisual` do notebook.
#[must_use]
pub fn visual(x: &Extras, escuro_sistema: bool) -> Visual {
    let paleta = texto(x, "paleta").and_then(|p| PALETAS.iter().find(|q| q[0] == p));
    let escuro = match paleta {
        Some(p) => TEMAS.iter().any(|t| t[0] == p[0] && t[2] == "escuro"),
        None => match texto(x, "tema") {
            Some("escuro") => true,
            Some("claro") => false,
            _ => escuro_sistema,
        },
    };
    let base: [&str; 5] = paleta.map_or(if escuro { ESCURO } else { CLARO }, |p| [p[1], p[2], p[3], p[4], p[5]]);
    let [fundo, superficie, mut borda, texto_, mut apagado] = base.map(|c| hex(c).unwrap_or(0));
    if x.get("contraste").and_then(Value::as_bool).unwrap_or(false) {
        borda = misturar(texto_, superficie, 0.45);
        apagado = misturar(texto_, fundo, 0.82);
    }
    let destaque = texto(x, "destaque").and_then(hex).unwrap_or(0x16_a34a);
    let menu_fundo = texto(x, "corMenu").and_then(hex).unwrap_or(0x0d_4159);
    let nome_fonte = texto(x, "fonte")
        .map_or("Inter", |f| if f == "Manrope" && x.get("visualFinal").is_none() { "Inter" } else { f });
    let maiusculas = ligado(x, "maiusculas");
    let fonte = FONTES.iter().find(|f| f[0] == nome_fonte).unwrap_or(&FONTES[INTER])[1 + usize::from(maiusculas)];
    let tam = numero(x, "tamPc").filter(|t| (8.0..=24.0).contains(t)).unwrap_or(12.0);
    let zoom = numero(x, "zoom").filter(|z| (50.0..=200.0).contains(z)).unwrap_or(100.0);
    #[allow(clippy::cast_possible_truncation, reason = "tamanho de letra pequeno")]
    let tamanho = (tam * zoom / 100.0) as f32;
    let linha = match texto(x, "densidade") {
        Some("compacto") => 3.0,
        Some("confortavel") => 11.0,
        _ => 6.0,
    };
    Visual {
        escuro,
        fundo,
        superficie,
        borda,
        texto: texto_,
        apagado,
        destaque,
        sobre_destaque: cor_texto(destaque),
        menu_fundo,
        menu_texto: cor_texto(menu_fundo),
        fonte,
        tamanho,
        linha,
        menos_anim: x.get("menosAnim").and_then(Value::as_bool).unwrap_or(false),
        dicas: x.get("dicas").and_then(Value::as_bool).unwrap_or(true),
    }
}

/// Aplica um tema pronto (como o clique na carta do tema): tema, destaque, menu e paleta de fundo.
pub fn escolher_tema(x: &mut Extras, id: &str) -> Option<&'static str> {
    let t = TEMAS.iter().find(|t| t[0] == id)?;
    for (k, v) in [("tema", t[2]), ("destaque", t[3]), ("corMenu", t[4]), ("paleta", t[0])] {
        x.insert(k.into(), v.into());
    }
    Some(t[1])
}

/// "Restaurar aparência padrão" (`btPadraoVisual`): tema, cores, fonte e tamanho; o resto do Conforto fica.
pub fn padrao(x: &mut Extras) {
    for (k, v) in
        [("tema", "auto"), ("destaque", "#16a34a"), ("corMenu", "#0d4159"), ("corIcone", ""), ("fonte", "Inter")]
    {
        x.insert(k.into(), v.into());
    }
    x.insert("tamPc".into(), 12.into());
    x.remove("paleta");
}

/// `escolher` do painel: a posição numa lista fixa vira o valor do `cfg`.
pub fn escolher(x: &mut Extras, chave: &str, i: usize) -> bool {
    let valor = match chave {
        "fonte" => FONTES.get(i).map(|f| f[0].to_owned()),
        "tamPc" => TAMANHOS.get(i).map(ToString::to_string),
        "densidade" => DENSIDADES.get(i).map(|d| d[0].to_owned()),
        "zoom" => ZOOMS.get(i).map(ToString::to_string),
        _ => None,
    };
    valor.is_some_and(|v| mudar(x, chave, &v))
}

/// Muda uma opção da aparência. Trocar claro/escuro à mão sai do tema pronto, como no original.
pub fn mudar(x: &mut Extras, chave: &str, valor: &str) -> bool {
    let v: Value = match chave {
        "tema" if ["auto", "claro", "escuro"].contains(&valor) => {
            x.remove("paleta");
            valor.into()
        }
        "fonte" if FONTES.iter().any(|f| f[0] == valor) => {
            x.insert("visualFinal".into(), 1.into());
            valor.into()
        }
        "densidade" if DENSIDADES.iter().any(|d| d[0] == valor) => valor.into(),
        "destaque" if CORES.contains(&valor) => valor.into(),
        "corMenu" if CORES_MENU.contains(&valor) => valor.into(),
        "tamPc" | "zoom" => match valor.parse::<u32>() {
            Ok(n) if (chave == "tamPc" && TAMANHOS.contains(&n)) || (chave == "zoom" && ZOOMS.contains(&n)) => n.into(),
            _ => return false,
        },
        "contraste" | "menosAnim" | "dicas" | "maiusculas" => (valor == "true").into(),
        _ => return false,
    };
    x.insert(chave.into(), v);
    true
}

fn cor(c: u32) -> Color {
    let [_, r, g, b] = c.to_be_bytes();
    Color::from_rgb_u8(r, g, b)
}

/// Tema do Windows para "Automático" (`AppsUseLightTheme` = 0 é escuro).
#[cfg(windows)]
fn escuro_sistema() -> bool {
    windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_u32("AppsUseLightTheme"))
        .is_ok_and(|claro| claro == 0)
}

#[cfg(not(windows))]
fn escuro_sistema() -> bool {
    false
}

fn indice<T>(lista: &[T], achou: impl Fn(&T) -> bool, padrao: i32) -> i32 {
    lista.iter().position(achou).and_then(|i| i32::try_from(i).ok()).unwrap_or(padrao)
}

/// O que se vê antes de entrar (acesso e cadeado): fixo, em claro e Jost, seja qual for o tema do perfil ou do Windows.
fn na_fase(fase: &str, x: &Extras, escuro_sistema: bool) -> Visual {
    if fase == "app" {
        return visual(x, escuro_sistema);
    }
    Visual { fonte: "Jost", tamanho: 14.0, ..visual(&Extras::new(), false) }
}

/// Copia a aparência para a janela: a do perfil aberto ou, antes de entrar, a fixa. Chamar depois de mudar a fase.
pub fn atualizar(ui: &Principal, x: &Extras) {
    let escuro = escuro_sistema();
    aplicar(ui, &na_fase(&ui.global::<crate::Ac>().get_fase(), x, escuro));
    let v = visual(x, escuro);
    let a = ui.global::<Aparencia>();
    a.set_tema_atual(texto(x, "paleta").unwrap_or("").into());
    a.set_modo(texto(x, "tema").unwrap_or("auto").into());
    a.set_destaque_atual(texto(x, "destaque").unwrap_or("#16a34a").into());
    a.set_menu_atual(texto(x, "corMenu").unwrap_or("#0d4159").into());
    let fonte = texto(x, "fonte").unwrap_or("Inter");
    a.set_fonte_atual(indice(&FONTES, |f| f[1..].contains(&v.fonte) || f[0] == fonte, 0));
    let tam = numero(x, "tamPc").unwrap_or(12.0);
    a.set_tamanho_atual(indice(&TAMANHOS, |t| (f64::from(*t) - tam).abs() < 0.5, 2));
    a.set_densidade_atual(indice(&DENSIDADES, |d| Some(d[0]) == texto(x, "densidade"), 1));
    let zoom = numero(x, "zoom").unwrap_or(100.0);
    a.set_zoom_atual(indice(&ZOOMS, |z| (f64::from(*z) - zoom).abs() < 0.5, 1));
    a.set_contraste(x.get("contraste").and_then(Value::as_bool).unwrap_or(false));
    a.set_menos_anim(v.menos_anim);
    a.set_maiusculas(ligado(x, "maiusculas"));
    a.set_dicas(v.dicas);
}

fn aplicar(ui: &Principal, v: &Visual) {
    use slint::language::ColorScheme;
    ui.global::<Palette>().set_color_scheme(if v.escuro { ColorScheme::Dark } else { ColorScheme::Light });
    let t = ui.global::<crate::Tema>();
    t.set_fundo(cor(v.fundo));
    t.set_superficie(cor(v.superficie));
    t.set_borda(cor(v.borda));
    t.set_texto(cor(v.texto));
    t.set_apagado(cor(v.apagado));
    t.set_destaque(cor(v.destaque));
    t.set_sobre_destaque(cor(v.sobre_destaque));
    t.set_menu_fundo(cor(v.menu_fundo));
    t.set_menu_texto(cor(v.menu_texto));
    t.set_escuro(v.escuro);
    t.set_fonte(v.fonte.into());
    t.set_fonte_caixa(FONTES.iter().find(|f| f[1..].contains(&v.fonte)).unwrap_or(&FONTES[INTER])[2].into());
    t.set_tamanho(v.tamanho);
    // metade do original (pedido do André: textos mais juntos)
    t.set_linha(v.linha / 2.0);
    t.set_menos_anim(v.menos_anim);
    t.set_dicas(v.dicas);
}

fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Listas fixas do painel de aparência e as respostas aos cliques.
pub fn ligar(ui: &Principal, estado: &Estado) {
    let a = ui.global::<Aparencia>();
    a.set_temas(modelo(
        TEMAS
            .iter()
            .map(|t| {
                let p = PALETAS.iter().find(|p| p[0] == t[0]).expect("toda paleta tem tema");
                let c = |s: &str| cor(hex(s).unwrap_or(0));
                TemaPronto {
                    id: t[0].into(),
                    nome: t[1].into(),
                    destaque: c(t[3]),
                    menu: c(t[4]),
                    superficie: c(p[2]),
                    fundo: c(p[1]),
                }
            })
            .collect(),
    ));
    a.set_fontes(modelo(FONTES.iter().map(|f| SharedString::from(f[0])).collect()));
    let rotulo_tam = |t: u32| match t {
        10 => "10 — compacto".to_owned(),
        12 => "12 — padrão".to_owned(),
        14 => "14 — grande".to_owned(),
        16 => "16 — bem grande".to_owned(),
        t => t.to_string(),
    };
    a.set_tamanhos(modelo(TAMANHOS.iter().map(|t| SharedString::from(rotulo_tam(*t))).collect()));
    a.set_densidades(modelo(DENSIDADES.iter().map(|d| SharedString::from(d[1])).collect()));
    let amostras = |lista: &[&str]| {
        modelo(lista.iter().map(|h| Amostra { hex: (*h).into(), cor: cor(hex(h).unwrap_or(0)) }).collect())
    };
    a.set_cores(amostras(&CORES));
    a.set_cores_menu(amostras(&CORES_MENU));
    a.set_zooms(modelo(
        ZOOMS
            .iter()
            .map(|z| SharedString::from(if *z == 100 { "100% — padrão".into() } else { format!("{z}%") }))
            .collect(),
    ));

    let (fraca, est) = (ui.as_weak(), estado.clone());
    a.on_escolher_tema(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(nome) = escolher_tema(&mut e.dados.cfg.extras, &id) else { return };
        gravar(&ui, &mut e);
        servicos::avisar(&ui, &format!("🎨 Tema: {nome}"));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    a.on_mudar(move |chave, valor| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if mudar(&mut e.dados.cfg.extras, &chave, &valor) {
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    a.on_escolher(move |chave, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if usize::try_from(i).is_ok_and(|i| escolher(&mut e.dados.cfg.extras, &chave, i)) {
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    a.on_padrao(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        padrao(&mut e.dados.cfg.extras);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "🎨 Aparência padrão restaurada");
    });
}

fn gravar(ui: &Principal, e: &mut crate::estado::AppEstado) {
    e.mexeu();
    servicos::sem_volta(ui);
    servicos::salvou(ui, e.salvar().err().as_ref());
    atualizar(ui, &e.dados.cfg.extras);
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    fn cfg(v: &Value) -> Extras {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn padrao_e_temas_prontos() {
        let v = visual(&cfg(&json!({"tema": "auto"})), false);
        assert_eq!((v.escuro, v.fundo, v.destaque, v.menu_fundo), (false, 0xf4_f6f8, 0x16_a34a, 0x0d_4159));
        assert_eq!((v.fonte, v.tamanho, v.linha), ("Inter", 12.0, 6.0));
        assert!(visual(&cfg(&json!({"tema": "auto"})), true).escuro, "automático segue o Windows");
        assert_eq!(v.menu_texto, 0xff_ffff, "texto branco sobre o menu escuro");

        let mut x = cfg(&json!({"tema": "claro"}));
        assert_eq!(escolher_tema(&mut x, "grafite"), Some("Grafite e âmbar"));
        let g = visual(&x, false);
        assert!(g.escuro && g.fundo == 0x12_1212 && g.destaque == 0xf5_9e0b);
        assert_eq!(g.sobre_destaque, 0x0b_0b0b, "âmbar pede texto preto");
        assert!(mudar(&mut x, "tema", "claro"));
        assert!(!x.contains_key("paleta"), "trocar claro/escuro sai do tema pronto");
        assert!(!visual(&x, false).escuro);
        assert_eq!(escolher_tema(&mut x, "nao-existe"), None);
        assert!(mudar(&mut x, "destaque", "#9333ea") && !mudar(&mut x, "destaque", "#123456"));
        escolher_tema(&mut x, "vinho");
        padrao(&mut x);
        let p = visual(&x, false);
        assert!(!x.contains_key("paleta") && p.destaque == 0x16_a34a && p.fonte == "Inter");
    }

    #[test]
    fn antes_de_entrar_o_visual_e_fixo() {
        let x = cfg(&json!({"paleta": "ameixa", "destaque": "#c084fc", "fonte": "Lora", "tamPc": 16, "zoom": 125}));
        let fixo = na_fase("acesso", &Extras::new(), false);
        assert_eq!((fixo.fonte, fixo.escuro, fixo.destaque), ("Jost", false, 0x16_a34a));
        assert_eq!(na_fase("cadeado", &x, true), fixo, "nem o tema do perfil nem o do Windows mudam");
        assert_eq!(na_fase("app", &x, true), visual(&x, true), "dentro do app vale o tema escolhido");
    }

    #[test]
    fn maiusculas_trocam_so_a_fonte() {
        let mut x = cfg(&json!({"fonte": "Lora"}));
        let normal = visual(&x, false);
        assert!(mudar(&mut x, "maiusculas", "true"));
        assert_eq!(visual(&x, false), Visual { fonte: "Caixa Alta 11", ..normal });
        // cada fonte aponta para a própria cópia: o arquivo existe e tem aquele nome de família dentro
        for f in FONTES {
            let arq = f[0].to_lowercase().replace(' ', "-");
            let b = std::fs::read(format!("{}/fonts/maiusculas/{arq}.ttf", env!("CARGO_MANIFEST_DIR"))).expect(&arq);
            let nome: Vec<u8> = f[2].encode_utf16().flat_map(u16::to_be_bytes).collect();
            assert!(b.windows(nome.len()).any(|w| w == nome), "{arq} não é {}", f[2]);
        }
    }

    #[test]
    fn temas_prontos_dao_para_ler() {
        let luz = |c: u32| {
            let canal = |d: u32| {
                let v = f64::from((c >> d) & 0xff) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * canal(16) + 0.7152 * canal(8) + 0.0722 * canal(0)
        };
        let contraste = |a: u32, b: u32| (luz(a).max(luz(b)) + 0.05) / (luz(a).min(luz(b)) + 0.05);
        assert_eq!(FONTES[INTER][0], "Inter");
        for t in TEMAS {
            let v = visual(&cfg(&json!({ "paleta": t[0], "destaque": t[3], "corMenu": t[4] })), false);
            assert_eq!(v.escuro, t[2] == "escuro", "{}", t[1]);
            for fundo in [v.fundo, v.superficie] {
                assert!(contraste(v.texto, fundo) >= 7.0, "{}: texto", t[1]);
                assert!(contraste(v.apagado, fundo) >= 4.5, "{}: apagado {}", t[1], contraste(v.apagado, fundo));
            }
            assert!(contraste(v.menu_texto, v.menu_fundo) >= 4.5, "{}: menu", t[1]);
            assert!(contraste(v.sobre_destaque, v.destaque) >= 3.0, "{}: botão", t[1]);
        }
    }

    #[test]
    fn fontes_tamanho_contraste_e_zoom() {
        let mut x = cfg(&json!({"fonte": "Manrope"}));
        assert_eq!(visual(&x, false).fonte, "Inter", "v1.39: Manrope antiga vira Inter");
        assert!(mudar(&mut x, "fonte", "Montserrat") && visual(&x, false).fonte == "Montserrat Thin");
        assert!(mudar(&mut x, "fonte", "Manrope"));
        assert_eq!(visual(&x, false).fonte, "Manrope ExtraLight", "Manrope escolhida de novo fica");
        assert!(!mudar(&mut x, "fonte", "Comic Sans"));
        assert!(mudar(&mut x, "tamPc", "14") && mudar(&mut x, "zoom", "125"));
        assert!(!mudar(&mut x, "tamPc", "99"));
        assert!((visual(&x, false).tamanho - 17.5).abs() < 0.01);
        assert!(escolher(&mut x, "densidade", 0) && (visual(&x, false).linha - 3.0).abs() < 0.01);
        assert!(!escolher(&mut x, "zoom", 99));
        assert!(mudar(&mut x, "dicas", "false") && !visual(&x, false).dicas);
        let normal = visual(&x, false);
        assert!(mudar(&mut x, "contraste", "true"));
        let forte = visual(&x, false);
        assert!(forte.borda != normal.borda && forte.apagado != normal.apagado);
        assert_eq!(cor_texto(0x16_a34a), 0x0b_0b0b, "como no original: preto sobre o verde padrão");
        assert_eq!(cor_texto(0x9f_1239), 0xff_ffff);
        assert_eq!(hex("#fff"), Some(0xff_ffff));
        assert_eq!(misturar(0x00_0000, 0xff_ffff, 0.5), 0x80_8080);
    }
}
