//! Só no build de depuração: `FC_FOTOS=<pasta>` abre os dados de exemplo sem mostrar a janela, salva uma foto de cada
//! tela e sai. `FC_FOTOS_LARGURA`/`FC_FOTOS_ALTURA` mudam o tamanho; `FC_FOTOS_SO=contas,config` escolhe as telas;
//! `FC_FOTOS_CLARO=1` usa o tema claro e `FC_FOTOS_MAIUSCULAS=1`, só maiúsculas.

use std::path::PathBuf;
use std::time::Duration;

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize, SharedString, Timer};

use crate::registro::MENU;
use crate::{Ac, Aparencia, Cf, Ct, Principal};

fn numero(nome: &str, padrao: u32) -> u32 {
    std::env::var(nome).ok().and_then(|v| v.parse().ok()).unwrap_or(padrao)
}

fn salvar(ui: &Principal, arq: &std::path::Path) {
    let foto = match ui.window().take_snapshot() {
        Ok(f) => f,
        Err(e) => return eprintln!("{}: {e}", arq.display()),
    };
    if let Err(e) =
        image::save_buffer(arq, foto.as_bytes(), foto.width(), foto.height(), image::ExtendedColorType::Rgba8)
    {
        eprintln!("{}: {e}", arq.display());
    }
}

/// Digita uma tecla a cada 60 ms ("\n" é o Enter), cada uma depois da anterior, como no teclado.
fn teclar(ui: &Principal, texto: &'static str) {
    let Some(c) = texto.chars().next() else { return };
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(60), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let text = SharedString::from(c);
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        teclar(&ui, &texto[c.len_utf8()..]);
    });
}

/// Para o mouse em `FC_FOTOS_MOUSE=x,y`.
fn mover(ui: &Principal) {
    let xy = std::env::var("FC_FOTOS_MOUSE").unwrap_or_else(|_| "700,520".into());
    let Some((x, y)) = xy.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) else { return };
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
}

/// Clica em CONSULTAS, na barra de cima; bloqueado, o clique não pode chegar lá e a foto sai no Dashboard.
fn clicar_no_menu(ui: &Principal, bloqueado: bool) {
    ui.global::<Ac>().set_fase(if bloqueado { "cadeado" } else { "app" }.into());
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(200), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let position = LogicalPosition::new(378.0 / ui.window().scale_factor(), 29.0 / ui.window().scale_factor());
        let button = PointerEventButton::Left;
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
        ui.global::<Ac>().set_fase("app".into());
    });
}

fn proxima(ui: &Principal, pasta: PathBuf, mut fila: std::vec::IntoIter<(String, String, String)>) {
    let Some((tela, vis, secao)) = fila.next() else {
        let _ = slint::quit_event_loop();
        return;
    };
    ui.invoke_ir_para(tela.as_str().into(), vis.as_str().into());
    match secao.as_str() {
        "" => {}
        "lote" => ui.global::<Ct>().set_modo(1),
        "erro" => {
            ui.global::<Ct>().set_modo(0);
            // depois que a janela do formulário existe
            let fraca = ui.as_weak();
            Timer::single_shot(Duration::from_millis(120), move || {
                if let Some(ui) = fraca.upgrade() {
                    ui.global::<Ct>().invoke_salvar();
                }
            });
        }
        "teclado" => {
            ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
            teclar(ui, "Teste\n1500,5\n05012027");
        }
        "mouse" => mover(ui),
        "bloqueado" | "clique" => clicar_no_menu(ui, secao == "bloqueado"),
        // o que o menu do relógio pede
        "pagar" => ui.invoke_bandeja("pagar".into()),
        // a janela do dia 1º, com um saldo já digitado
        "fins" => {
            let fim = |nome: &str, tipo: &str, texto: &str, aplic| crate::LinhaFim {
                id: nome.into(),
                nome: nome.into(),
                tipo: tipo.into(),
                app: "R$ 1.000,00".into(),
                texto: texto.into(),
                aplic,
            };
            let linhas = vec![fim("Inter", "Corrente", "", false), fim("Reserva", "CDB", "1.008,50", true)];
            let sd = ui.global::<crate::Sd>();
            sd.set_fins(slint::ModelRc::new(slint::VecModel::from(linhas)));
            sd.set_fins_mes("dezembro de 2026".into());
            sd.set_fins_dia("31/12/2026".into());
            ui.global::<crate::Form>().set_aberto("saldos".into());
        }
        "busca" => {
            ui.global::<Cf>().set_busca("senha".into());
            ui.global::<Cf>().invoke_buscar();
        }
        _ => ui.global::<Cf>().invoke_abrir(secao.as_str().into()),
    }
    let espera = if ["teclado", "mouse", "bloqueado", "clique"].contains(&secao.as_str()) { 2500 } else { 250 };
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(espera), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let nome = [tela, vis, secao].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        salvar(&ui, &pasta.join(format!("{nome}.png")));
        proxima(&ui, pasta, fila);
    });
}

/// `true` se é uma sessão de fotos: quem chama não mostra a janela.
pub fn ligar(ui: &Principal) -> bool {
    let Some(pasta) = std::env::var_os("FC_FOTOS").map(PathBuf::from) else { return false };
    let _ = std::fs::create_dir_all(&pasta);
    let so = std::env::var("FC_FOTOS_SO").unwrap_or_default();
    let quer = move |t: &str| so.is_empty() || so.split(',').any(|s| s == t);
    ui.window().set_size(PhysicalSize::new(numero("FC_FOTOS_LARGURA", 1280), numero("FC_FOTOS_ALTURA", 820)));
    let fraca = ui.as_weak();
    let mut fila: Vec<(String, String, String)> = MENU
        .iter()
        .flat_map(|(_, _, itens)| itens.iter())
        .filter(|i| quer(i.tela))
        .map(|i| (i.tela.to_owned(), i.vis.to_owned(), String::new()))
        .collect();
    for (tela, vis, extra) in [
        ("painel", "", "pagar"),
        ("painel", "", "bloqueado"),
        ("painel", "", "clique"),
        ("saldos", "", "fins"),
        ("contas", "cad", "erro"),
        ("contas", "cad", "lote"),
        ("contas", "con", "mouse"),
        ("receb", "cad", "teclado"),
        ("config", "", "busca"),
    ] {
        if quer(tela) {
            fila.push((tela.into(), vis.into(), extra.into()));
        }
    }
    Timer::single_shot(Duration::from_millis(300), move || {
        let Some(ui) = fraca.upgrade() else { return };
        salvar(&ui, &pasta.join("acesso.png"));
        ui.global::<Ac>().invoke_demo();
        if std::env::var_os("FC_FOTOS_CLARO").is_some() {
            ui.global::<Aparencia>().invoke_mudar("tema".into(), "claro".into());
        }
        if std::env::var_os("FC_FOTOS_MAIUSCULAS").is_some() {
            ui.global::<Aparencia>().invoke_mudar("maiusculas".into(), "true".into());
        }
        if quer("config") {
            use slint::Model;
            fila.extend(ui.global::<Cf>().get_secoes().iter().map(|s| ("config".into(), String::new(), s.k.into())));
        }
        proxima(&ui, pasta, fila.into_iter());
    });
    true
}
