//! Configurações › App e ajuda: "🧭 Ajuda" — o tour guiado (`iniciarTour`), as novidades da versão
//! (`mostrarNovidades`, também sozinhas ao entrar numa versão nova) e "Mostrar de novo os avisos dispensados".
//! Procurar versão nova e abrir com o Windows são do passo 14.

use std::rc::Rc;

use fc_import::versao::Instalador;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::gravar;
use crate::{CfAjuda, Form, Principal, servicos};

pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

/// `NOVIDADES` desta versão.
const NOVIDADES: [&str; 3] = [
    "📄 O PDF do fechamento não trava mais o app na hora de salvar. Vale para todos os PDFs e planilhas.",
    "📁 Escolher um arquivo, uma foto ou uma pasta também não prende mais a tela.",
    "⏳ O PDF é montado depois que você escolhe onde salvar, e um aviso mostra quando fica pronto.",
];

/// `TOUR`, sem destacar a parte da tela: um quadro por passo, começando no Dashboard.
const TOUR: [(&str, &str); 7] = [
    ("Barra ao lado", "Cada nome abre uma parte do app. Quando ela tem mais de uma tela, as abas ficam no alto."),
    (
        "No alto da tela",
        "O dia de hoje e, nas telas que precisam, o mês (nas setas ou com Alt + ← / →). À direita: buscar, ocultar os valores e trocar entre claro e escuro.",
    ),
    ("Para fazer hoje", "No Dashboard, o que precisa de atenção hoje: contas vencendo, orçamento, saldo baixo."),
    ("Meu Movimento", "Tudo o que entra e sai no mês. Os botões Entrada e Saída lançam; os totais ficam embaixo."),
    ("Planejamento", "O calendário do mês, o saldo previsto dia a dia e as dívidas."),
    ("Lançar", "Os botões de raio do Dashboard lançam um favorito com 1 clique (crie em Configurações › Lançamentos)."),
    ("Busca", "Ctrl + K procura em tudo. Este tour fica em Configurações › App."),
];

fn ver_pagina(ui: &slint::Weak<Principal>, pagina: String) {
    if let Some(ui) = ui.upgrade() {
        crate::arquivos::abrir(&ui, pagina);
    }
}

fn tour_passo(ui: &Principal, estado: &Estado, i: usize) {
    let Some((tit, txt)) = TOUR.get(i) else {
        let mut e = estado.borrow_mut();
        e.dados.cfg.extras.insert("tourFeito".into(), true.into());
        gravar(ui, &mut e);
        servicos::avisar(ui, "🧭 Tour concluído");
        return;
    };
    let texto = format!("{} de {}\n\n{tit}\n{txt}", i + 1, TOUR.len());
    let proximo = if i + 1 < TOUR.len() { "Próximo" } else { "Concluir" };
    let (fraca, est) = (ui.as_weak(), Rc::clone(estado));
    let (fraca2, est2) = (ui.as_weak(), Rc::clone(estado));
    servicos::escolher(
        ui,
        &texto,
        (proximo, move || {
            if let Some(ui) = fraca.upgrade() {
                tour_passo(&ui, &est, i + 1);
            }
        }),
        // "Sair" também conta como feito, como no original
        ("Sair", move || {
            if let Some(ui) = fraca2.upgrade() {
                tour_passo(&ui, &est2, TOUR.len());
            }
        }),
    );
}

fn tour(ui: &Principal, estado: &Estado) {
    ui.invoke_ir_para("painel".into(), "".into());
    tour_passo(ui, estado, 0);
}

fn novidades(ui: &Principal, estado: &Estado) {
    let lista: Vec<String> = NOVIDADES.iter().map(|n| format!("• {n}")).collect();
    let texto = format!("✨ Novidades da versão {VERSAO}\n\n{}", lista.join("\n\n"));
    let (fraca, est) = (ui.as_weak(), Rc::clone(estado));
    servicos::escolher(
        ui,
        &texto,
        ("🧭 Fazer o tour", move || {
            if let Some(ui) = fraca.upgrade() {
                tour(&ui, &est);
            }
        }),
        ("Fechar", || {}),
    );
}

/// As novidades sozinhas ao entrar numa versão nova (só com lançamentos, fora dos dados de exemplo e se a
/// opção "novidades" está ligada). Marca a versão como vista de qualquer jeito.
fn mostrar_ao_entrar(e: &mut AppEstado) -> Option<bool> {
    if e.demo || e.dados.cfg.extras.get("versaoVista").and_then(Value::as_str) == Some(VERSAO) {
        return None;
    }
    let ligada = e.dados.cfg.extras.get("novidades").and_then(Value::as_bool).unwrap_or(true);
    let tem = !e.dados.contas.is_empty() || !e.dados.receb.is_empty();
    e.dados.cfg.extras.insert("versaoVista".into(), VERSAO.into());
    Some(ligada && tem)
}

/// Ao entrar no app (depois de abrir o perfil).
pub fn ao_entrar(ui: &Principal, estado: &Estado) {
    // a sincronização pode ter aberto uma pergunta: as novidades ficam para a próxima entrada
    if ui.get_confirmar_visivel() {
        return;
    }
    let mostrar = {
        let mut e = estado.borrow_mut();
        let m = mostrar_ao_entrar(&mut e);
        if m.is_some() {
            gravar(ui, &mut e);
        }
        m == Some(true)
    };
    if mostrar {
        novidades(ui, estado);
    }
}

pub fn mostrar(ui: &Principal, _e: &AppEstado) {
    let c = ui.global::<CfAjuda>();
    c.set_versao(texto_versao().into());
    c.set_com_windows(crate::sistema::com_windows());
}

thread_local! {
    /// A versão nova achada no GitHub (para "Versão instalada: X · nova: Y").
    static NOVA: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn texto_versao() -> String {
    NOVA.with(|n| match &*n.borrow() {
        Some(v) => format!("Versão instalada: {VERSAO} · nova: {v}"),
        None => format!("Versão instalada: {VERSAO}"),
    })
}

/// `checarAtualizacao`: sempre que o app abre, sem clicar em nada, ou pelo botão. A versão achada só é oferecida uma vez
/// até o app ser fechado.
pub fn checar_versao(ui: &Principal, e: &AppEstado, manual: bool) {
    let ligado = e.dados.cfg.extras.get("checarAtualizacao").and_then(Value::as_bool).unwrap_or(true);
    if !manual && (e.demo || !ligado || NOVA.with(|n| n.borrow().is_some())) {
        return;
    }
    let fraca = ui.as_weak();
    crate::trabalho::em_segundo_plano(fc_import::versao::ultima, move |r| {
        let Some(ui) = fraca.upgrade() else { return };
        match r {
            Ok(Some(p)) if fc_import::versao::maior(&p.versao, VERSAO) => {
                NOVA.with(|n| *n.borrow_mut() = Some(p.versao.clone()));
                // o endereço vem da internet: só abre a página deste projeto
                let pagina = if p.pagina.starts_with("https://github.com/andrelnicolini/") {
                    p.pagina
                } else {
                    "https://github.com/andrelnicolini/fechou-a-conta-rs/releases".into()
                };
                // na compilação de testes não: instalaria a versão publicada no computador de quem programa
                if let Some(i) = p.instalador.filter(|_| cfg!(not(debug_assertions))) {
                    quando_livre(&ui, move |ui| perguntar_atualizar(ui, &p.versao, pagina, i));
                } else {
                    let texto = format!("✨ Versão {} disponível (você tem a {VERSAO})", p.versao);
                    let fraca = ui.as_weak();
                    servicos::avisar_com(&ui, &texto, "Ver", move || ver_pagina(&fraca, pagina));
                }
            }
            Ok(_) if manual => servicos::avisar(&ui, &format!("✅ Você já tem a versão mais nova ({VERSAO})")),
            Err(_) if manual => servicos::avisar(&ui, "Não consegui consultar o GitHub agora. Confira a internet."),
            _ => {}
        }
        ui.global::<CfAjuda>().set_versao(texto_versao().into());
    });
}

/// Espera a pessoa fechar a janela ou a pergunta que está aberta (ou voltar ao perfil) para então rodar `f`.
fn quando_livre(ui: &Principal, f: impl FnOnce(&Principal) + 'static) {
    let com_perfil = crate::acesso::tela::estado().borrow().sessao.is_some();
    if com_perfil && !ui.get_confirmar_visivel() && ui.global::<Form>().get_aberto().is_empty() {
        return f(ui);
    }
    let fraca = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(2), move || {
        if let Some(ui) = fraca.upgrade() {
            quando_livre(&ui, f);
        }
    });
}

/// Pergunta no centro do app, baixa, confere, faz um backup, fecha o app e abre o instalador, que o abre de novo no fim.
pub fn perguntar_atualizar(ui: &Principal, versao: &str, pagina: String, i: Instalador) {
    let texto = format!(
        "✨ Versão {versao} disponível (você tem a {VERSAO}). Instalar agora?\n\nO app baixa {} MB do GitHub, confere se o arquivo é o publicado, faz um backup, fecha, instala e abre de novo. Os seus dados continuam.",
        i.tamanho / 1_000_000 + 1
    );
    let fraca = ui.as_weak();
    servicos::confirmar(ui, &texto, move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::avisar(&ui, "⬇️ Baixando a versão nova. Pode continuar usando o app.");
        let msi = std::env::temp_dir().join("FechouAConta-atualizar.msi");
        let destino = msi.clone();
        crate::trabalho::em_segundo_plano(
            move || fc_import::versao::baixar(&i, &destino),
            move |r| {
                let Some(ui) = fraca.upgrade() else { return };
                let est = crate::acesso::tela::estado();
                // quem saiu do perfil enquanto baixava não tem mais nada aberto para guardar
                let r = r.and_then(|()| {
                    let mut e = est.borrow_mut();
                    if e.sessao.is_some() { super::dados::fazer(&mut e).map(drop).map_err(|e| e.0) } else { Ok(()) }
                });
                if let Err(erro) = r.and_then(|()| crate::sistema::instalar(&msi)) {
                    let texto = format!("⚠️ Não atualizei: {}.", erro.trim_end_matches('.'));
                    return servicos::avisar_com(&ui, &texto, "Ver", move || ver_pagina(&fraca, pagina));
                }
                let _ = slint::quit_event_loop();
            },
        );
    });
    servicos::rotulo_sim(ui, "Baixar e instalar");
    ui.set_confirmar_nao("Agora não".into());
}

/// `iniciarMin` ligada?
pub fn iniciar_min(e: &AppEstado) -> bool {
    e.dados.cfg.extras.get("iniciarMin").and_then(Value::as_bool).unwrap_or(false)
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfAjuda>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_procurar_versao(move || {
        if let Some(ui) = fraca.upgrade() {
            checar_versao(&ui, &est.borrow(), true);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_mudar_com_windows(move |ligar| {
        let Some(ui) = fraca.upgrade() else { return };
        let r = crate::sistema::abrir_com_windows(ligar, iniciar_min(&est.borrow()));
        ui.global::<CfAjuda>().set_com_windows(crate::sistema::com_windows());
        match r {
            Ok(()) if ligar => servicos::avisar(&ui, "🚀 O app vai abrir quando o computador ligar"),
            Ok(()) => servicos::avisar(&ui, "O app não abre mais sozinho"),
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ O Windows não deixou: {erro}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_tour(move || {
        if let Some(ui) = fraca.upgrade() {
            tour(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_novidades(move || {
        if let Some(ui) = fraca.upgrade() {
            novidades(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_reiniciar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        for k in ["resumoSemana", "versaoVista", "tourFeito"] {
            e.dados.cfg.extras.remove(k);
        }
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "🔄 O resumo da semana, as novidades e o tour voltam a aparecer");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn novidades_so_uma_vez_e_so_com_lancamentos() {
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut e = AppEstado::novo(crate::acesso::dados_novos(), hoje);
        assert_eq!(mostrar_ao_entrar(&mut e), Some(false), "sem lançamentos: só marca como vista");
        assert_eq!(mostrar_ao_entrar(&mut e), None, "já vista");
        e.dados.cfg.extras.remove("versaoVista");
        e.dados.contas.push(fc_core::entidades::Conta::nova(
            fc_core::id::Id("c".into()),
            "Luz".into(),
            fc_core::dinheiro::Centavos(100),
            hoje,
        ));
        assert_eq!(mostrar_ao_entrar(&mut e), Some(true));
        e.dados.cfg.extras.insert("versaoVista".into(), "0.0.1".into());
        e.dados.cfg.extras.insert("novidades".into(), false.into());
        assert_eq!(mostrar_ao_entrar(&mut e), Some(false), "opção desligada");
    }
}
