//! O que pede o PIN ou a senha: ver os dados pessoais, editar Meu Perfil, copiar CPF e chave PIX, salvar arquivos sem
//! cifra e apagar tudo. Depois de confirmar, fica aberto até sair da tela, no máximo 5 minutos.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use fc_core::entidades::Dados;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use crate::acesso::Sessao;
use crate::acesso::tela::estado;
use crate::estado::{AppEstado, Estado};
use crate::{Gd, Principal, servicos, trabalho};

const PRAZO: Duration = Duration::from_mins(5);

type Depois = Box<dyn FnOnce(&Principal)>;
type Aberto = Option<(Instant, String, String)>;

thread_local! {
    /// Quando foi confirmado, e em que tela e vista.
    static ABERTO: RefCell<Aberto> = const { RefCell::new(None) };
    static DEPOIS: RefCell<Option<Depois>> = const { RefCell::new(None) };
    /// Só nas fotos: os dados de exemplo, que não têm senha, como se tivessem.
    #[cfg(debug_assertions)]
    pub static FOTO_FECHADA: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn vale(a: &Aberto, agora: Instant, tela: &str, vis: &str) -> bool {
    a.as_ref().is_some_and(|(desde, t, v)| t == tela && v == vis && agora.duration_since(*desde) < PRAZO)
}

/// Os dados pessoais podem aparecer agora? Nos dados de exemplo não há senha: sempre.
pub fn aberto(e: &AppEstado) -> bool {
    #[cfg(debug_assertions)]
    if FOTO_FECHADA.get() {
        return false;
    }
    e.sessao.is_none() || ABERTO.with_borrow(|a| vale(a, Instant::now(), e.tela, &e.vis))
}

/// Saiu da tela ou passaram os 5 minutos: fecha. `true` se acabou de fechar.
pub fn vencer(e: &AppEstado) -> bool {
    let acabou = ABERTO.with_borrow(|a| a.is_some() && !vale(a, Instant::now(), e.tela, &e.vis));
    if acabou {
        ABERTO.take();
    }
    acabou
}

/// Ao bloquear e ao sair do perfil.
pub fn esquecer(ui: &Principal) {
    ABERTO.take();
    fechar(ui);
}

fn fechar(ui: &Principal) {
    DEPOIS.take();
    let g = ui.global::<Gd>();
    g.set_visivel(false);
    g.set_digitado(SharedString::new());
    g.set_erro(SharedString::new());
}

/// Pede o PIN ou a senha e só então roda `depois`; direto, se já está aberto. Chamar com o estado livre.
pub fn pedir(ui: &Principal, motivo: &str, depois: impl FnOnce(&Principal) + 'static) {
    let est = estado();
    let e = est.borrow();
    if aberto(&e) {
        drop(e);
        return depois(ui);
    }
    let sessao = e.sessao.as_ref();
    let g = ui.global::<Gd>();
    g.set_motivo(motivo.into());
    g.set_tem_pin(sessao.is_some_and(Sessao::tem_pin));
    g.set_hello(sessao.and_then(|s| s.jeitos_atuais().ok()).is_some_and(|j| j.hello));
    g.set_digitado(SharedString::new());
    g.set_erro(SharedString::new());
    DEPOIS.set(Some(Box::new(depois)));
    g.set_visivel(true);
}

/// O PDF leva o nome e o CPF (ou CNPJ) na capa?
fn tem_documento(d: &Dados) -> bool {
    let tem = |k| d.eu.first().and_then(|e| e.extras.get(k)).and_then(Value::as_str).is_some_and(|v| !v.is_empty());
    tem("nomeCompleto") && tem("doc")
}

/// Antes de salvar um PDF: só pergunta se o documento vai na capa.
pub fn para_pdf(ui: &Principal, est: &Estado, depois: impl FnOnce(&Principal) + 'static) {
    let tem = tem_documento(&est.borrow().dados);
    if tem { pedir(ui, "O PDF leva o seu CPF ou CNPJ na capa.", depois) } else { depois(ui) }
}

fn confirmado(ui: &Principal) {
    ui.global::<Gd>().set_ocupado(false);
    // fechou a janela enquanto a senha era conferida
    let Some(depois) = DEPOIS.take() else { return };
    let est = estado();
    {
        let e = est.borrow();
        ABERTO.set(Some((Instant::now(), e.tela.into(), e.vis.clone())));
    }
    fechar(ui);
    depois(ui);
}

fn recusado(ui: &Principal, aviso: &str) {
    let g = ui.global::<Gd>();
    g.set_ocupado(false);
    g.set_erro(aviso.into());
    g.set_digitado(SharedString::new());
}

pub(super) fn copiar(ui: &Principal, texto: &str) {
    ui.invoke_copiar(texto.into());
    servicos::avisar(ui, "📋 Copiado");
}

pub fn ligar(ui: &Principal) {
    let g = ui.global::<Gd>();
    let fraca = ui.as_weak();
    g.on_confirmar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let g = ui.global::<Gd>();
        let digitado = g.get_digitado();
        if g.get_ocupado() || digitado.is_empty() {
            return;
        }
        g.set_ocupado(true);
        super::config::seguranca::conferir(&ui, &digitado, confirmado, recusado);
    });
    let fraca = ui.as_weak();
    g.on_com_hello(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let g = ui.global::<Gd>();
        let Some(perfil) = estado().borrow().sessao.as_ref().map(|s| s.perfil().to_owned()) else { return };
        if g.get_ocupado() {
            return;
        }
        g.set_ocupado(true);
        let fraca = ui.as_weak();
        trabalho::em_segundo_plano(
            move || crate::sistema::hello::assinar(&perfil, false),
            move |r| {
                let Some(ui) = fraca.upgrade() else { return };
                match r {
                    Ok(_) => confirmado(&ui),
                    Err(erro) => recusado(&ui, &erro),
                }
            },
        );
    });
    let fraca = ui.as_weak();
    g.on_cancelar(move || fraca.upgrade().iter().for_each(fechar));
    let fraca = ui.as_weak();
    g.on_copiar(move |texto, pessoal| {
        let Some(ui) = fraca.upgrade() else { return };
        if pessoal {
            pedir(&ui, "Copiar CPF, CNPJ ou chave PIX.", move |ui| copiar(ui, &texto));
        } else {
            copiar(&ui, &texto);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aberto_so_na_tela_e_por_cinco_minutos() {
        let t0 = Instant::now();
        let a = Some((t0, "config".to_owned(), "eu".to_owned()));
        assert!(vale(&a, t0 + Duration::from_secs(299), "config", "eu"));
        assert!(!vale(&a, t0 + PRAZO, "config", "eu"));
        assert!(!vale(&a, t0, "config", "dados") && !vale(&a, t0, "painel", "eu") && !vale(&None, t0, "config", "eu"));
    }

    #[test]
    fn pdf_so_pergunta_com_nome_e_documento() {
        let mut d = Dados::default();
        assert!(!tem_documento(&d));
        d.eu.push(fc_core::entidades::Eu::default());
        d.eu[0].extras.insert("doc".into(), "111.444.777-35".into());
        assert!(!tem_documento(&d), "sem o nome, a capa não leva o CPF");
        d.eu[0].extras.insert("nomeCompleto".into(), "Fulano".into());
        assert!(tem_documento(&d));
    }
}
