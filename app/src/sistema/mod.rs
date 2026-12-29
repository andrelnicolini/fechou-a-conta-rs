//! Integração com o Windows: uma instância só, `--minimizado` com o ícone perto do relógio, abrir com o Windows e
//! o renderizador. O `unsafe` do app fica só aqui (chamadas diretas da API do Windows), cada um com o seu porquê.
#![allow(unsafe_code)]

mod bandeja;
pub mod hello;

use std::cell::RefCell;

use slint::ComponentHandle;

use crate::Principal;

const NOME: &str = "Fechou a Conta!";

/// "Tudo em maiúsculas" no perfil aberto: os avisos do Windows não usam a letra da janela.
static MAIUSCULAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn avisos_em_maiusculas(sim: bool) {
    MAIUSCULAS.store(sim, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(windows)]
fn caixa(t: &str) -> String {
    if MAIUSCULAS.load(std::sync::atomic::Ordering::Relaxed) { t.to_uppercase() } else { t.to_owned() }
}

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

/// Abre o instalador, já conferido, e deixa combinado abrir o app de novo no fim (mesmo se a pessoa cancelar). Quem
/// chama fecha o app em seguida: o `ping` espera uns 3 segundos por isso, para o `.exe` poder ser trocado.
///
/// # Errors
/// Se o Windows não abrir o comando.
#[cfg(windows)]
pub fn instalar(msi: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const SEM_JANELA: u32 = 0x0800_0000;
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new("cmd")
        .raw_arg(comando_instalar(msi, &app))
        .creation_flags(SEM_JANELA)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn instalar(_: &std::path::Path) -> Result<(), String> {
    Err("só no Windows".into())
}

fn comando_instalar(msi: &std::path::Path, app: &std::path::Path) -> String {
    let (msi, app) = (msi.display(), app.display());
    format!(
        "/S /C \"ping -n 4 127.0.0.1 >nul & start \"\" /wait msiexec /i \"{msi}\" /passive & del \"{msi}\" & start \"\" \"{app}\"\""
    )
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
        ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId,
        SetForegroundWindow,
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
    /// A janela em uso é de outro programa? (uma janela de escolher arquivo é deste)
    pub fn em_outro_programa() -> bool {
        let mut pid = 0;
        // SAFETY: só consulta; sem janela em uso, `pid` continua 0
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut pid));
            pid != 0 && pid != GetCurrentProcessId()
        }
    }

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
static ULTIMAS: std::sync::Mutex<Vec<windows::UI::Notifications::ToastNotification>> =
    std::sync::Mutex::new(Vec::new());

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
            xml(&caixa(titulo)),
            xml(&caixa(texto))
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
            // guarda as duas últimas (a do dia e a da semana): sem elas o clique não chega até aqui
            if let Ok(mut u) = ULTIMAS.lock() {
                u.push(toast);
                if u.len() > 2 {
                    u.remove(0);
                }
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
    // só depois que a janela existe: pedido antes, o Windows a marca como maximizada mas a deixa no tamanho comum
    let fraca = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(1), move || {
        if let Some(ui) = fraca.upgrade() {
            ui.window().set_maximized(true);
        }
    });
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

/// A pessoa está usando outro programa?
#[must_use]
pub fn em_outro_programa() -> bool {
    #[cfg(windows)]
    return win::em_outro_programa();
    #[cfg(not(windows))]
    false
}

/// `--minimizado`: só o ícone perto do relógio, com o menu; clicar nele abre a janela.
pub fn iniciar_bandeja(fraca: &slint::Weak<Principal>) -> Result<(), String> {
    let icone = bandeja::criar(fraca)?;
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

    #[test]
    fn comando_de_instalar_aguenta_espacos_e_simbolos() {
        let c = super::comando_instalar("C:\\a & b\\x.msi".as_ref(), "C:\\Fechou a Conta!\\app.exe".as_ref());
        assert!(c.contains(r#"/wait msiexec /i "C:\a & b\x.msi" /passive & del "C:\a & b\x.msi""#), "{c}");
        assert!(c.ends_with(r#"start "" "C:\Fechou a Conta!\app.exe"""#), "{c}");
    }

    /// Mostra uma notificação de verdade: `cargo test -p fechou-a-conta -- --ignored notificacao`.
    #[test]
    #[ignore = "mostra uma notificação na tela"]
    fn notificacao_de_verdade() {
        super::notificar("Fechou a Conta!", "Teste do aviso diário <ok> & pronto.", slint::Weak::default()).unwrap();
    }
}
