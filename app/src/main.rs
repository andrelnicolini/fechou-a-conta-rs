//! Fechou a Conta! — app nativo (Slint). Monta a janela, liga navegação, atalhos, busca e serviços comuns, e
//! entrega a janela para cada tela ligar os seus callbacks (`telas::ligar_todas`). Ver ADR 0006.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acesso;
mod arquivos;
mod erros;
mod estado;
#[cfg(debug_assertions)]
mod fotos;
mod icones;
mod icones_dados;
mod leitura;
mod mascara;
mod registro;
mod rotina;
mod servicos;
mod sistema;
mod telas;
mod tema;
mod trabalho;

use std::cell::RefCell;
use std::rc::Rc;

use fc_core::entidades::Dados;
use slint::{ComponentHandle, ModelRc, VecModel};

use estado::{AppEstado, Estado};
use registro::{ATALHOS, Acao, MENU, RELATORIOS};

slint::include_modules!();

fn itens(itens: &[registro::Item]) -> ModelRc<ItemMenu> {
    telas::comum::modelo(
        itens
            .iter()
            .map(|i| ItemMenu {
                tela: i.tela.into(),
                vis: i.vis.into(),
                icone: i.icone.into(),
                rotulo: i.rotulo.into(),
            })
            .collect(),
    )
}

fn montar_menu(ui: &Principal) {
    ui.set_menu(telas::comum::modelo(
        MENU.iter()
            .map(|(titulo, icone, abas)| GrupoMenu {
                titulo: (*titulo).into(),
                icone: (*icone).into(),
                itens: itens(abas),
            })
            .collect(),
    ));
    ui.set_menu_no_alto(i32::try_from(registro::NO_ALTO).unwrap_or(0));
    ui.set_relatorios(itens(&RELATORIOS));
}

/// Copia o estado da navegação para a janela.
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let posicao = |n: usize| i32::try_from(n).unwrap_or(0);
    ui.set_tela(e.tela.into());
    ui.set_vis(e.vis.as_str().into());
    let (grupo, aba) = registro::lugar(e.tela, &e.vis);
    ui.set_grupo(posicao(grupo));
    ui.set_aba(posicao(aba));
    ui.set_relatorio(registro::relatorio(e.tela, &e.vis).map_or(-1, posicao));
    let desligados = e.atalhos_desligados();
    ui.set_botoes(telas::comum::modelo(
        registro::botoes(e.tela, &e.vis)
            .into_iter()
            .map(|(texto, atalho, form)| BotaoTela {
                texto: texto.into(),
                atalho: ATALHOS
                    .iter()
                    .find(|a| a.0 == atalho && !desligados.iter().any(|d| d == a.0))
                    .map_or("", |a| a.1)
                    .into(),
                form: form.into(),
            })
            .collect(),
    ));
    let apelido = e.dados.cfg.extras.get("nome").and_then(serde_json::Value::as_str).filter(|s| !s.is_empty());
    let perfil = e.sessao.as_ref().map(acesso::Sessao::perfil);
    ui.set_nome(apelido.or(perfil).unwrap_or_default().into());
    telas::protegido::vencer(e);
    telas::config::eu::mostrar_topo(ui, e);
    ui.set_hoje(telas::comum::dia_da_semana(e.hoje).into());
    ui.set_mes_rotulo(if registro::tem_mes(e.tela, &e.vis) { e.rotulo_mes() } else { String::new() }.into());
    telas::comum::mostrar_selos(ui, &e.dados);
    ui.global::<Tema>().set_discreto(e.discreto);
    ui.global::<Ac>().set_boas_vindas(e.boas_vindas());
    if e.tela != "config" {
        ui.global::<Cf>().set_busca("".into());
    }
    telas::mostrar(ui, e);
}

/// Nas vistas de lançar (`cad`), a janela do formulário já abre com a tela; na aba Cadastros, primeiro a lista.
fn abrir_cadastro(ui: &Principal, tela: &str, vis: &str) {
    let form = registro::cadastro(tela, vis)
        .filter(|_| vis.ends_with("cad") && MENU[registro::grupo(tela, vis)].0 != registro::CADASTROS)
        .map_or("", |c| c.2);
    ui.global::<Form>().set_aberto(form.into());
}

/// O olho do topo (e o Ctrl+D): esconde ou mostra os valores.
fn ocultar(ui: &Principal, e: &mut AppEstado) {
    e.discreto = !e.discreto;
    servicos::avisar(ui, if e.discreto { "👁️ Valores ocultos (Ctrl+D mostra de novo)" } else { "👁️ Valores à mostra" });
}

fn ligar_navegacao(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_ir_para(move |tela, vis| {
        let Some(ui) = fraca.upgrade() else { return };
        if telas::config::eu::pendente(&ui, &est.borrow().dados) {
            if (tela.as_str(), vis.as_str()) != ("config", "eu") {
                telas::config::eu::perguntar(&ui, &est, move |ui| ui.invoke_ir_para(tela, vis));
            }
            return;
        }
        // trocar de aba também sai da busca das Configurações
        ui.global::<Cf>().set_busca("".into());
        let mut e = est.borrow_mut();
        e.mexeu();
        if e.ir_para(&tela, &vis) {
            // o painel do produto guarda a posição dos itens nas notas: aberto, gravaria por cima de outro
            ui.global::<Gs>().set_aberto("".into());
            mostrar(&ui, &e);
            abrir_cadastro(&ui, &tela, &vis);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Form>().on_cancelar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::esvaziar_forms(&ui);
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_salvar_de_novo(move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::salvou(&ui, est.borrow_mut().salvar().err().as_ref());
    });
    let fraca = ui.as_weak();
    ui.on_navegar(move |tela, vis| {
        if let Some(ui) = fraca.upgrade() {
            servicos::depois_do_campo(&ui, move |ui| ui.invoke_ir_para(tela, vis));
        }
    });
    let fraca = ui.as_weak();
    ui.on_navegar_mes(move |delta| {
        if let Some(ui) = fraca.upgrade() {
            servicos::depois_do_campo(&ui, move |ui| ui.invoke_mudar_mes(delta));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_ocultar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        ocultar(&ui, &mut e);
        mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_mudar_mes(move |delta| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.mexeu();
        e.mudar_mes(delta);
        mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_lancar_frase(move |texto| {
        if let Some(ui) = fraca.upgrade() {
            telas::frase::abrir(&ui, &est.borrow(), &texto);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_buscar(move |texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let r: Vec<ResultadoBusca> = registro::buscar(&texto)
            .into_iter()
            .map(|i| ResultadoBusca {
                tela: i.tela.into(),
                vis: i.vis.into(),
                icone: i.icone.into(),
                rotulo: i.rotulo.into(),
            })
            .chain(telas::frase::resultado(&est.borrow(), &texto))
            .collect();
        ui.set_resultados(ModelRc::new(VecModel::from(r)));
    });
}

fn ligar_atalhos(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.on_tecla(move |tecla, ctrl, alt| {
        let Some(ui) = fraca.upgrade() else { return false };
        // shortcut: só teclas que chegam à janela e cliques de navegação contam como uso (Slint não tem um
        // gancho global de mouse); as telas dos passos 13 chamam `mexeu()` nos próprios eventos
        est.borrow_mut().mexeu();
        let desligados = est.borrow().atalhos_desligados();
        let Some(acao) = registro::atalho(&tecla, ctrl, alt, &desligados) else { return false };
        // pelo mesmo caminho do menu, que pergunta por mudanças não salvas
        if let Some(tela) = match acao {
            Acao::NovaConta => Some("contas"),
            Acao::NovaEntrada => Some("receb"),
            _ => None,
        } {
            ui.invoke_navegar(tela.into(), "cad".into());
            return true;
        }
        let mut e = est.borrow_mut();
        match acao {
            Acao::Buscar | Acao::BuscaDaTela => {
                ui.set_resultados(ModelRc::default());
                ui.set_busca_visivel(true);
            }
            Acao::NovaConta | Acao::NovaEntrada => {}
            Acao::MesAnterior => e.mudar_mes(-1),
            Acao::MesProximo => e.mudar_mes(1),
            Acao::Discreto => ocultar(&ui, &mut e),
            Acao::Cancelar => {
                if !ui.get_busca_visivel() && !ui.get_confirmar_visivel() {
                    return false;
                }
                ui.set_busca_visivel(false);
                ui.set_confirmar_visivel(false);
            }
        }
        mostrar(&ui, &e);
        true
    });
}

fn main() -> Result<(), slint::PlatformError> {
    let abertura = sistema::abertura(std::env::args());
    if !sistema::uma_instancia() {
        return Ok(());
    }
    erros::ligar();
    telas::comprovante::limpar();
    sistema::preparar_desenho()?;
    let ui = Principal::new()?;
    // vazio até a tela de acesso abrir um perfil ou o demo
    let estado: Estado = Rc::new(RefCell::new(AppEstado::novo(Dados::default(), estado::hoje())));
    montar_menu(&ui);
    icones::ligar(&ui);
    telas::comum::ligar_selos(&ui);
    mascara::ligar(&ui);
    mostrar(&ui, &estado.borrow());
    servicos::ligar(&ui);
    ligar_navegacao(&ui, &estado);
    ligar_atalhos(&ui, &estado);
    rotina::ligar_bandeja(&ui, &estado);
    telas::ligar_todas(&ui, &estado);
    tema::ligar(&ui, &estado);
    acesso::tela::ligar(&ui, &estado);
    sistema::atender_chamadas(ui.as_weak());
    // de hora em hora: o aviso do dia e o backup automático (ao entrar, `acesso::tela` já roda os dois)
    let rotina = slint::Timer::default();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rotina.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(3600), move || {
        if let Some(ui) = fraca.upgrade() {
            rotina::rodar(&ui, &est);
        }
    });
    // "Ocultar os valores ao sair da janela"
    let vigia = slint::Timer::default();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    vigia.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(700), move || {
        let (Some(ui), Ok(mut e)) = (fraca.upgrade(), est.try_borrow_mut()) else { return };
        let ligado = e.dados.cfg.extras.get("ocultarAoSair").and_then(serde_json::Value::as_bool) == Some(true);
        if ligado && !e.discreto && sistema::em_outro_programa() {
            e.discreto = true;
            ui.global::<Tema>().set_discreto(true);
        }
    });
    #[cfg(debug_assertions)]
    if fotos::ligar(&ui) {
        return slint::run_event_loop_until_quit();
    }
    // aberto pelo Windows: só o ícone perto do relógio (se ele falhar, abre a janela para não sumir de vez)
    if !abertura.minimizado || sistema::iniciar_bandeja(&ui.as_weak()).is_err() {
        sistema::mostrar_janela(&ui);
    }
    // o X deixa o app perto do relógio
    let fraca = ui.as_weak();
    ui.window().on_close_requested(move || {
        fraca.upgrade().map_or(slint::CloseRequestResponse::HideWindow, |ui| acesso::tela::ao_fechar_janela(&ui))
    });
    slint::run_event_loop_until_quit()
}
