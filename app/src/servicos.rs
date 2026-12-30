//! Serviços comuns às telas: aviso (toast), confirmação e sons. Rodam na thread da interface.
#![allow(dead_code, reason = "usado pelas telas a partir do passo 12b")]

use std::cell::RefCell;
use std::time::Duration;

use slint::{ComponentHandle, Timer};

use crate::Principal;

/// O botão dos avisos que voltam os dados como estavam.
pub const DESFAZER: &str = "Desfazer";

thread_local! {
    static TEMPO_AVISO: Timer = Timer::default();
    static TENTAR_SALVAR: Timer = Timer::default();
    static AO_CONFIRMAR: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    static AO_NEGAR: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
    static AO_AGIR: RefCell<Option<Box<dyn FnOnce()>>> = RefCell::new(None);
}

/// Mostra um aviso embaixo da janela por 3,5 s (o `toast` do original). Um aviso novo substitui o anterior.
pub fn avisar(ui: &Principal, texto: &str) {
    if escondido(ui, texto) {
        return;
    }
    AO_AGIR.with(|a| a.borrow_mut().take());
    ui.set_aviso_rotulo("".into());
    mostrar_aviso(ui, texto, 3500);
}

/// Aviso com um botão (o `toast(msg, {rotulo, fn})` do original), por 7 s como no original: `acao` roda se a pessoa clicar.
pub fn avisar_com(ui: &Principal, texto: &str, rotulo: &str, acao: impl FnOnce() + 'static) {
    if escondido(ui, texto) {
        return;
    }
    AO_AGIR.with(|a| *a.borrow_mut() = Some(Box::new(acao)));
    ui.set_aviso_rotulo(rotulo.into());
    mostrar_aviso(ui, texto, 7000);
}

/// Um problema que a pessoa precisa ler: fica na tela até ela fechar.
pub fn alertar(ui: &Principal, texto: &str) {
    confirmar(ui, texto, || {});
    ui.set_confirmar_sim("Entendi".into());
    ui.set_confirmar_nao("".into());
}

/// Com mudanças por salvar, dizer "feito" enganaria: só os avisos de problema aparecem.
fn escondido(ui: &Principal, texto: &str) -> bool {
    !ui.get_por_salvar().is_empty() && !texto.starts_with("⚠️")
}

/// O resultado de uma gravação. Se falhou, a faixa vermelha fica no alto até dar certo, e o app tenta de novo sozinho.
pub fn salvou(ui: &Principal, erro: Option<&crate::acesso::Erro>) {
    let faltava = !ui.get_por_salvar().is_empty();
    match erro {
        Some(erro) => {
            // o aviso de "feito" pode já estar na tela
            if !ui.get_aviso().starts_with("⚠️") {
                ui.set_aviso_visivel(false);
            }
            ui.set_por_salvar(erro.0.trim_start_matches("⚠️ ").into());
            let fraca = ui.as_weak();
            TENTAR_SALVAR.with(|t| {
                t.start(slint::TimerMode::SingleShot, Duration::from_secs(15), move || {
                    if let Some(ui) = fraca.upgrade() {
                        ui.invoke_salvar_de_novo();
                    }
                });
            });
        }
        None if faltava => {
            TENTAR_SALVAR.with(Timer::stop);
            ui.set_por_salvar("".into());
            avisar(ui, "✅ As mudanças foram salvas");
        }
        None => {}
    }
}

/// Tira o "Desfazer" do aviso na tela.
pub fn sem_volta(ui: &Principal) {
    if ui.get_aviso_rotulo() == DESFAZER {
        AO_AGIR.with(|a| a.borrow_mut().take());
        ui.set_aviso_rotulo("".into());
    }
}

/// Saiu do perfil: a faixa de "não salvou" era dele.
pub fn sem_pendencia(ui: &Principal) {
    TENTAR_SALVAR.with(Timer::stop);
    ui.set_por_salvar("".into());
}

/// Saiu do perfil ou bloqueou: nenhum aviso ou pergunta dele continua valendo.
pub fn esquecer(ui: &Principal) {
    for acao in [&AO_AGIR, &AO_CONFIRMAR, &AO_NEGAR] {
        acao.with(|a| a.borrow_mut().take());
    }
    ui.set_aviso_visivel(false);
    ui.set_confirmar_visivel(false);
}

fn mostrar_aviso(ui: &Principal, texto: &str, ms: u64) {
    ui.set_aviso(texto.into());
    ui.set_aviso_visivel(true);
    let fraca = ui.as_weak();
    TEMPO_AVISO.with(|t| {
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(ms), move || {
            if let Some(ui) = fraca.upgrade() {
                ui.set_aviso_visivel(false);
            }
        });
    });
}

/// Erro ao salvar um formulário: embaixo do campo (`Campo.erro-se`) e no aviso.
pub fn erro_form(ui: &Principal, erro: &str) {
    ui.global::<crate::Form>().set_erro(erro.into());
    avisar(ui, &format!("⚠️ {erro}"));
}

/// Saiu do perfil: fecha o formulário e apaga o que ficou digitado, para não aparecer no próximo perfil.
/// Contas, entradas e comissões já se limpam ao entrar.
pub fn esvaziar_forms(ui: &Principal) {
    fechar_form(ui);
    let cc = ui.global::<crate::Cc>();
    crate::telas::cartoes::limpar_compra(&cc);
    cc.set_data("".into());
    cc.set_nome("".into());
    cc.set_limite("".into());
    cc.set_fecha("".into());
    cc.set_vence("".into());
    let bc = ui.global::<crate::Bc>();
    bc.set_nome("".into());
    bc.set_agencia("".into());
    bc.set_conta("".into());
    bc.set_inicial("0,00".into());
    bc.set_f_nome("".into());
    bc.set_f_doc("".into());
    bc.set_f_banco("".into());
    bc.set_f_agencia("".into());
    bc.set_f_conta("".into());
    crate::telas::transferir::limpar(ui);
    let ap = ui.global::<crate::Ap>();
    ap.set_nome("".into());
    ap.set_meta("".into());
    ap.set_prazo("".into());
    ap.set_abertura("".into());
    ap.set_inicial("".into());
    let px = ui.global::<crate::Px>();
    px.set_nome("".into());
    px.set_chave("".into());
    px.set_banco("".into());
    ui.global::<crate::Cd>().set_novo("".into());
    let lj = ui.global::<crate::Lj>();
    lj.set_nome("".into());
    lj.set_cnpj("".into());
    ui.global::<crate::Gs>().set_aberto("".into());
    let seg = ui.global::<crate::CfSeg>();
    seg.set_senha_atual("".into());
    seg.set_senha_nova("".into());
    seg.set_senha_repete("".into());
    seg.set_senha_rec("".into());
    seg.set_pin_atual("".into());
    seg.set_pin_novo("".into());
    seg.set_pin_repete("".into());
    seg.set_resposta("".into());
    let l = ui.global::<crate::CfLancar>();
    l.set_desc("".into());
    l.set_valor("".into());
    ui.global::<crate::CfCats>().set_chave("".into());
    crate::telas::planejar::limpar(ui);
    crate::telas::detalhe::fechar(ui);
    crate::telas::assinaturas::limpar(&ui.global::<crate::Cx>());
    crate::telas::pedidos::limpar(&ui.global::<crate::Pd>());
    crate::telas::produtos::limpar(&ui.global::<crate::Pr>());
    crate::telas::envio::esvaziar(ui);
}

/// Salvou: fecha a janela do formulário.
pub fn fechar_form(ui: &Principal) {
    let f = ui.global::<crate::Form>();
    f.set_erro("".into());
    f.set_aberto("".into());
}

/// Pergunta antes de uma ação; `sim` só roda se a pessoa confirmar.
pub fn confirmar(ui: &Principal, texto: &str, sim: impl FnOnce() + 'static) {
    AO_CONFIRMAR.with(|c| *c.borrow_mut() = Some(Box::new(sim)));
    AO_NEGAR.with(|c| c.borrow_mut().take());
    ui.set_confirmar_sim("Confirmar".into());
    ui.set_confirmar_nao("Cancelar".into());
    ui.set_confirmar_texto(texto.into());
    ui.set_confirmar_visivel(true);
}

/// Tira o cursor do campo em uso, para ele gravar o que foi digitado, e só então roda `depois`.
pub fn depois_do_campo(ui: &Principal, depois: impl FnOnce(&Principal) + 'static) {
    ui.invoke_focar();
    let fraca = ui.as_weak();
    // o Slint avisa a perda de foco numa volta do laço de eventos em que os relógios rodam primeiro: por isso são dois
    Timer::single_shot(Duration::ZERO, move || {
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = fraca.upgrade() {
                depois(&ui);
            }
        });
    });
}

/// Troca o "Confirmar" da pergunta que acabou de abrir pelo que o botão faz.
pub fn rotulo_sim(ui: &Principal, rotulo: &str) {
    ui.set_confirmar_sim(rotulo.into());
}

/// Duas saídas que fazem algo (ex.: conflito da sincronização). Fechar com Esc ou clicando fora não faz nenhuma.
pub fn escolher(
    ui: &Principal,
    texto: &str,
    (rotulo_sim, sim): (&str, impl FnOnce() + 'static),
    (rotulo_nao, nao): (&str, impl FnOnce() + 'static),
) {
    confirmar(ui, texto, sim);
    AO_NEGAR.with(|c| *c.borrow_mut() = Some(Box::new(nao)));
    ui.set_confirmar_sim(rotulo_sim.into());
    ui.set_confirmar_nao(rotulo_nao.into());
}

/// Liga a resposta do diálogo de confirmação e o botão do aviso (chamado uma vez pelo `main.rs`).
pub fn ligar(ui: &Principal) {
    let fraca = ui.as_weak();
    ui.on_aviso_acao(move || {
        if let Some(ui) = fraca.upgrade() {
            ui.set_aviso_visivel(false);
        }
        // tira antes de rodar: a ação pode mostrar outro aviso
        let acao = AO_AGIR.with(|a| a.borrow_mut().take());
        if let Some(acao) = acao {
            acao();
        }
    });
    let fraca = ui.as_weak();
    ui.on_confirmar_dispensar(move || {
        if let Some(ui) = fraca.upgrade() {
            ui.set_confirmar_visivel(false);
        }
    });
    let fraca = ui.as_weak();
    ui.on_confirmar_resposta(move |sim| {
        if let Some(ui) = fraca.upgrade() {
            ui.set_confirmar_visivel(false);
        }
        // tira os dois antes de rodar: a ação pode abrir outra confirmação
        let (a_sim, a_nao) = (AO_CONFIRMAR.with(|c| c.borrow_mut().take()), AO_NEGAR.with(|c| c.borrow_mut().take()));
        if let Some(acao) = if sim { a_sim } else { a_nao } {
            acao();
        }
    });
}

/// Sons do original (`tocar`): pagar, receber e o aviso do dia.
#[derive(Clone, Copy, Debug)]
pub enum Som {
    Pago,
    Recebido,
    Aviso,
}

/// Um som curto, só com "Sons" ligado nas Configurações (as mesmas notas do original).
pub fn tocar(d: &fc_core::entidades::Dados, som: Som) {
    if !d.cfg.extras.get("sons").and_then(serde_json::Value::as_bool).unwrap_or(false) {
        return;
    }
    crate::sistema::bipar(match som {
        Som::Pago | Som::Recebido => &[523, 784],
        Som::Aviso => &[660, 520],
    });
}
