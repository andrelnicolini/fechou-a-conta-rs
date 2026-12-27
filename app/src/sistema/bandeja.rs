//! O ícone perto do relógio (aberto com `--minimizado`): o recibo de uma cor só e o menu do botão direito.

use tray_icon::menu::{CheckMenuItem, Icon as IconeMenu, IconMenuItem, Menu, MenuEvent, PredefinedMenuItem};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::{NOME, abrir_com_windows, com_windows, mostrar_janela};
use crate::Principal;

/// (ação, ícone, texto). Cada ação vai para `Principal.bandeja`, ligado em `rotina.rs`.
const ITENS: [(&str, &str, &str); 4] = [
    ("abrir", "receipt", "Abrir"),
    ("pagar", "plus", "Lançar conta a pagar"),
    ("aviso", "bell", "Ver o aviso do dia"),
    ("backup", "save", "Fazer backup agora"),
];

/// O ícone de traço em RGBA, desenhado pelo próprio Slint.
fn desenho(nome: &str, lado: u32, cor: &str) -> Option<Vec<u8>> {
    let traco = crate::icones::caminho(nome, false);
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{lado}' height='{lado}' viewBox='0 0 24 24' fill='none' \
         stroke='{cor}' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><path d='{traco}'/></svg>"
    );
    let img = slint::Image::load_from_svg_data(svg.as_bytes()).ok()?.to_rgba8()?;
    (img.width() == lado && img.height() == lado).then(|| img.as_bytes().to_vec())
}

/// Branco; na barra de tarefas clara o branco sumiria, então fica escuro (`SystemUsesLightTheme` = 1).
fn cor_do_icone() -> &'static str {
    #[cfg(windows)]
    if windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_u32("SystemUsesLightTheme"))
        .is_ok_and(|claro| claro == 1)
    {
        return "#1f2937";
    }
    "#ffffff"
}

pub fn criar(fraca: &slint::Weak<Principal>) -> Result<TrayIcon, String> {
    let erro = |e: &dyn std::fmt::Display| e.to_string();
    let icone = desenho("receipt", 32, cor_do_icone()).ok_or("não consegui desenhar o ícone")?;
    let icone = tray_icon::Icon::from_rgba(icone, 32, 32).map_err(|e| erro(&e))?;

    // cinza médio: dá leitura no menu claro e no escuro
    let figura = |nome| desenho(nome, 16, "#6b7280").and_then(|p| IconeMenu::from_rgba(p, 16, 16).ok());
    let menu = Menu::new();
    for (id, fig, texto) in ITENS {
        menu.append(&IconMenuItem::with_id(id, texto.to_uppercase(), true, figura(fig), None)).map_err(|e| erro(&e))?;
    }
    let com_win = CheckMenuItem::with_id("windows", "ABRIR COM O WINDOWS", true, com_windows(), None);
    let sair = IconMenuItem::with_id("sair", "SAIR", true, figura("x"), None);
    menu.append_items(&[&PredefinedMenuItem::separator(), &com_win, &PredefinedMenuItem::separator(), &sair])
        .map_err(|e| erro(&e))?;

    let f = fraca.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| match ev.id.as_ref() {
        "sair" => {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
        // o menu já trocou a marca; com o ícone à mostra o app foi aberto minimizado, e continua assim
        "windows" => {
            let _ = abrir_com_windows(!com_windows(), true);
        }
        acao => {
            let acao = acao.to_owned();
            let _ = f.upgrade_in_event_loop(move |ui| ui.invoke_bandeja(acao.into()));
        }
    })));
    let f = fraca.clone();
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            let _ = f.upgrade_in_event_loop(|ui| mostrar_janela(&ui));
        }
    }));
    TrayIconBuilder::new()
        .with_tooltip(NOME.to_uppercase())
        .with_icon(icone)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| erro(&e))
}

#[cfg(test)]
mod testes {
    #[test]
    fn desenha_os_icones_do_menu() {
        for nome in super::ITENS.iter().map(|i| i.1).chain(["x"]) {
            let p = super::desenho(nome, 16, "#6b7280").unwrap_or_else(|| panic!("sem desenho: {nome}"));
            assert_eq!(p.len(), 16 * 16 * 4);
            assert!(p.chunks(4).any(|c| c[3] > 100), "{nome} saiu vazio");
        }
    }
}
