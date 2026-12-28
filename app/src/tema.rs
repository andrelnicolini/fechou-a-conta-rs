//! Aparência: só os modos claro e escuro (`cfg.tema`), com a cor verde, a letra Jost 11 e as maiúsculas fixas em
//! `ui/tema.slint`. `visual()` é pura (testada sem janela); `atualizar()` copia o resultado para o global `Tema`.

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
/// Tamanho da letra dentro do app; nas telas de abertura é um pouco maior.
const TAMANHO: f32 = 11.0;
const TAMANHO_ABERTURA: f32 = 14.0;

#[derive(Debug, Clone, PartialEq)]
struct Visual {
    escuro: bool,
    cores: [u32; 5],
    tamanho: f32,
    menos_anim: bool,
    dicas: bool,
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
    Visual {
        escuro,
        cores: if escuro { ESCURO } else { CLARO },
        tamanho: if dentro { TAMANHO } else { TAMANHO_ABERTURA },
        menos_anim: x.get("menosAnim").and_then(Value::as_bool).unwrap_or(false),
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
    t.set_tamanho(v.tamanho);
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
    fn a_fonte_existe() {
        for (arq, nome) in [("maiusculas/jost", "Caixa Alta 09"), ("jost", "Jost")] {
            let b = std::fs::read(format!("{}/fonts/{arq}.ttf", env!("CARGO_MANIFEST_DIR"))).expect(arq);
            let nome: Vec<u8> = nome.encode_utf16().flat_map(u16::to_be_bytes).collect();
            assert!(b.windows(nome.len()).any(|w| w == nome), "{arq}");
        }
    }
}
