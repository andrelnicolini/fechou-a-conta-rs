//! Fechou a Conta! — app nativo. Por enquanto, só a janela de prova do passo 0.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    Principal::new()?.run()
}
