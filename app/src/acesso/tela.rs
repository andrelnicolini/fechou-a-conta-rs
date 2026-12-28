//! Liga a tela de acesso, o cadeado e os botões Sair/Bloquear ao `AppEstado`. Senha e Argon2 rodam fora da thread
//! da interface (`trabalho::em_segundo_plano`); o resultado volta para cá e abre o perfil.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use fc_core::data::data_br;
use fc_core::entidades::Dados;
use secrecy::SecretString;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use super::{
    Antigo, Erro, ResultadoPin, Sessao, backups_antigos, dados_demo, dados_novos, ler_antigo, ler_manifesto,
    nome_valido, pasta_backups_padrao, perfis, raiz, restaurar_backup, senha_valida,
};
use crate::estado::Estado;
use crate::{Ac, PerfilAntigo, Principal, servicos, trabalho};

/// Perfil aberto esperando um passo antes de entrar (escolher a pergunta, ver o relatório da importação).
type Pendente = (Sessao, Dados);

#[derive(Default)]
struct Importacao {
    achados: Vec<Antigo>,
    fila: Vec<Antigo>,
    feitos: usize,
}

thread_local! {
    // o resultado do trabalho em segundo plano volta por closures `Send`: o estado (Rc) fica guardado aqui
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
    static PENDENTE: RefCell<Option<Pendente>> = const { RefCell::new(None) };
    static IMPORTACAO: RefCell<Importacao> = RefCell::new(Importacao::default());
    static JANELA: RefCell<Option<slint::Weak<Principal>>> = const { RefCell::new(None) };
    static RELOGIO: Timer = Timer::default();
    static DESTRAVA: Timer = Timer::default();
}

pub fn estado() -> Estado {
    ESTADO.with(|e| e.borrow().clone().expect("acesso::tela::ligar já rodou"))
}

/// Uma tarefa de fundo quebrou: solta as telas que esperavam por ela e avisa.
pub fn tarefa_falhou() {
    let Some(ui) = JANELA.with(|j| j.borrow().as_ref().and_then(slint::Weak::upgrade)) else { return };
    ui.global::<Ac>().set_ocupado(false);
    ui.global::<crate::CfSeg>().set_ocupado(false);
    ui.global::<crate::Ev>().set_lendo(false);
    servicos::alertar(
        &ui,
        "⚠️ Esta tarefa parou por um erro do app. Os seus dados não mudaram. Tente de novo; se repetir, o lugar do erro está em “erros.txt”, na pasta dos dados.",
    );
}

pub fn ligar(ui: &Principal, inicial: &Estado) {
    ESTADO.with(|e| *e.borrow_mut() = Some(inicial.clone()));
    JANELA.with(|j| *j.borrow_mut() = Some(ui.as_weak()));
    ui.global::<Ac>().set_perguntas(modelo(&fc_vault::pergunta::PERGUNTAS.map(String::from)));
    // o Windows responde rápido, mas sem travar a abertura
    let fraca = ui.as_weak();
    trabalho::em_segundo_plano(crate::sistema::hello::disponivel, move |ok| {
        if let Some(ui) = fraca.upgrade() {
            ui.global::<Ac>().set_hello_disponivel(ok);
        }
    });
    voltar_ao_acesso(ui);
    ligar_entrada(ui);
    ligar_importacao(ui);
    ligar_sessao(ui);
}

/// Entrar, criar perfil, esqueci a senha e demo.
fn ligar_entrada(ui: &Principal) {
    let ac = ui.global::<Ac>();
    let fraca = ui.as_weak();
    ac.on_entrar(move |perfil, senha| {
        let Some(ui) = fraca.upgrade() else { return };
        let senha = SecretString::from(senha.to_string());
        let perfil = perfil.to_string();
        em_segundo_plano(
            &ui,
            move || Sessao::entrar(&raiz(), &perfil, &senha),
            |ui, (s, d)| entrou_ou_migrar(ui, s, d),
        );
    });

    let fraca = ui.as_weak();
    ac.on_criar(move |nome, senha, repete, pergunta, resposta| {
        let Some(ui) = fraca.upgrade() else { return };
        let r = nome_valido(&nome).and_then(|_| senha_valida(&senha, &repete)).and_then(|()| pergunta_valida(pergunta));
        let pergunta = match r {
            Ok(p) => p,
            Err(e) => return ui.global::<Ac>().set_erro(e.0.into()),
        };
        let (nome, senha) = (nome.to_string(), SecretString::from(senha.to_string()));
        let resposta = (pergunta.to_owned(), resposta.to_string());
        em_segundo_plano(
            &ui,
            move || {
                let d = dados_novos();
                Sessao::criar(&raiz(), &nome, &senha, &d, &resposta).map(|s| (s, d))
            },
            |ui, (s, d)| entrou(ui, d, Some(s), false),
        );
    });

    let fraca = ui.as_weak();
    ac.on_restaurar(move || {
        if let Some(ui) = fraca.upgrade() {
            restaurar(&ui);
        }
    });

    let fraca = ui.as_weak();
    ac.on_demo(move || {
        let Some(ui) = fraca.upgrade() else { return };
        // sai do perfil atual (já gravado a cada mudança) e abre os dados de exemplo só em memória
        let hoje = estado().borrow().hoje;
        entrou(&ui, dados_demo(hoje), None, true);
        servicos::avisar(&ui, "🧪 Dados de exemplo: nada aqui é gravado.");
    });
    ligar_recuperacao(ui);
}

/// "Esqueci a senha" (pergunta, Windows Hello ou o código dos perfis antigos) e a troca do código pela pergunta.
fn ligar_recuperacao(ui: &Principal) {
    let ac = ui.global::<Ac>();
    let fraca = ui.as_weak();
    ac.on_recuperar(move |perfil, resposta, senha, repete| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Err(e) = senha_valida(&senha, &repete) {
            return ui.global::<Ac>().set_erro(e.0.into());
        }
        let (perfil, resposta, senha) =
            (perfil.to_string(), resposta.to_string(), SecretString::from(senha.to_string()));
        em_segundo_plano(
            &ui,
            move || Sessao::recuperar(&raiz(), &perfil, &resposta, &senha),
            |ui, (s, d)| {
                entrou_ou_migrar(ui, s, d);
                servicos::avisar(ui, "🔑 Senha trocada.");
            },
        );
    });

    let fraca = ui.as_weak();
    ac.on_recuperar_hello(move |perfil, senha, repete| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Err(e) = senha_valida(&senha, &repete) {
            return ui.global::<Ac>().set_erro(e.0.into());
        }
        let (perfil, senha) = (perfil.to_string(), SecretString::from(senha.to_string()));
        em_segundo_plano(
            &ui,
            move || {
                let ass = crate::sistema::hello::assinar(&perfil, false).map_err(Erro)?;
                Sessao::recuperar_hello(&raiz(), &perfil, &ass, &senha)
            },
            |ui, (s, d)| {
                entrou_ou_migrar(ui, s, d);
                servicos::avisar(ui, "🔑 Senha trocada com o Windows Hello.");
            },
        );
    });

    let fraca = ui.as_weak();
    ac.on_ver_jeitos(move |perfil| {
        let Some(ui) = fraca.upgrade() else { return };
        let ac = ui.global::<Ac>();
        let j = Sessao::jeitos(&raiz(), &perfil).ok();
        ac.set_esqueci_pergunta(j.as_ref().and_then(|j| j.pergunta.clone()).unwrap_or_default().into());
        ac.set_esqueci_hello(j.as_ref().is_some_and(|j| j.hello));
        ac.set_esqueci_codigo(j.as_ref().is_some_and(|j| j.codigo_antigo));
        ac.set_erro(SharedString::new());
    });

    let fraca = ui.as_weak();
    ac.on_migrar(move |pergunta, resposta| {
        let Some(ui) = fraca.upgrade() else { return };
        let ac = ui.global::<Ac>();
        let p = match pergunta_valida(pergunta) {
            Ok(p) => p,
            Err(e) => return ac.set_erro(e.0.into()),
        };
        let r = PENDENTE.with(|x| x.borrow().as_ref().map(|(s, _)| s.definir_pergunta(p, &resposta)));
        match r {
            Some(Ok(())) => {
                if let Some((s, d)) = PENDENTE.with(|x| x.borrow_mut().take()) {
                    entrou(&ui, d, Some(s), false);
                    servicos::avisar(&ui, "🔑 Pergunta secreta salva. O código de recuperação antigo não vale mais.");
                }
            }
            Some(Err(e)) => ac.set_erro(e.0.into()),
            None => {}
        }
    });
}

/// A pasta do último backup do perfil aberto (ou do escolhido na entrada), ou a padrão.
fn pasta_do_backup(ui: &Principal) -> PathBuf {
    let ac = ui.global::<Ac>();
    let escolhido = usize::try_from(ac.get_perfil_atual())
        .ok()
        .and_then(|i| slint::Model::row_data(&ac.get_perfis(), i))
        .map(|p| p.to_string());
    let perfil = estado().borrow().sessao.as_ref().map(|s| s.perfil().to_owned()).or(escolhido);
    perfil
        .and_then(|p| super::ultimo_backup(&raiz().join(p)))
        .and_then(|a| a.parent().map(std::path::Path::to_path_buf))
        .unwrap_or_else(pasta_backups_padrao)
}

/// "Restaurar um backup" (tela de entrada e Configurações › Backup e dados): escolhe o `.fcbak`, confirma, fecha o
/// perfil aberto (com um backup antes), restaura e volta para a entrada com o perfil escolhido.
fn restaurar(ui: &Principal) {
    // só em testes (build de depuração): FC_RESTAURAR é o arquivo, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_RESTAURAR").ok()).flatten();
    let Some(arq) = teste.map(PathBuf::from).or_else(|| {
        rfd::FileDialog::new()
            .set_title("RESTAURAR UM BACKUP")
            .add_filter("Backup do Fechou a Conta", &["fcbak"])
            .set_directory(pasta_do_backup(ui))
            .pick_file()
    }) else {
        return;
    };
    let m = match ler_manifesto(&arq) {
        Ok(m) => m,
        Err(e) => return servicos::avisar(ui, &format!("⚠️ {}", e.0)),
    };
    let quando = chrono::DateTime::parse_from_rfc3339(&m.criado_em).map_or_else(
        |_| m.criado_em.clone(),
        |d| d.with_timezone(&chrono::Local).format("%d/%m/%Y às %H:%M").to_string(),
    );
    let mut txt = format!("Restaurar o backup do perfil “{}” feito em {quando}?", m.perfil);
    if raiz().join(m.perfil.trim()).exists() {
        txt.push_str(" Os dados de agora desse perfil não são apagados: ficam guardados numa pasta à parte.");
    }
    if estado().borrow().sessao.is_some() {
        txt.push_str(" O perfil aberto é fechado (com um backup antes).");
    }
    txt.push_str(" Depois, entre com a senha que o perfil tinha nesse dia (ou use “Esqueci a senha”).");
    let fraca = ui.as_weak();
    servicos::confirmar(ui, &txt, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = estado();
        let aberto = est.borrow().sessao.is_some() || ui.global::<Ac>().get_fase() == "app";
        if aberto {
            let mut e = est.borrow_mut();
            if e.sessao.is_some() {
                // a pasta de antes também fica guardada: um backup que falhe aqui não perde nada
                let _ = crate::telas::config::dados::fazer_mantendo(&mut e, 500);
            }
            if let Err(erro) = e.salvar() {
                return servicos::avisar(&ui, &format!("⚠️ {}", erro.0));
            }
            e.fechar();
        }
        let r = restaurar_backup(&raiz(), &arq);
        voltar_ao_acesso(&ui);
        let ac = ui.global::<Ac>();
        match r {
            Ok(nome) => {
                let lista = perfis(&raiz());
                let i = lista.iter().position(|p| *p == nome).unwrap_or(0);
                ac.set_vista("entrar".into());
                ac.set_perfil_atual(i32::try_from(i).unwrap_or(0));
                ac.set_info(
                    format!("🕰️ Backup de {quando} restaurado. Entre com a senha que “{nome}” tinha nesse dia (ou use “Esqueci a senha”).")
                        .into(),
                );
            }
            Err(erro) => ac.set_erro(erro.0.into()),
        }
    });
}

/// Trazer perfis do app antigo (cada um com senha e pergunta secreta novas).
fn ligar_importacao(ui: &Principal) {
    let ac = ui.global::<Ac>();
    let fraca = ui.as_weak();
    ac.on_procurar_antigos(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let pasta = fc_legacy::descobrir::pasta_padrao().unwrap_or_else(|| PathBuf::from("."));
        let achados = backups_antigos(&pasta);
        let linhas: Vec<PerfilAntigo> = achados
            .iter()
            .map(|a| PerfilAntigo {
                rotulo: a.perfil.clone().unwrap_or_else(|| "Backup sem nome de perfil".into()).into(),
                detalhe: format!(
                    "{} · {}",
                    a.quando.map_or_else(
                        || "data desconhecida".into(),
                        |q| format!("Backup de {} às {}", data_br(q.date()), q.format("%H:%M"))
                    ),
                    a.caminho.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                )
                .into(),
                marcado: true,
            })
            .collect();
        IMPORTACAO.with(|i| *i.borrow_mut() = Importacao { achados, ..Importacao::default() });
        let ac = ui.global::<Ac>();
        ac.set_pasta_antiga(pasta.display().to_string().into());
        ac.set_antigos(ModelRc::new(VecModel::from(linhas)));
        ac.set_procurou(true);
        ac.set_erro(SharedString::new());
    });

    let fraca = ui.as_weak();
    ac.on_importar_escolhidos(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let ac = ui.global::<Ac>();
        let marcados: Vec<bool> = slint::Model::iter(&ac.get_antigos()).map(|a| a.marcado).collect();
        let vazio = IMPORTACAO.with(|i| {
            let mut i = i.borrow_mut();
            i.fila = i.achados.iter().zip(&marcados).filter(|(_, m)| **m).map(|(a, _)| a.clone()).collect();
            i.feitos = 0;
            i.fila.is_empty()
        });
        if vazio {
            return ac.set_erro("Marque pelo menos um perfil.".into());
        }
        proximo_importado(&ui);
    });

    let fraca = ui.as_weak();
    ac.on_importar_criar(move |nome, senha, repete, pergunta, resposta| {
        let Some(ui) = fraca.upgrade() else { return };
        let r = nome_valido(&nome).and_then(|_| senha_valida(&senha, &repete)).and_then(|()| pergunta_valida(pergunta));
        let pergunta = match r {
            Ok(p) => p,
            Err(e) => return ui.global::<Ac>().set_erro(e.0.into()),
        };
        let Some(antigo) = IMPORTACAO.with(|i| i.borrow().fila.first().cloned()) else { return };
        let (nome, senha) = (nome.to_string(), SecretString::from(senha.to_string()));
        let resposta = (pergunta.to_owned(), resposta.to_string());
        em_segundo_plano(
            &ui,
            move || {
                let (d, rel) = ler_antigo(&antigo.caminho)?;
                Sessao::criar(&raiz(), &nome, &senha, &d, &resposta).map(|s| (s, d, rel.to_string()))
            },
            |ui, (s, d, rel)| {
                IMPORTACAO.with(|i| {
                    let mut i = i.borrow_mut();
                    i.fila.remove(0);
                    i.feitos += 1;
                });
                mostrar_relatorio(ui, (s, d), &rel);
            },
        );
    });

    let fraca = ui.as_weak();
    ac.on_relatorio_ok(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let Some((s, d)) = PENDENTE.with(|p| p.borrow_mut().take()) else { return };
        if IMPORTACAO.with(|i| i.borrow().fila.is_empty()) {
            entrou(&ui, d, Some(s), false);
        } else {
            // o perfil anterior já está gravado; abre o último da fila no fim
            drop(s);
            proximo_importado(&ui);
        }
    });
}

/// Grava o que falta (o app já grava a cada mudança) e mostra a faixa vermelha se não deu.
fn guardar(ui: &Principal) -> Result<(), Erro> {
    let r = estado().borrow_mut().salvar();
    servicos::salvou(ui, r.as_ref().err());
    r
}

/// Sai do perfil: manda o que falta ao tablet, tira a chave da memória e volta à tela de entrada.
fn deixar(ui: &Principal) {
    let est = estado();
    crate::telas::config::sync::enviar_pendente(ui, &est);
    est.borrow_mut().fechar();
    crate::telas::comprovante::limpar();
    voltar_ao_acesso(ui);
}

/// "Sair": grava, e se não der, pergunta.
fn sair(ui: &Principal) {
    crate::telas::cadastros::terminar(ui);
    let Err(e) = guardar(ui) else { return deixar(ui) };
    let fraca = ui.as_weak();
    let txt = format!("⚠️ {}\n\nSair mesmo assim? O que não foi salvo se perde.", e.0);
    servicos::confirmar(ui, &txt, move || {
        if let Some(ui) = fraca.upgrade() {
            deixar(&ui);
        }
    });
    servicos::rotulo_sim(ui, "Sair sem salvar");
}

/// O X da janela: o app fica perto do relógio. Com PIN ele bloqueia; sem PIN, sai do perfil. Com algo por salvar ou um
/// formulário aberto, pergunta antes.
pub fn ao_fechar_janela(ui: &Principal) -> slint::CloseRequestResponse {
    if ui.global::<Ac>().get_fase() != "app" {
        recolher(ui);
        return slint::CloseRequestResponse::HideWindow;
    }
    // `recolher` esconde a janela quando tudo estiver gravado
    servicos::depois_do_campo(ui, |ui| {
        crate::telas::cadastros::terminar(ui);
        let pergunta = match guardar(ui) {
            Err(e) => Some(format!("⚠️ {}\n\nFechar mesmo assim? O que não foi salvo se perde.", e.0)),
            Ok(()) if !ui.global::<crate::Form>().get_aberto().is_empty() => {
                Some("Há um formulário aberto que ainda não foi salvo. Fechar mesmo assim?".into())
            }
            Ok(()) => None,
        };
        let Some(txt) = pergunta else { return recolher(ui) };
        let fraca = ui.as_weak();
        servicos::confirmar(ui, &txt, move || {
            if let Some(ui) = fraca.upgrade() {
                recolher(&ui);
            }
        });
        servicos::rotulo_sim(ui, "Fechar");
    });
    slint::CloseRequestResponse::KeepWindowShown
}

/// Esconde a janela e deixa o ícone perto do relógio. Se o Windows não deixar pôr o ícone, fecha o app de vez.
fn recolher(ui: &Principal) {
    let est = estado();
    if est.borrow().sessao.is_some() && ui.global::<Ac>().get_fase() == "app" {
        let primeira = {
            let mut e = est.borrow_mut();
            let nova = e.dados.cfg.extras.insert("avisoBandeja".into(), true.into()).is_none();
            nova && e.salvar().is_ok()
        };
        if primeira {
            let _ = crate::sistema::notificar(
                "Fechou a Conta!",
                "O app continua aqui, perto do relógio, para avisar dos vencimentos. Para encerrar: botão direito no ícone › Sair.",
                ui.as_weak(),
            );
        }
    }
    if est.borrow().sessao.as_ref().is_some_and(Sessao::tem_pin) {
        crate::telas::config::sync::enviar_pendente(ui, &est);
        bloquear(ui);
    } else {
        deixar(ui);
    }
    if crate::sistema::iniciar_bandeja(&ui.as_weak()).is_err() {
        let _ = slint::quit_event_loop();
    }
    let _ = ui.hide();
}

/// Sair, bloquear, desbloquear com PIN e bloqueio por inatividade.
fn ligar_sessao(ui: &Principal) {
    let ac = ui.global::<Ac>();
    let fraca = ui.as_weak();
    ac.on_sair(move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::depois_do_campo(&ui, sair);
    });

    ac.on_hora(|| chrono::Local::now().format("%H:%M").to_string().into());
    let fraca = ui.as_weak();
    ac.on_pedir_sair(move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::depois_do_campo(&ui, |ui| {
            if crate::telas::config::eu::pendente(ui, &estado().borrow().dados) {
                return crate::telas::config::eu::perguntar(ui, &estado(), sair);
            }
            let fraca = ui.as_weak();
            servicos::confirmar(ui, "Sair do perfil e voltar à tela de entrada?", move || {
                if let Some(ui) = fraca.upgrade() {
                    sair(&ui);
                }
            });
            servicos::rotulo_sim(ui, "Sair");
        });
    });

    let fraca = ui.as_weak();
    ac.on_bloquear(move || {
        if let Some(ui) = fraca.upgrade() {
            servicos::depois_do_campo(&ui, bloquear);
        }
    });

    let fraca = ui.as_weak();
    ac.on_desbloquear(move |pin| {
        let Some(ui) = fraca.upgrade() else { return };
        let est = estado();
        let r = {
            let mut e = est.borrow_mut();
            let e = &mut *e;
            let sessao = e.sessao.as_ref();
            e.trava_pin.tentar(Instant::now(), || sessao.is_some_and(|s| s.pin_confere(&pin)))
        };
        let ac = ui.global::<Ac>();
        match r {
            ResultadoPin::Certo => {
                est.borrow_mut().mexeu();
                ac.set_pin_erro(SharedString::new());
                ac.set_fase("app".into());
                crate::tema::atualizar(&ui, &est.borrow().dados.cfg.extras);
                // enquanto estava bloqueado o dia pode ter virado
                crate::mostrar(&ui, &est.borrow());
                ui.invoke_focar();
                crate::rotina::atender_pedido(&ui, &est);
                crate::telas::saldos::perguntar(&ui, &est);
            }
            ResultadoPin::Errado => ac.set_pin_erro("PIN incorreto.".into()),
            ResultadoPin::Espere(s) => {
                ac.set_pin_erro(format!("Muitas tentativas. Aguarde {s} segundos.").into());
                ac.set_travado(true);
                let fraca = ui.as_weak();
                DESTRAVA.with(|t| {
                    t.start(TimerMode::SingleShot, Duration::from_secs(s), move || {
                        if let Some(ui) = fraca.upgrade() {
                            let ac = ui.global::<Ac>();
                            ac.set_travado(false);
                            ac.set_pin_erro(SharedString::new());
                        }
                    });
                });
            }
        }
    });

    // bloqueio por inatividade (o original confere a cada 20 s)
    let fraca = ui.as_weak();
    RELOGIO.with(|t| {
        t.start(TimerMode::Repeated, Duration::from_secs(20), move || {
            let Some(ui) = fraca.upgrade() else { return };
            if ui.global::<Ac>().get_fase() == "app" && estado().borrow().deve_bloquear(Instant::now()) {
                bloquear(&ui);
            }
            virou_o_dia(&ui);
            crate::tema::acompanhar(&ui, &estado().borrow().dados.cfg.extras);
            if crate::telas::protegido::vencer(&estado().borrow()) {
                crate::telas::config::eu::vencer(&ui, &estado().borrow());
                crate::mostrar(&ui, &estado().borrow());
            }
            // e o backup automático no intervalo escolhido (o original confere de hora em hora)
            if ui.global::<Ac>().get_fase() == "app" {
                crate::telas::config::dados::automatico(&ui, &mut estado().borrow_mut());
            }
        });
    });
}

/// O app ficou aberto de um dia para o outro: as telas passam a contar de hoje e, no dia 1º, pede os saldos. Com um
/// formulário aberto espera, para não mexer no que está sendo digitado.
fn virou_o_dia(ui: &Principal) {
    let (est, hoje) = (estado(), crate::estado::hoje());
    if est.borrow().hoje == hoje || !ui.global::<crate::Form>().get_aberto().is_empty() {
        return;
    }
    est.borrow_mut().hoje = hoje;
    if ui.global::<Ac>().get_fase() == "app" {
        crate::mostrar(ui, &est.borrow());
        crate::telas::saldos::perguntar(ui, &est);
    }
}

/// Roda `tarefa` em outra thread com a tela em "ocupado"; o erro volta como texto na tela de acesso.
fn em_segundo_plano<T: Send + 'static>(
    ui: &Principal,
    tarefa: impl FnOnce() -> Result<T, Erro> + Send + 'static,
    depois: impl FnOnce(&Principal, T) + Send + 'static,
) {
    let ac = ui.global::<Ac>();
    if ac.get_ocupado() {
        return;
    }
    ac.set_ocupado(true);
    ac.set_erro(SharedString::new());
    let fraca = ui.as_weak();
    trabalho::em_segundo_plano(tarefa, move |r| {
        let Some(ui) = fraca.upgrade() else { return };
        ui.global::<Ac>().set_ocupado(false);
        match r {
            Ok(v) => depois(&ui, v),
            Err(e) => ui.global::<Ac>().set_erro(e.0.into()),
        }
    });
}

fn mostrar_relatorio(ui: &Principal, pendente: Pendente, relatorio: &str) {
    PENDENTE.with(|p| *p.borrow_mut() = Some(pendente));
    let ac = ui.global::<Ac>();
    ac.set_relatorio(relatorio.into());
    ac.set_perfis(modelo(&perfis(&raiz())));
    ac.set_vista("relatorio".into());
}

/// A pergunta escolhida na lista (−1: nenhuma).
fn pergunta_valida(i: i32) -> Result<&'static str, Erro> {
    usize::try_from(i)
        .ok()
        .and_then(|i| fc_vault::pergunta::PERGUNTAS.get(i).copied())
        .ok_or_else(|| Erro("Escolha a pergunta secreta.".into()))
}

/// Perfil do código de recuperação: antes de entrar, escolhe a pergunta secreta.
fn entrou_ou_migrar(ui: &Principal, s: Sessao, d: Dados) {
    if s.jeitos_atuais().is_ok_and(|j| j.pergunta.is_none()) {
        PENDENTE.with(|p| *p.borrow_mut() = Some((s, d)));
        let ac = ui.global::<Ac>();
        ac.set_erro(SharedString::new());
        ac.set_pergunta_atual(0);
        ac.set_vista("migrar".into());
    } else {
        entrou(ui, d, Some(s), false);
    }
}

/// Uma vez por perfil, oferece ligar o Windows Hello (se o Windows tem e o perfil ainda não ligou). `true` se ofereceu.
fn oferecer_hello(ui: &Principal, e: &mut crate::estado::AppEstado) -> bool {
    if e.demo || !ui.global::<Ac>().get_hello_disponivel() || e.dados.cfg.extras.get("helloOferecido").is_some() {
        return false;
    }
    if e.sessao.as_ref().is_none_or(|s| s.jeitos_atuais().map_or(true, |j| j.hello)) {
        return false;
    }
    e.dados.cfg.extras.insert("helloOferecido".into(), true.into());
    servicos::salvou(ui, e.salvar().err().as_ref());
    let fraca = ui.as_weak();
    servicos::avisar_com(ui, "🔐 Quer usar o Windows Hello se esquecer a senha?", "Ligar", move || {
        if let Some(ui) = fraca.upgrade() {
            crate::telas::config::seguranca::ligar_hello(&ui);
        }
    });
    true
}

fn proximo_importado(ui: &Principal) {
    let (proximo, feitos, total) = IMPORTACAO.with(|i| {
        let i = i.borrow();
        (i.fila.first().cloned(), i.feitos, i.feitos + i.fila.len())
    });
    let Some(a) = proximo else { return };
    let ac = ui.global::<Ac>();
    let nome = a.perfil.unwrap_or_else(|| "Principal".into());
    ac.set_importar_titulo(format!("Perfil \"{nome}\" ({} de {total})", feitos + 1).into());
    ac.set_importar_nome(nome.into());
    ac.set_erro(SharedString::new());
    ac.set_vista("importar-senha".into());
}

/// Abre o perfil (ou o demo) na janela principal.
fn entrou(ui: &Principal, dados: Dados, sessao: Option<Sessao>, demo: bool) {
    let est = estado();
    let mut e = est.borrow_mut();
    e.abrir(dados, sessao, demo);
    let ac = ui.global::<Ac>();
    ac.set_em_demo(demo);
    ac.set_perfil(e.sessao.as_ref().map_or("", Sessao::perfil).into());
    ac.set_tem_pin(e.sessao.as_ref().is_some_and(Sessao::tem_pin));
    ac.set_relatorio(SharedString::new());
    ac.set_fase("app".into());
    ac.set_vista("entrar".into());
    crate::tema::atualizar(ui, &e.dados.cfg.extras);
    crate::telas::contas::reiniciar();
    crate::telas::receb::reiniciar();
    crate::telas::comissoes::reiniciar();
    crate::mostrar(ui, &e);
    crate::telas::config::dados::ao_entrar();
    // backup automático "ao abrir o app" (se o último tem mais de backupHoras)
    crate::telas::config::dados::automatico(ui, &mut e);
    // e o PDF do mês que passou, se o "Relatório automático" está ligado
    crate::telas::config::relatorios::automatico(ui, &mut e);
    // e o aviso do dia, se já deu o horário
    crate::rotina::avisar(ui, &mut e);
    // e, uma vez, o Windows Hello para recuperar a senha
    // (ou a segunda cópia do backup na nuvem: um convite de cada vez)
    if !oferecer_hello(ui, &mut e) {
        crate::telas::config::dados::oferecer_segunda(ui, &e);
    }
    let ilegiveis = e.sessao.as_ref().map_or(0, |s| s.ilegiveis);
    drop(e);
    // e o que foi pedido no ícone perto do relógio
    crate::rotina::atender_pedido(ui, &est);
    // se o tablet gravou algo mais novo na pasta da sincronização, oferece carregar
    crate::telas::config::sync::ao_entrar(ui, &est);
    // e as novidades, na primeira vez numa versão nova
    crate::telas::config::ajuda::ao_entrar(ui, &est);
    // e se há versão nova (uma vez por dia)
    crate::telas::config::ajuda::checar_versao(ui, &est.borrow(), false);
    ui.invoke_focar();
    // nos primeiros dias do mês, a janela para digitar os saldos do mês que acabou
    crate::telas::saldos::perguntar(ui, &est);
    if ilegiveis > 0 {
        servicos::alertar(
            ui,
            &format!(
                "⚠️ {ilegiveis} registro(s) estavam estragados e não puderam ser lidos. O resto abriu normalmente. Eles ficaram guardados à parte; se faltar alguma conta, restaure um backup em Configurações › Backup."
            ),
        );
    }
}

fn bloquear(ui: &Principal) {
    crate::telas::cadastros::terminar(ui);
    let e = estado();
    let e = e.borrow();
    if !e.sessao.as_ref().is_some_and(Sessao::tem_pin) {
        return;
    }
    let ac = ui.global::<Ac>();
    ac.set_ola(e.primeiro_nome().map_or_else(|| "Sessão bloqueada".into(), |n| format!("Olá, {n}")).into());
    ac.set_pin_erro(SharedString::new());
    recolher_janelas(ui);
    ac.set_fase("cadeado".into());
    crate::tema::atualizar(ui, &e.dados.cfg.extras);
}

/// Nenhuma pergunta, aviso ou janela do perfil fica por cima da tela de entrada ou do cadeado.
fn recolher_janelas(ui: &Principal) {
    servicos::esquecer(ui);
    crate::telas::protegido::esquecer(ui);
    crate::telas::pagar::fechar(ui);
    crate::telas::extrato::fechar_previa(ui);
    ui.set_busca_visivel(false);
}

pub(crate) fn voltar_ao_acesso(ui: &Principal) {
    recolher_janelas(ui);
    servicos::sem_pendencia(ui);
    let lista = perfis(&raiz());
    let ac = ui.global::<Ac>();
    // "Criar outro perfil" sai já pedindo a vista de criar
    let criar = ac.get_vista() == "criar";
    ac.set_vista(
        if lista.is_empty() {
            "inicio"
        } else if criar {
            "criar"
        } else {
            "entrar"
        }
        .into(),
    );
    ac.set_perfis(modelo(&lista));
    ac.set_perfil_atual(0);
    ac.set_erro(SharedString::new());
    ac.set_info(SharedString::new());
    ac.set_em_demo(false);
    ac.set_tem_pin(false);
    ac.set_boas_vindas(false);
    servicos::esvaziar_forms(ui);
    // as telas ficam vazias: nem escondido sobra valor ou nome do perfil que saiu
    crate::mostrar(ui, &estado().borrow());
    ac.set_fase("acesso".into());
    crate::tema::atualizar(ui, &fc_core::entidades::Extras::new());
}

fn modelo(v: &[String]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.iter().map(SharedString::from).collect::<Vec<_>>()))
}
