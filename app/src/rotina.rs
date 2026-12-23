//! A rotina do original (`rotina`): ao entrar e de hora em hora, o aviso do dia e o backup automático.
//! Nunca nos dados de exemplo, e só com um perfil aberto (sem a senha não há o que avisar).

use std::cell::RefCell;

use chrono::{Local, NaiveDate, Utc};
use fc_core::entidades::Dados;
use fc_core::regras::avisos::{em_silencio, texto_aviso};
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::{Ac, Principal, servicos};

/// `avisarVencimentos`: é a hora do aviso de hoje? (um por dia, a partir de `horaAviso`, fora do silencioso)
fn hora_do_aviso(d: &Dados, hoje: NaiveDate, hora: &str) -> bool {
    let ligado = d.cfg.extras.get("notificar").and_then(Value::as_bool).unwrap_or(true);
    let ja =
        d.cfg.extras.get("ultimoAviso").and_then(Value::as_str) == Some(hoje.format("%Y-%m-%d").to_string().as_str());
    let a_partir = if d.cfg.hora_aviso.is_empty() { "00:00" } else { d.cfg.hora_aviso.as_str() };
    ligado && !ja && hora >= a_partir && !em_silencio(d, hora)
}

/// O aviso do dia na notificação do Windows. Clicar nela abre o Dashboard.
pub fn avisar(ui: &Principal, e: &mut AppEstado) {
    if e.demo || e.sessao.is_none() {
        return;
    }
    let agora = Local::now();
    let hoje = agora.date_naive();
    if !hora_do_aviso(&e.dados, hoje, &agora.format("%H:%M").to_string()) {
        return;
    }
    // no máximo um por dia, mesmo sem pendências; sem `mexeu()`: a rotina não conta como uso (trava por inatividade)
    e.dados.cfg.extras.insert("ultimoAviso".into(), hoje.format("%Y-%m-%d").to_string().into());
    if let Err(erro) = e.salvar() {
        servicos::avisar(ui, &erro.0);
    }
    let corpo = texto_aviso(&e.dados, hoje, Utc::now(), false);
    if corpo.is_empty() {
        return;
    }
    if let Err(erro) = crate::sistema::notificar("Fechou a Conta!", &corpo, ui.as_weak()) {
        servicos::avisar(ui, &format!("⚠️ Não consegui mostrar a notificação do Windows: {erro}"));
    }
    servicos::tocar(&e.dados, servicos::Som::Aviso);
}

thread_local! {
    /// O que foi pedido no ícone perto do relógio antes de entrar no perfil.
    static PEDIDO: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Menu do ícone perto do relógio: abre a janela e faz o que foi pedido, já ou assim que a pessoa entrar.
pub fn ligar_bandeja(ui: &Principal, est: &Estado) {
    let (fraca, est) = (ui.as_weak(), est.clone());
    ui.on_bandeja(move |acao| {
        let Some(ui) = fraca.upgrade() else { return };
        crate::sistema::mostrar_janela(&ui);
        PEDIDO.set(acao.into());
        // na tela de acesso ou bloqueado pelo PIN, espera a pessoa entrar
        if ui.global::<Ac>().get_fase() == "app" {
            atender_pedido(&ui, &est);
        }
    });
}

/// Faz o pedido guardado (chamado também ao entrar num perfil).
pub fn atender_pedido(ui: &Principal, est: &Estado) {
    match PEDIDO.take().as_str() {
        "pagar" => ui.invoke_ir_para("contas".into(), "cad".into()),
        "aviso" => {
            let e = est.borrow();
            let corpo = texto_aviso(&e.dados, Local::now().date_naive(), Utc::now(), e.demo);
            servicos::avisar(ui, if corpo.is_empty() { "🔔 Nada para avisar hoje" } else { &corpo });
        }
        "backup" => crate::telas::config::dados::backup_agora(ui, est, "💾 Backup feito"),
        _ => {}
    }
}

/// De hora em hora: o aviso e o backup automático (se o último tem mais de `backupHoras`).
pub fn rodar(ui: &Principal, est: &Estado) {
    let mut e = est.borrow_mut();
    avisar(ui, &mut e);
    crate::telas::config::dados::automatico(ui, &mut e);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn um_aviso_por_dia_no_horario_e_fora_do_silencio() {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut d = Dados::default();
        d.cfg.hora_aviso = "09:00".into();
        assert!(!hora_do_aviso(&d, hoje, "08:59"), "antes do horário");
        assert!(hora_do_aviso(&d, hoje, "09:00"));
        d.cfg.silencio_de = "08:00".into();
        d.cfg.silencio_ate = "10:00".into();
        assert!(!hora_do_aviso(&d, hoje, "09:30"), "horário silencioso");
        assert!(hora_do_aviso(&d, hoje, "10:00"));
        d.cfg.extras.insert("ultimoAviso".into(), "2026-12-22".into());
        assert!(!hora_do_aviso(&d, hoje, "11:00"), "já avisou hoje");
        d.cfg.extras.insert("ultimoAviso".into(), "2026-12-21".into());
        d.cfg.extras.insert("notificar".into(), false.into());
        assert!(!hora_do_aviso(&d, hoje, "11:00"), "notificação desligada");
    }
}
