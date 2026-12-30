//! Ícones de traço no lugar dos emojis (o `iconizar` do original no notebook): a janela pergunta por aqui qual
//! ícone tem cada emoji e separa o emoji do começo de um texto. Os dados vêm de `icones_dados.rs` (gerado).

use slint::{Color, ComponentHandle, SharedString};

use crate::icones_dados::{CAMINHOS, MAPA, PONTOS};
use crate::{Icones, Principal};

/// Os desenhos de categorias, fontes e aplicações: casa, comida, transporte, saúde, família, lazer, natureza, trabalho,
/// dinheiro e outros.
pub const PARA_ESCOLHER: [&str; 142] = [
    "🏠", "🏢", "🛋️", "🛏️", "🪑", "🧊", "🚿", "🛁", "🔑", "🔌", "💡", "💧", "🔥", "❄️", "💨", "🧹", "🧺", "🧴", "🛠️",
    "🔨", "🪴", "🍽️", "🛒", "🥖", "🍕", "🥪", "🥩", "🍎", "🥕", "🍰", "🍦", "☕", "🍺", "🍷", "🚗", "🚕", "🏍️", "🚲",
    "🚌", "🚆", "🚚", "✈️", "🚢", "⛽", "🛣️", "🧳", "🗺️", "⛺", "🏔️", "🏖️", "🏥", "🩺", "💊", "💉", "🦷", "❤️", "🏋️",
    "🏊", "🧪", "👤", "👥", "👶", "🧸", "🐶", "🐱", "🐾", "🐟", "💄", "✂️", "👕", "👓", "⌚", "💎", "👑", "🎬", "📺",
    "🎮", "🎲", "🧩", "🎵", "🎧", "🎤", "🎸", "🎨", "⚽", "🎫", "🎉", "🎁", "🎄", "📷", "📖", "📰", "🌳", "🌸", "🌿",
    "☀️", "🌙", "🌧️", "💼", "🏭", "🎓", "📚", "💻", "📱", "☎️", "📶", "🖨️", "🔋", "📣", "✉️", "📦", "🤝", "🚀", "🎯",
    "🏆", "⭐", "💰", "💳", "💵", "🪙", "🐷", "🏦", "📈", "📊", "🧾", "⚖️", "🛡️", "💯", "🧮", "🏷️", "🛍️", "🏪", "⛪",
    "🙏", "🌐", "🔒", "🔔", "📌", "📅", "♻️", "⚙️", "⚡",
];

const FE0F: char = '\u{fe0f}';
const ZWJ: char = '\u{200d}';

fn sem_fe0f(e: &str) -> &str {
    e.trim_end_matches(FE0F)
}

/// Nome do ícone do emoji ("" se não tem).
#[must_use]
pub fn nome(e: &str) -> &'static str {
    let e = sem_fe0f(e);
    MAPA.iter().find(|(k, _)| *k == e).map_or("", |(_, n)| n)
}

/// O desenho em SVG, na `cor` ("" se não tem): para os PDFs.
#[must_use]
pub fn svg(e: &str, cor: &str) -> String {
    let n = nome(e);
    let Some((_, traco, fundo)) = CAMINHOS.iter().find(|c| c.0 == n) else { return String::new() };
    let fundo = if fundo.is_empty() {
        String::new()
    } else {
        format!(r#"<path d="{fundo}" fill="{cor}" fill-opacity="0.22"/>"#)
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{fundo}<path d="{traco}" fill="none" stroke="{cor}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    )
}

/// Cor da bolinha (🔴 🟠 🟡 🟢).
#[must_use]
pub fn ponto(e: &str) -> Option<Color> {
    let hex = PONTOS.iter().find(|(k, _)| *k == sem_fe0f(e))?.1;
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some(Color::from_argb_encoded(0xff00_0000 | v))
}

/// Tamanho em bytes do emoji com ícone (ou bolinha) no começo de `t`, contando o U+FE0F; 0 se não tem.
fn tamanho(t: &str) -> usize {
    // quase todo texto começa com letra ou número: não percorre o mapa
    if t.is_empty() || t.starts_with(|c: char| (c as u32) < 0x2000) {
        return 0;
    }
    let k = MAPA.iter().chain(PONTOS).map(|(k, _)| *k).find(|k| t.starts_with(k)).map_or(0, str::len);
    // "👨‍💻", "🧑‍💼": um emoji composto não se parte
    if k == 0 || t[k..].trim_start_matches(FE0F).starts_with(ZWJ) {
        return 0;
    }
    k + if t[k..].starts_with(FE0F) { FE0F.len_utf8() } else { 0 }
}

/// (emoji do começo que tem ícone ou é bolinha, resto do texto sem os outros emojis que têm ícone).
#[must_use]
pub fn separar(t: &str) -> (&str, String) {
    let n = tamanho(t);
    let (emoji, resto) = t.split_at(n);
    // só o espaço depois do emoji sai; o recuo de um texto sem emoji fica
    let mut resto = if n == 0 { resto } else { resto.trim_start_matches(' ') };
    let mut limpo = String::with_capacity(resto.len());
    while let Some(c) = resto.chars().next() {
        let n = if limpo.ends_with(ZWJ) { 0 } else { tamanho(resto) };
        if n == 0 {
            limpo.push(c);
            resto = &resto[c.len_utf8()..];
        } else {
            resto = resto[n..].strip_prefix(' ').unwrap_or(&resto[n..]);
        }
    }
    if limpo.len() < t.len() - n && limpo.ends_with(' ') {
        limpo.truncate(limpo.trim_end_matches(' ').len());
    }
    (emoji, limpo)
}

/// O caminho SVG (24×24) do traço ou do fundo do ícone.
#[must_use]
pub fn caminho(n: &str, fundo: bool) -> &'static str {
    CAMINHOS.iter().find(|(k, _, _)| *k == n).map_or("", |(_, t, f)| if fundo { f } else { t })
}

/// Troca todo valor em reais de um texto por "R$ •••".
fn ocultar(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    let mut resto = t;
    while let Some(i) = resto.find("R$") {
        let (antes, depois) = resto.split_at(i + 2);
        s.push_str(antes);
        let numero =
            depois.trim_start().trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'));
        let tirado = &depois[..depois.len() - numero.len()];
        if tirado.contains(|c: char| c.is_ascii_digit()) {
            s.push_str(" •••");
            // a vírgula ou o ponto do fim é da frase, não do número
            let fim = tirado.trim_end_matches([',', '.']).len();
            s.push_str(&tirado[fim..]);
        } else {
            s.push_str(tirado);
        }
        resto = numero;
    }
    s + resto
}

/// O símbolo e o número de um valor sozinho ("-R$ 15,00" → "R$" e "-15,00"; o "+" também passa para o número); outro texto não se parte.
fn partir_valor(t: &str) -> Option<(&'static str, String)> {
    let t = t.trim();
    let (sinal, resto) = t.split_at(usize::from(t.starts_with(['-', '+'])));
    let moeda = ["R$", "US$"].into_iter().find(|m| resto.starts_with(m))?;
    let numero = resto[moeda.len()..].trim();
    let valor = !numero.is_empty() && numero.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '•'));
    valor.then(|| (moeda, format!("{sinal}{numero}")))
}

pub fn ligar(ui: &Principal) {
    let ic = ui.global::<Icones>();
    ic.on_nome(|e| nome(&e).into());
    ic.on_traco(|n| caminho(&n, false).into());
    ic.on_fundo(|n| caminho(&n, true).into());
    ic.on_ponto(|e| ponto(&e).unwrap_or_default());
    ic.on_inicio(|t| SharedString::from(separar(&t).0));
    ic.on_moeda(|t| partir_valor(&t).map_or("", |v| v.0).into());
    ic.on_quantia(|t| partir_valor(&t).map_or_else(|| t.clone(), |v| v.1.into()));
    ic.on_resto(|t, oculto| {
        let resto = separar(&t).1;
        if oculto { ocultar(&resto).into() } else { SharedString::from(resto) }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valores_ocultos_no_meio_do_texto() {
        assert_eq!(
            ocultar("O banco tem R$\u{a0}6.957,10 e o app R$ 80, faltam -R$ 5."),
            "O banco tem R$ ••• e o app R$ •••, faltam -R$ •••."
        );
        assert_eq!(ocultar("Valor (R$)"), "Valor (R$)");
        assert_eq!(ocultar("3 conta(s)"), "3 conta(s)");
    }

    #[test]
    fn valor_se_parte_em_simbolo_e_numero() {
        let v = |t| partir_valor(t).map(|(m, n)| format!("{m}|{n}"));
        assert_eq!(v("R$\u{a0}1.234,56").as_deref(), Some("R$|1.234,56"));
        assert_eq!(v("-R$ 15,00").as_deref(), Some("R$|-15,00"));
        assert_eq!(v("+R$ 9,00").as_deref(), Some("R$|+9,00"));
        assert_eq!(v("US$ 7,10").as_deref(), Some("US$|7,10"));
        assert_eq!(v("R$ •••").as_deref(), Some("R$|•••"));
        for t in ["", "—", "R$", "12%", "R$ 5 de R$ 8"] {
            assert_eq!(v(t), None, "{t}");
        }
    }

    #[test]
    fn emoji_vira_icone_e_sai_do_texto() {
        assert_eq!(nome("🧾"), "receipt");
        assert_eq!(nome("⚙️"), "settings");
        assert_eq!(nome("🤷"), "");
        assert_eq!(separar("🧾 Lançar conta"), ("🧾", "Lançar conta".into()));
        assert_eq!(separar("⚙️ Configurações"), ("⚙️", "Configurações".into()));
        assert_eq!(separar("🤷 oi"), ("", "🤷 oi".into()));
        assert_eq!(separar("Tudo conciliado 🎉"), ("", "Tudo conciliado".into()));
        assert_eq!(separar("Abra “💳 Meus cartões” aqui"), ("", "Abra “Meus cartões” aqui".into()));
        assert_eq!(separar("👨‍💻 Desenvolvedor"), ("", "👨‍💻 Desenvolvedor".into()));
        assert_eq!(separar("  recuo "), ("", "  recuo ".into()));
        assert!(ponto("🔴").is_some() && ponto("🧾").is_none());
        let nomes: std::collections::HashSet<_> = PARA_ESCOLHER.iter().map(|x| nome(x)).collect();
        assert!(nomes.len() == PARA_ESCOLHER.len() && !nomes.contains(""), "desenho repetido ou sem desenho");
        // todo ícone do mapa tem desenho
        assert!(MAPA.iter().all(|(_, n)| !caminho(n, false).is_empty()), "ícone sem caminho");
    }
}
