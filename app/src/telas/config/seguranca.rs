//! Configurações › Segurança: trocar a senha, criar, trocar ou tirar o PIN e "Bloquear agora" (os painéis
//! `fTrocarSenha` e `fPin` do original), e os jeitos de recuperar o acesso (pergunta secreta e Windows Hello).
//! Quem esqueceu o PIN digita a senha no lugar do PIN atual.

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
    let j = sessao.and_then(|x| x.jeitos_atuais().ok());
    s.set_pergunta_texto(j.as_ref().and_then(|j| j.pergunta.clone()).unwrap_or_default().into());
    s.set_hello_ligado(j.is_some_and(|j| j.hello));
}

fn salvar_pergunta(ui: &Principal) {
    let s = ui.global::<CfSeg>();
    let Some(pergunta) =
        usize::try_from(s.get_pergunta_atual()).ok().and_then(|i| fc_vault::pergunta::PERGUNTAS.get(i))
    else {
        return servicos::avisar(ui, "⚠️ Escolha uma pergunta.");
    };
    let resposta = s.get_resposta();
    com_a_senha(ui, move |ui| {
        let r = estado().borrow().sessao.as_ref().map(|x| x.definir_pergunta(pergunta, &resposta));
        match r {
            Some(Ok(())) => {
                ui.global::<CfSeg>().set_resposta(SharedString::new());
                mostrar(ui, &estado().borrow());
                servicos::avisar(ui, "🔑 Pergunta secreta salva.");
            }
            Some(Err(e)) => servicos::avisar(ui, &format!("⚠️ {}", e.0)),
            None => {}
        }
    });
}

/// A pergunta e o Windows Hello abrem o perfil sem a senha: quem achou o app aberto não pode criar uma entrada dessas.
/// Confere a senha digitada e só então roda `depois`.
fn com_a_senha(ui: &Principal, depois: impl FnOnce(&Principal) + Send + 'static) {
    let s = ui.global::<CfSeg>();
    if s.get_ocupado() {
        return;
    }
    let senha = s.get_senha_rec();
    if senha.is_empty() {
        return servicos::avisar(ui, "⚠️ Digite a senha atual no primeiro campo de “Recuperar o acesso”.");
    }
    let Some(perfil) = estado().borrow().sessao.as_ref().map(|x| x.perfil().to_owned()) else { return };
    let senha = SecretString::from(senha.to_string());
    s.set_ocupado(true);
    let fraca = ui.as_weak();
    trabalho::em_segundo_plano(
        move || acesso::senha_confere(&raiz(), &perfil, &senha),
        move |r| {
            let Some(ui) = fraca.upgrade() else { return };
            let s = ui.global::<CfSeg>();
            s.set_ocupado(false);
            match r {
                Ok(()) => {
                    s.set_senha_rec(SharedString::new());
                    depois(&ui);
                }
                Err(erro) => servicos::avisar(&ui, &format!("⚠️ {}", erro.0)),
            }
        },
    );
}

/// Direto só na oferta logo depois de entrar (a senha acabou de ser digitada).
pub fn ligar_hello(ui: &Principal) {
    let Some(perfil) = estado().borrow().sessao.as_ref().map(|x| x.perfil().to_owned()) else { return };
    let fraca = ui.as_weak();
    ui.global::<CfSeg>().set_ocupado(true);
    trabalho::em_segundo_plano(
        move || crate::sistema::hello::assinar(&perfil, true),
        move |r| {
            let Some(ui) = fraca.upgrade() else { return };
            ui.global::<CfSeg>().set_ocupado(false);
            let r = r.and_then(|ass| {
                estado().borrow().sessao.as_ref().map_or(Ok(()), |x| x.definir_hello(&ass).map_err(|e| e.0))
            });
            match r {
                Ok(()) => {
                    mostrar(&ui, &estado().borrow());
                    servicos::avisar(
                        &ui,
                        "🔐 Windows Hello ligado: se esquecer a senha, entre com ele neste computador.",
                    );
                }
                Err(e) => servicos::avisar(&ui, &format!("⚠️ {e}")),
            }
        },
    );
}

fn tirar_hello(ui: &Principal) {
    let fraca = ui.as_weak();
    servicos::confirmar(
        ui,
        "Desligar o Windows Hello? Se esquecer a senha, só a pergunta secreta vai servir.",
        move || {
            let Some(ui) = fraca.upgrade() else { return };
            let r = estado().borrow().sessao.as_ref().map(|x| x.tirar_hello().map(|()| x.perfil().to_owned()));
            match r {
                Some(Ok(perfil)) => {
                    crate::sistema::hello::apagar(&perfil);
                    mostrar(&ui, &estado().borrow());
                    servicos::avisar(&ui, "Windows Hello desligado neste perfil.");
                }
                Some(Err(e)) => servicos::avisar(&ui, &format!("⚠️ {}", e.0)),
                None => {}
            }
        },
    );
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

/// Confere o PIN ou a senha: `certo` se confere; senão, `errado` com o aviso.
pub fn conferir(
    ui: &Principal,
    atual: &str,
    certo: impl FnOnce(&Principal) + Send + 'static,
    errado: fn(&Principal, &str),
) {
    let est = estado();
    let r = {
        let mut e = est.borrow_mut();
        let e = &mut *e;
        let Some(sessao) = e.sessao.as_ref() else { return };
        if sessao.tem_pin() && parece_pin(atual) {
            e.trava_pin.tentar(Instant::now(), || sessao.pin_confere(atual))
        } else {
            ResultadoPin::Errado
        }
    };
    match r {
        ResultadoPin::Certo => certo(ui),
        ResultadoPin::Espere(seg) => errado(ui, &format!("⚠️ Muitas tentativas. Aguarde {seg} segundos.")),
        ResultadoPin::Errado if atual.chars().count() >= 6 => {
            // pode ser a senha (o cofre tem a própria trava de tentativas)
            let Some(perfil) = est.borrow().sessao.as_ref().map(|x| x.perfil().to_owned()) else { return };
            let senha = SecretString::from(atual.to_owned());
            let fraca = ui.as_weak();
            trabalho::em_segundo_plano(
                move || acesso::senha_confere(&raiz(), &perfil, &senha),
                move |r| {
                    let Some(ui) = fraca.upgrade() else { return };
                    match r {
                        Ok(()) => certo(&ui),
                        Err(erro) if erro.0.starts_with("Muitas") => errado(&ui, &format!("⚠️ {}", erro.0)),
                        Err(_) => errado(&ui, "⚠️ O PIN ou a senha não confere."),
                    }
                },
            );
        }
        ResultadoPin::Errado => errado(ui, "⚠️ O PIN ou a senha não confere."),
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
    let acao = Acao::Salvar(novo.to_string());
    if s.get_tem_pin() {
        conferir(ui, &atual, move |ui| aplicar(ui, &acao), servicos::avisar);
    } else {
        aplicar(ui, &acao);
    }
}

fn tirar_pin(ui: &Principal) {
    let atual = ui.global::<CfSeg>().get_pin_atual();
    if atual.is_empty() {
        return servicos::avisar(ui, "⚠️ Digite o PIN atual (ou a senha) no primeiro campo para remover.");
    }
    conferir(ui, &atual, |ui| aplicar(ui, &Acao::Tirar), servicos::avisar);
}

pub fn ligar(ui: &Principal) {
    let s = ui.global::<CfSeg>();
    let fraca = ui.as_weak();
    s.on_salvar_pergunta(move || fraca.upgrade().iter().for_each(salvar_pergunta));
    let fraca = ui.as_weak();
    s.on_ligar_hello(move || fraca.upgrade().iter().for_each(|ui| com_a_senha(ui, ligar_hello)));
    let fraca = ui.as_weak();
    s.on_tirar_hello(move || fraca.upgrade().iter().for_each(tirar_hello));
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
