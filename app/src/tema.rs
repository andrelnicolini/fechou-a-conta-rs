//! Aparência: os modos claro e escuro (`cfg.tema`), a letra, o tamanho dela, o espaço das listas, as maiúsculas e a
//! barra lateral encolhida (Configurações › Aparência); a cor verde é fixa. `visual()` é pura (testada sem janela); `atualizar()` copia o resultado para o global `Tema`.

use chrono::Timelike;
use fc_core::entidades::Extras;
use serde_json::Value;
use slint::{Color, ComponentHandle};

use crate::estado::Estado;
use crate::{Palette, Principal, Tema, servicos};

/// Fundo, superfície, borda, texto e texto apagado, em `0xRRGGBB`.
const CLARO: [u32; 5] = [0xf4_f6f8, 0xff_ffff, 0xe2_e7ec, 0x0f_2a3a, 0x5f_7180];
const ESCURO: [u32; 5] = [0x0d_1820, 0x15_232d, 0x24_363f, 0xe6_eef3, 0x93_a5b3];
/// Vencido e negativo: no escuro, mais claro para dar leitura.
const NEGATIVO: [u32; 2] = [0xc6_2828, 0xf8_7171];
/// O verde do app e a letra que fica sobre ele.
const VERDE: [[u32; 2]; 2] = [[0x15_803d, 0xff_ffff], [0x22_c55e, 0x0b_0b0b]];
/// Tamanho da letra nas telas de abertura.
const TAMANHO_ABERTURA: f32 = 14.0;

/// As chaves da aparência em `cfg.extras`. São novas de propósito: as do app antigo (`fonte`, `tamPc`…) ainda podem
/// estar guardadas no perfil e não valem mais.
pub const FONTE: &str = "letraFonte";
pub const TAMANHO: &str = "letraTamanho";
pub const ESPACO: &str = "letraEspaco";
pub const MAIUSCULAS: &str = "letraMaiusculas";
const ENCOLHIDO: &str = "menuEncolhido";

/// `[nome para escolher, família dentro do .ttf, cópia só com maiúsculas (tools/gerar-maiusculas.py)]`: nas fontes
/// variáveis o nome da família vem com a instância padrão ("Montserrat Thin"), mas o Slint aplica o peso pedido.
pub const FONTES: [[&str; 3]; 25] = [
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
    ["SUSE", "SUSE", "Caixa Alta 25"],
    ["Urbanist", "Urbanist", "Caixa Alta 23"],
    ["Work Sans", "Work Sans", "Caixa Alta 24"],
];
/// Tamanhos da letra, em px lógicos, com o nome de cada um.
pub const TAMANHOS: [(u32, &str); 5] =
    [(10, "Muito pequena"), (11, "Pequena"), (12, "Normal"), (13, "Grande"), (14, "Muito grande")];
/// `(valor, nome, espaço em cima e embaixo de cada linha das listas, espaço entre os quadros)`.
pub const ESPACOS: [(&str, &str, f32, f32); 3] =
    [("compacto", "Compacto", 1.5, 14.0), ("normal", "Normal", 4.5, 18.0), ("folgado", "Folgado", 8.0, 24.0)];
/// Sem escolha, ou com uma que não existe mais.
pub const FONTE_PADRAO: &str = "Jost";
pub const TAMANHO_PADRAO: u32 = 12;
pub const ESPACO_PADRAO: &str = "compacto";

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools, reason = "cada um é uma opção da tela de Aparência")]
struct Visual {
    escuro: bool,
    cores: [u32; 5],
    fonte: &'static str,
    fonte_senha: &'static str,
    tamanho: f32,
    linha: f32,
    vao: f32,
    encolhido: bool,
    menos_anim: bool,
    dicas: bool,
}

/// "Tudo em maiúsculas" está ligado? Sim, até alguém desligar. Também vale para o PDF e os avisos do Windows, que não usam a letra da janela.
pub fn em_maiusculas(x: &Extras) -> bool {
    x.get(MAIUSCULAS).and_then(Value::as_bool).unwrap_or(true)
}

fn ligado(x: &Extras, chave: &str) -> bool {
    x.get(chave).and_then(Value::as_bool).unwrap_or(false)
}

/// O Windows está no modo escuro para os aplicativos?
fn windows_escuro() -> bool {
    #[cfg(windows)]
    return windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_u32("AppsUseLightTheme"))
        .is_ok_and(|claro| claro == 0);
    #[cfg(not(windows))]
    false
}

/// `cfg.tema`: "escuro", "windows" (segue o Windows) e "hora" (escuro das 18h às 6h); qualquer outro é o claro.
fn escuro_agora(x: &Extras, hora: u32, windows: impl FnOnce() -> bool) -> bool {
    match x.get("tema").and_then(Value::as_str) {
        Some("escuro") => true,
        Some("windows") => windows(),
        Some("hora") => !(6..18).contains(&hora),
        _ => false,
    }
}

/// O que se vê: antes de entrar (acesso e cadeado) sempre claro; dentro do app, claro até alguém escolher.
fn visual(fase: &str, x: &Extras) -> Visual {
    let dentro = fase == "app";
    let escuro = dentro && escuro_agora(x, chrono::Local::now().hour(), windows_escuro);
    let texto = |chave: &str| x.get(chave).and_then(Value::as_str);
    let achar = |nome: &str| FONTES.iter().find(|f| f[0] == nome);
    let [_, normal, alta] =
        texto(FONTE).and_then(achar).or_else(|| achar(FONTE_PADRAO)).copied().unwrap_or([FONTE_PADRAO; 3]);
    let pedido = x.get(TAMANHO).and_then(Value::as_u64);
    let tamanho = TAMANHOS.iter().map(|t| t.0).find(|t| Some(u64::from(*t)) == pedido).unwrap_or(TAMANHO_PADRAO);
    let espaco = ESPACOS.iter().find(|e| Some(e.0) == texto(ESPACO)).unwrap_or(&ESPACOS[0]);
    Visual {
        escuro,
        cores: if escuro { ESCURO } else { CLARO },
        fonte: if em_maiusculas(x) { alta } else { normal },
        fonte_senha: normal,
        #[allow(clippy::cast_precision_loss, reason = "de 10 a 14")]
        tamanho: if dentro { tamanho as f32 } else { TAMANHO_ABERTURA },
        linha: espaco.2,
        vao: espaco.3,
        encolhido: ligado(x, ENCOLHIDO),
        menos_anim: ligado(x, "menosAnim"),
        dicas: x.get("dicas").and_then(Value::as_bool).unwrap_or(true),
    }
}

/// Com o claro e escuro automático, muda sozinho quando chega a hora ou quando o Windows muda.
pub fn acompanhar(ui: &Principal, x: &Extras) {
    if visual(&ui.global::<crate::Ac>().get_fase(), x).escuro != ui.global::<Tema>().get_escuro() {
        atualizar(ui, x);
    }
}

/// O sol e a lua do topo: escolhe um dos dois e desliga o automático.
pub fn trocar_modo(x: &mut Extras) {
    let escuro = visual("app", x).escuro;
    x.insert("tema".into(), if escuro { "claro" } else { "escuro" }.into());
}

/// "#rrggbb" ou "#rgb": as cores dos bancos e das categorias.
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

fn cor(c: u32) -> Color {
    let [_, r, g, b] = c.to_be_bytes();
    Color::from_rgb_u8(r, g, b)
}

/// Copia a aparência para a janela. Chamar depois de mudar a fase ou o `cfg`.
pub fn atualizar(ui: &Principal, x: &Extras) {
    use slint::language::ColorScheme;
    let v = visual(&ui.global::<crate::Ac>().get_fase(), x);
    ui.global::<Palette>().set_color_scheme(if v.escuro { ColorScheme::Dark } else { ColorScheme::Light });
    let t = ui.global::<Tema>();
    let [fundo, superficie, borda, texto, apagado] = v.cores.map(cor);
    t.set_fundo(fundo);
    t.set_superficie(superficie);
    t.set_borda(borda);
    t.set_texto(texto);
    t.set_apagado(apagado);
    let [verde, sobre] = VERDE[usize::from(v.escuro)].map(cor);
    t.set_destaque(verde);
    t.set_sobre_destaque(sobre);
    t.set_negativo(cor(NEGATIVO[usize::from(v.escuro)]));
    t.set_escuro(v.escuro);
    t.set_fonte(v.fonte.into());
    t.set_fonte_senha(v.fonte_senha.into());
    t.set_pedido(v.tamanho);
    t.set_linha(v.linha);
    t.set_vao(v.vao);
    t.set_encolhido(v.encolhido);
    crate::sistema::avisos_em_maiusculas(em_maiusculas(x));
    t.set_menos_anim(v.menos_anim);
    t.set_dicas(v.dicas);
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Tema>().on_trocar_modo(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.mexeu();
        trocar_modo(&mut e.dados.cfg.extras);
        servicos::salvou(&ui, e.salvar().err().as_ref());
        atualizar(&ui, &e.dados.cfg.extras);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Tema>().on_encolher_menu(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.mexeu();
        let x = &mut e.dados.cfg.extras;
        let encolhido = ligado(x, ENCOLHIDO);
        x.insert(ENCOLHIDO.into(), (!encolhido).into());
        servicos::salvou(&ui, e.salvar().err().as_ref());
        atualizar(&ui, &e.dados.cfg.extras);
    });
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn so_claro_e_escuro() {
        // o que sobrou dos temas antigos no perfil não conta mais
        let antigo = json!({"tema": "auto", "paleta": "ameixa", "fonte": "Lora", "tamPc": 16, "zoom": 125});
        let mut x = antigo.as_object().unwrap().clone();
        assert!(!visual("app", &x).escuro, "começa no claro");
        assert_eq!(visual("app", &x), visual("app", &Extras::new()));
        trocar_modo(&mut x);
        let v = visual("app", &x);
        assert_eq!((v.escuro, v.cores), (true, ESCURO));
        assert_eq!(x["tema"], "escuro", "fica guardado");
        assert!(!visual("cadeado", &x).escuro && !visual("acesso", &x).escuro, "antes de entrar, sempre claro");
        trocar_modo(&mut x);
        assert!(!visual("app", &x).escuro);
    }

    #[test]
    fn claro_e_escuro_automatico() {
        let x = |t: &str| json!({ "tema": t }).as_object().unwrap().clone();
        let na_hora = |h| escuro_agora(&x("hora"), h, || false);
        assert_eq!([5, 6, 12, 17, 18, 23, 0].map(na_hora), [true, false, false, false, true, true, true]);
        assert!(escuro_agora(&x("windows"), 12, || true) && !escuro_agora(&x("windows"), 23, || false));
        assert!(!escuro_agora(&x("claro"), 23, || true) && escuro_agora(&x("escuro"), 12, || false));
    }

    #[test]
    fn as_cores_dao_para_ler() {
        let luz = |c: u32| {
            let canal = |d: u32| {
                let v = f64::from((c >> d) & 0xff) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * canal(16) + 0.7152 * canal(8) + 0.0722 * canal(0)
        };
        let contraste = |a: u32, b: u32| (luz(a).max(luz(b)) + 0.05) / (luz(a).min(luz(b)) + 0.05);
        for (i, [fundo, superficie, _, texto, apagado]) in [CLARO, ESCURO].into_iter().enumerate() {
            for f in [fundo, superficie] {
                assert!(contraste(texto, f) >= 7.0);
                assert!(contraste(apagado, f) >= 4.5);
                assert!(contraste(NEGATIVO[i], f) >= 4.5);
                assert!(contraste(VERDE[i][0], f) >= 4.5, "os ícones verdes");
            }
            assert!(contraste(VERDE[i][0], VERDE[i][1]) >= 4.5, "a letra dos botões");
        }
        for verde in [0x15_803d, 0x14_532d] {
            assert!(contraste(0xff_ffff, verde) >= 4.5, "branco na barra lateral");
        }
    }

    #[test]
    fn cores_em_hexadecimal() {
        assert_eq!((hex("#fff"), hex("#0d4159"), hex("0d4159")), (Some(0xff_ffff), Some(0x0d_4159), None));
    }

    #[test]
    fn as_fontes_existem() {
        for [nome, familia, alta] in FONTES {
            let arq = nome.to_lowercase().replace(' ', "-");
            for (arq, familia) in [(arq.clone(), familia), (format!("maiusculas/{arq}"), alta)] {
                let b = std::fs::read(format!("{}/fonts/{arq}.ttf", env!("CARGO_MANIFEST_DIR"))).expect(&arq);
                let familia: Vec<u8> = familia.encode_utf16().flat_map(u16::to_be_bytes).collect();
                assert!(b.windows(familia.len()).any(|w| w == familia), "{arq}");
            }
        }
    }

    #[test]
    fn letra_tamanho_espaco_e_maiusculas() {
        let v = |x: serde_json::Value| visual("app", x.as_object().unwrap());
        let p = v(json!({}));
        assert_eq!((p.fonte, p.fonte_senha, p.tamanho.to_bits()), ("Caixa Alta 09", "Jost", 12f32.to_bits()));
        assert_eq!(v(json!({ MAIUSCULAS: false })).fonte, "Jost", "dá para desligar");
        let e = v(json!({ FONTE: "SUSE", TAMANHO: 14, ESPACO: "folgado", MAIUSCULAS: true }));
        assert_eq!((e.fonte, e.fonte_senha), ("Caixa Alta 25", "SUSE"), "a senha aparece como foi digitada");
        assert!(e.tamanho > p.tamanho && e.linha > p.linha && e.vao > p.vao);
        assert_eq!(v(json!({ FONTE: "Comic", TAMANHO: 99, ESPACO: "x" })), p, "o que não existe vale o padrão");
        assert_eq!(visual("acesso", &Extras::new()).tamanho.to_bits(), TAMANHO_ABERTURA.to_bits());
    }
}
