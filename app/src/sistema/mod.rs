//! Integração com o Windows: uma instância só, `--minimizado` com o ícone perto do relógio, abrir com o Windows e
//! o renderizador. O `unsafe` do app fica só aqui (chamadas diretas da API do Windows), cada um com o seu porquê.
#![allow(unsafe_code)]

pub mod hello;

use std::cell::RefCell;

use slint::ComponentHandle;

use crate::Principal;

const NOME: &str = "Fechou a Conta!";

/// Como o app foi aberto.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Abertura {
    /// `--minimizado`: aberto pelo Windows na inicialização, fica só perto do relógio.
    pub minimizado: bool,
}

#[must_use]
pub fn abertura(args: impl IntoIterator<Item = String>) -> Abertura {
    Abertura { minimizado: args.into_iter().any(|a| a == "--minimizado") }
}

/// Desenho por software, salvo se `SLINT_BACKEND` disser outro: o OpenGL deixou a janela em branco neste notebook
/// e o software dá conta de telas como as do app.
///
/// # Errors
/// Se o Slint não conseguir abrir o desenho por software.
pub fn preparar_desenho() -> Result<(), slint::PlatformError> {
    if std::env::var_os("SLINT_BACKEND").is_some() {
        return Ok(());
    }
    slint::BackendSelector::new().backend_name("winit".into()).renderer_name("software".into()).select()
}

#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
    use windows::Win32::System::Threading::{
        CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcessId, INFINITE, OpenEventW, SetEvent,
        WaitForSingleObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SetForegroundWindow,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    /// Nomes da trava e do evento. Só em testes (build de depuração com `FC_DADOS`), outro nome: assim a cópia de
    /// teste abre mesmo com o app instalado aberto.
    fn nomes() -> (HSTRING, HSTRING) {
        let teste = cfg!(debug_assertions) && std::env::var_os("FC_DADOS").is_some();
        let base = if teste { "Local\\FechouAContaRs.Teste" } else { "Local\\FechouAContaRs" };
        (HSTRING::from(base), HSTRING::from(format!("{base}.Abrir")))
    }

    /// `None` se já há outra aberta (e ela foi chamada); senão, o evento que a próxima vai sinalizar.
    pub fn trava() -> Option<isize> {
        let (trava, chamada) = nomes();
        let (trava_p, chamada_p) = (PCWSTR(trava.as_ptr()), PCWSTR(chamada.as_ptr()));
        // SAFETY: nomes constantes terminados em zero; a trava fica aberta até o processo sair (de propósito)
        let ja_existe = unsafe {
            let _ = CreateMutexW(None, true, trava_p);
            GetLastError() == ERROR_ALREADY_EXISTS
        };
        if ja_existe {
            // SAFETY: idem; deixa a outra instância vir para a frente e sinaliza o evento dela
            unsafe {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, chamada_p) {
                    let _ = SetEvent(ev);
                }
            }
            return None;
        }
        // SAFETY: evento automático com nome constante; fica aberto até o processo sair
        unsafe { CreateEventW(None, false, false, chamada_p) }.ok().map(|h| h.0 as isize)
    }

    /// Espera a próxima instância chamar (bloqueia a thread).
    pub fn esperar(ev: isize) -> bool {
        // SAFETY: `ev` veio de `CreateEventW` e nunca é fechado
        unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) }.0 == 0
    }

    /// Põe na frente a janela deste processo.
    pub fn frente() {
        // SAFETY: busca pelo título e confere que a janela é deste processo antes de mexer nela
        unsafe {
            let Ok(h) = FindWindowW(None, w!("Fechou a Conta!")) else { return };
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&raw mut pid));
            if pid == GetCurrentProcessId() && h != HWND::default() {
                let _ = SetForegroundWindow(h);
            }
        }
    }
}

/// Toca as notas (Hz) em sequência, sem travar a tela.
pub fn bipar(notas: &'static [u32]) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        for f in notas {
            // SAFETY: só frequência e duração
            let _ = unsafe { windows::Win32::System::Diagnostics::Debug::Beep(*f, 110) };
        }
    });
    #[cfg(not(windows))]
    let _ = notas;
}

/// Id do app para as notificações (o mesmo que o atalho do instalador vai levar).
pub const AUMID: &str = "com.andre.contassimples.rs";

#[cfg(windows)]
static ULTIMA: std::sync::Mutex<Option<windows::UI::Notifications::ToastNotification>> = std::sync::Mutex::new(None);

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Notificação do Windows; clicar nela abre a janela no Dashboard.
///
/// # Errors
/// Se o Windows recusar (notificações desligadas para o app, por exemplo).
pub fn notificar(titulo: &str, texto: &str, fraca: slint::Weak<Principal>) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows::Data::Xml::Dom::XmlDocument;
        use windows::Foundation::TypedEventHandler;
        use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
        use windows::core::HSTRING;

        // sem atalho no Menu Iniciar (antes do instalador), o Windows aceita o id registrado aqui
        let chave = format!("Software\\Classes\\AppUserModelId\\{AUMID}");
        if let Ok(k) = windows_registry::CURRENT_USER.create(&chave) {
            let _ = k.set_string("DisplayName", NOME);
        }
        let corpo = format!(
            "<toast><visual><binding template='ToastGeneric'><text>{}</text><text>{}</text></binding></visual></toast>",
            xml(titulo),
            xml(texto)
        );
        let r: windows::core::Result<()> = (|| {
            let doc = XmlDocument::new()?;
            doc.LoadXml(&HSTRING::from(corpo))?;
            let toast = ToastNotification::CreateToastNotification(&doc)?;
            toast.Activated(&TypedEventHandler::new(move |_, _| {
                let _ = fraca.upgrade_in_event_loop(|ui| {
                    mostrar_janela(&ui);
                    ui.invoke_ir_para("painel".into(), slint::SharedString::new());
                });
                Ok(())
            }))?;
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
            // guarda a última: sem ela o clique não chega até aqui
            if let Ok(mut u) = ULTIMA.lock() {
                *u = Some(toast);
            }
            Ok(())
        })();
        r.map_err(|e| e.message())
    }
    #[cfg(not(windows))]
    {
        let _ = (titulo, texto, fraca);
        Ok(())
    }
}

thread_local! {
    static BANDEJA: RefCell<Option<tray_icon::TrayIcon>> = const { RefCell::new(None) };
}

/// Abre a janela (cheia, como o original) e tira o ícone de perto do relógio.
pub fn mostrar_janela(ui: &Principal) {
    let _ = ui.show();
    ui.window().set_minimized(false);
    ui.window().set_maximized(true);
    #[cfg(windows)]
    win::frente();
    BANDEJA.with(|b| b.borrow_mut().take());
}

/// `true` se esta é a única instância; se já há outra, ela vem para a frente e esta deve sair.
#[must_use]
pub fn uma_instancia() -> bool {
    #[cfg(windows)]
    {
        win::trava().is_some_and(|ev| {
            EVENTO.with(|e| e.set(Some(ev)));
            true
        })
    }
    #[cfg(not(windows))]
    true
}

thread_local! {
    static EVENTO: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
}

/// Quando alguém abre o app de novo, esta janela aparece no lugar de uma segunda cópia.
pub fn atender_chamadas(fraca: slint::Weak<Principal>) {
    #[cfg(windows)]
    if let Some(ev) = EVENTO.with(std::cell::Cell::get) {
        std::thread::spawn(move || {
            while win::esperar(ev) {
                let _ = fraca.upgrade_in_event_loop(|ui| mostrar_janela(&ui));
            }
        });
    }
    #[cfg(not(windows))]
    let _ = fraca;
}

/// `--minimizado`: ícone perto do relógio com "Abrir" e "Sair"; clicar nele também abre.
pub fn iniciar_bandeja(fraca: &slint::Weak<Principal>) -> Result<(), String> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let img = image::load_from_memory(include_bytes!("../../ui/imagens/icone.png")).map_err(|e| e.to_string())?;
    let img = image::imageops::thumbnail(&img.to_rgba8(), 32, 32);
    let icone = tray_icon::Icon::from_rgba(img.into_raw(), 32, 32).map_err(|e| e.to_string())?;
    let abrir = MenuItem::new("Abrir", true, None);
    let sair = MenuItem::new("Sair", true, None);
    let menu = Menu::new();
    menu.append_items(&[&abrir, &sair]).map_err(|e| e.to_string())?;
    let (id_abrir, id_sair) = (abrir.id().clone(), sair.id().clone());
    let f = fraca.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |ev: MenuEvent| {
        if ev.id == id_abrir {
            let _ = f.upgrade_in_event_loop(|ui| mostrar_janela(&ui));
        } else if ev.id == id_sair {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
    })));
    let f = fraca.clone();
    TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
            let _ = f.upgrade_in_event_loop(|ui| mostrar_janela(&ui));
        }
    }));
    let icone = TrayIconBuilder::new()
        .with_tooltip(NOME)
        .with_icon(icone)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .map_err(|e| e.to_string())?;
    BANDEJA.with(|b| *b.borrow_mut() = Some(icone));
    Ok(())
}

fn lancador(minimizado: bool) -> Result<auto_launch::AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let args: &[&str] = if minimizado { &["--minimizado"] } else { &[] };
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name(NOME)
        .set_app_path(&exe.to_string_lossy())
        .set_args(args)
        .set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser)
        .build()
        .map_err(|e| e.to_string())
}

/// "Abrir o app quando o computador ligar" está ligado?
#[must_use]
pub fn com_windows() -> bool {
    lancador(false).and_then(|l| l.is_enabled().map_err(|e| e.to_string())).unwrap_or(false)
}

/// Liga ou desliga "abrir com o Windows"; `minimizado` abre só perto do relógio (opção `iniciarMin`).
///
/// # Errors
/// Se o registro do Windows recusar.
pub fn abrir_com_windows(ligar: bool, minimizado: bool) -> Result<(), String> {
    let l = lancador(minimizado)?;
    // o registro guarda os argumentos: apaga antes para trocar entre normal e minimizado
    if l.is_enabled().unwrap_or(false) {
        l.disable().map_err(|e| e.to_string())?;
    }
    if ligar {
        l.enable().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    #[test]
    fn le_minimizado() {
        assert!(super::abertura(["app".into(), "--minimizado".into()]).minimizado);
        assert!(!super::abertura(["app".into()]).minimizado);
    }

    /// Mostra uma notificação de verdade: `cargo test -p fechou-a-conta -- --ignored notificacao`.
    #[test]
    #[ignore = "mostra uma notificação na tela"]
    fn notificacao_de_verdade() {
        super::notificar("Fechou a Conta!", "Teste do aviso diário <ok> & pronto.", slint::Weak::default()).unwrap();
    }
}
