//! Configurações › Segurança: trocar a senha, criar, trocar ou tirar o PIN e "Bloquear agora" (os painéis
//! `fTrocarSenha` e `fPin` do original). Quem esqueceu o PIN digita a senha no lugar do PIN atual.

use std::time::Instant;

use secrecy::SecretString;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use crate::acesso::tela::estado;
use crate::acesso::{self, ResultadoPin, Sessao, raiz};
use crate::estado::AppEstado;
use crate::{Ac, CfSeg, Principal, servicos, trabalho};

/// O que fazer com o PIN depois de conferir o atual.
enum Acao {
    Salvar(String),
    Tirar,
}

fn texto_pin(tem: bool, minutos: u64) -> String {
    match (tem, minutos) {
        (false, _) => "Sem PIN: com o app aberto, qualquer pessoa neste computador vê suas contas.".into(),
        (true, 0) => {
            "🔒 PIN ligado: o app só trava quando você clica em “Bloquear agora”. Ao abrir, ele já pede a senha.".into()
        }
        (true, m) => format!(
            "🔒 PIN ligado: o app trava e pede o PIN depois de {m} minutos sem uso ou quando você clica em “Bloquear agora”."
        ),
    }
}

/// 4 a 8 números: o que pode ser um PIN (o resto só pode ser a senha).
fn parece_pin(t: &str) -> bool {
    (4..=8).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let s = ui.global::<CfSeg>();
    let sessao = e.sessao.as_ref();
    let tem = sessao.is_some_and(Sessao::tem_pin);
    s.set_com_sessao(sessao.is_some());
    s.set_tem_pin(tem);
    s.set_info_acesso(
        sessao
            .map_or_else(
                || "Modo demonstração: aqui não há senha nem PIN.".to_owned(),
                |x| format!("Você entrou no perfil {}.", x.perfil()),
            )
            .into(),
    );
    let minutos = e.dados.cfg.extras.get("bloqueio").and_then(Value::as_u64).unwrap_or(15);
    s.set_info_pin(texto_pin(tem, minutos).into());
}

fn trocar_senha(ui: &Principal) {
    let s = ui.global::<CfSeg>();
    if s.get_ocupado() {
        return;
    }
    let (atual, nova, repete) = (s.get_senha_atual(), s.get_senha_nova(), s.get_senha_repete());
    if atual.is_empty() {
        return servicos::avisar(ui, "⚠️ Digite a senha atual.");
    }
    if let Err(erro) = acesso::senha_valida(&nova, &repete) {
        return servicos::avisar(ui, &format!("⚠️ {}", erro.0));
    }
    let Some(perfil) = estado().borrow().sessao.as_ref().map(|x| x.perfil().to_owned()) else { return };
    let (atual, nova) = (SecretString::from(atual.to_string()), SecretString::from(nova.to_string()));
    s.set_ocupado(true);
    let fraca = ui.as_weak();
    trabalho::em_segundo_plano(
        move || acesso::trocar_senha(&raiz(), &perfil, &atual, &nova),
        move |r| {
            let Some(ui) = fraca.upgrade() else { return };
            let s = ui.global::<CfSeg>();
            s.set_ocupado(false);
            match r {
                Ok(()) => {
                    s.set_senha_atual(SharedString::new());
                    s.set_senha_nova(SharedString::new());
                    s.set_senha_repete(SharedString::new());
                    servicos::avisar(&ui, "🔑 Senha trocada");
                }
                Err(erro) => servicos::avisar(&ui, &format!("⚠️ {}", erro.0)),
            }
        },
    );
}

/// Confere o "PIN atual" (ou a senha) e só então aplica `acao`. Sem PIN ainda, aplica direto.
fn conferir(ui: &Principal, atual: &str, acao: Acao) {
    let est = estado();
    let r = {
        let mut e = est.borrow_mut();
        let e = &mut *e;
        let Some(sessao) = e.sessao.as_ref() else { return };
        if !sessao.tem_pin() {
            None
        } else if parece_pin(atual) {
            Some(e.trava_pin.tentar(Instant::now(), || sessao.pin_confere(atual)))
        } else {
            Some(ResultadoPin::Errado)
        }
    };
    match r {
        None | Some(ResultadoPin::Certo) => aplicar(ui, &acao),
        Some(ResultadoPin::Espere(seg)) => {
            servicos::avisar(ui, &format!("⚠️ Muitas tentativas. Aguarde {seg} segundos."));
        }
        Some(ResultadoPin::Errado) if atual.chars().count() >= 6 => {
            // pode ser a senha (o cofre tem a própria trava de tentativas)
            let Some(perfil) = est.borrow().sessao.as_ref().map(|x| x.perfil().to_owned()) else { return };
            let senha = SecretString::from(atual.to_owned());
            let fraca = ui.as_weak();
            trabalho::em_segundo_plano(
                move || acesso::senha_confere(&raiz(), &perfil, &senha),
                move |r| {
                    let Some(ui) = fraca.upgrade() else { return };
                    match r {
                        Ok(()) => aplicar(&ui, &acao),
                        Err(erro) if erro.0.starts_with("Muitas") => servicos::avisar(&ui, &format!("⚠️ {}", erro.0)),
                        Err(_) => servicos::avisar(&ui, "⚠️ O PIN atual (ou a senha) não confere."),
                    }
                },
            );
        }
        Some(ResultadoPin::Errado) => servicos::avisar(ui, "⚠️ O PIN atual não confere."),
    }
}

fn aplicar(ui: &Principal, acao: &Acao) {
    let est = estado();
    let e = est.borrow();
    let Some(sessao) = e.sessao.as_ref() else { return };
    let (r, aviso) = match acao {
        Acao::Salvar(novo) => (sessao.definir_pin(Some(novo)), "🔒 PIN salvo"),
        Acao::Tirar => (sessao.definir_pin(None), "🔓 PIN removido"),
    };
    if let Err(erro) = r {
        return servicos::avisar(ui, &format!("⚠️ {}", erro.0));
    }
    ui.global::<Ac>().set_tem_pin(sessao.tem_pin());
    let s = ui.global::<CfSeg>();
    s.set_pin_atual(SharedString::new());
    s.set_pin_novo(SharedString::new());
    s.set_pin_repete(SharedString::new());
    crate::mostrar(ui, &e);
    servicos::avisar(ui, aviso);
}

fn salvar_pin(ui: &Principal) {
    let s = ui.global::<CfSeg>();
    let (atual, novo, repete) = (s.get_pin_atual(), s.get_pin_novo(), s.get_pin_repete());
    if s.get_tem_pin() && atual.is_empty() {
        return servicos::avisar(ui, "⚠️ Digite o PIN atual (ou a senha) no primeiro campo.");
    }
    if !parece_pin(&novo) {
        return servicos::avisar(ui, "⚠️ O novo PIN precisa ter de 4 a 8 números.");
    }
    if novo != repete {
        return servicos::avisar(ui, "⚠️ Os dois campos do novo PIN estão diferentes.");
    }
    conferir(ui, &atual, Acao::Salvar(novo.to_string()));
}

fn tirar_pin(ui: &Principal) {
    let atual = ui.global::<CfSeg>().get_pin_atual();
    if atual.is_empty() {
        return servicos::avisar(ui, "⚠️ Digite o PIN atual (ou a senha) no primeiro campo para remover.");
    }
    conferir(ui, &atual, Acao::Tirar);
}

fn novo_codigo(ui: &Principal) {
    let fraca = ui.as_weak();
    servicos::confirmar(
        ui,
        "Gerar um código de recuperação novo? O código de agora deixa de valer para entrar neste perfil.",
        move || {
            let Some(ui) = fraca.upgrade() else { return };
            let r = estado().borrow().sessao.as_ref().map(Sessao::novo_codigo);
            match r {
                Some(Ok(c)) => ui.global::<CfSeg>().set_codigo(c.para_mostrar().to_string().into()),
                Some(Err(e)) => servicos::avisar(&ui, &format!("⚠️ {}", e.0)),
                None => {}
            }
        },
    );
}

pub fn ligar(ui: &Principal) {
    let s = ui.global::<CfSeg>();
    let fraca = ui.as_weak();
    s.on_novo_codigo(move || fraca.upgrade().iter().for_each(novo_codigo));
    let fraca = ui.as_weak();
    s.on_trocar_senha(move || fraca.upgrade().iter().for_each(trocar_senha));
    let fraca = ui.as_weak();
    s.on_salvar_pin(move || fraca.upgrade().iter().for_each(salvar_pin));
    let fraca = ui.as_weak();
    s.on_tirar_pin(move || fraca.upgrade().iter().for_each(tirar_pin));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_e_textos() {
        assert!(parece_pin("2468") && parece_pin("12345678"));
        assert!(!parece_pin("123") && !parece_pin("123456789") && !parece_pin("12a4") && !parece_pin("segredo1"));
        assert!(texto_pin(false, 15).starts_with("Sem PIN"));
        assert!(texto_pin(true, 5).contains("depois de 5 minutos"));
        assert!(texto_pin(true, 0).contains("só trava quando"));
    }
}
