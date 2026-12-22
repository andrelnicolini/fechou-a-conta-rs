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

/// Perfil criado esperando o "Anotei o código" para abrir.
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
    static RELOGIO: Timer = Timer::default();
    static DESTRAVA: Timer = Timer::default();
}

pub fn estado() -> Estado {
    ESTADO.with(|e| e.borrow().clone().expect("acesso::tela::ligar já rodou"))
}

pub fn ligar(ui: &Principal, inicial: &Estado) {
    ESTADO.with(|e| *e.borrow_mut() = Some(inicial.clone()));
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
            |ui, (s, d)| entrou(ui, d, Some(s), false),
        );
    });

    let fraca = ui.as_weak();
    ac.on_criar(move |nome, senha, repete| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Err(e) = nome_valido(&nome).and_then(|_| senha_valida(&senha, &repete)) {
            return ui.global::<Ac>().set_erro(e.0.into());
        }
        let (nome, senha) = (nome.to_string(), SecretString::from(senha.to_string()));
        em_segundo_plano(
            &ui,
            move || {
                let d = dados_novos();
                Sessao::criar(&raiz(), &nome, &senha, &d).map(|(s, c)| (s, d, c.para_mostrar().to_string()))
            },
            |ui, (s, d, codigo)| mostrar_codigo(ui, (s, d), &codigo, ""),
        );
    });

    let fraca = ui.as_weak();
    ac.on_recuperar(move |perfil, codigo, senha, repete| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Err(e) = senha_valida(&senha, &repete) {
            return ui.global::<Ac>().set_erro(e.0.into());
        }
        let (perfil, codigo, senha) = (perfil.to_string(), codigo.to_string(), SecretString::from(senha.to_string()));
        em_segundo_plano(
            &ui,
            move || Sessao::recuperar(&raiz(), &perfil, &codigo, &senha),
            |ui, (s, d)| {
                entrou(ui, d, Some(s), false);
                servicos::avisar(ui, "🔑 Senha trocada. O código de recuperação continua o mesmo.");
            },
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
}

/// "Restaurar um backup" (tela de entrada e Configurações › Backup e dados): escolhe o `.fcbak`, confirma, fecha o
/// perfil aberto (com um backup antes), restaura e volta para a entrada com o perfil escolhido.
fn restaurar(ui: &Principal) {
    // só em testes (build de depuração): FC_RESTAURAR é o arquivo, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_RESTAURAR").ok()).flatten();
    let Some(arq) = teste.map(PathBuf::from).or_else(|| {
        rfd::FileDialog::new()
            .set_title("Restaurar um backup")
            .add_filter("Backup do Fechou a Conta", &["fcbak"])
            .set_directory(pasta_backups_padrao())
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
    txt.push_str(" Depois, entre com a senha que o perfil tinha nesse dia (ou com o código de recuperação).");
    let fraca = ui.as_weak();
    servicos::confirmar(ui, &txt, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = estado();
        let aberto = est.borrow().sessao.is_some() || ui.global::<Ac>().get_fase() == "app";
        if aberto {
            let mut e = est.borrow_mut();
            if e.sessao.is_some() {
                // a pasta de antes também fica guardada: um backup que falhe aqui não perde nada
                let _ = crate::telas::config::dados::fazer(&mut e);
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
                    format!("♻️ Backup de {quando} restaurado. Entre com a senha que “{nome}” tinha nesse dia (ou use “Esqueci a senha” com o código de recuperação).")
                        .into(),
                );
            }
            Err(erro) => ac.set_erro(erro.0.into()),
        }
    });
}

/// Trazer perfis do app antigo e o código de recuperação de cada perfil criado.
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
                        |q| format!("Backup de {} às {}", data_br(q.date(), "num"), q.format("%H:%M"))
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
    ac.on_importar_criar(move |nome, senha, repete| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Err(e) = nome_valido(&nome).and_then(|_| senha_valida(&senha, &repete)) {
            return ui.global::<Ac>().set_erro(e.0.into());
        }
        let Some(antigo) = IMPORTACAO.with(|i| i.borrow().fila.first().cloned()) else { return };
        let (nome, senha) = (nome.to_string(), SecretString::from(senha.to_string()));
        em_segundo_plano(
            &ui,
            move || {
                let (d, rel) = ler_antigo(&antigo.caminho)?;
                Sessao::criar(&raiz(), &nome, &senha, &d)
                    .map(|(s, c)| (s, d, c.para_mostrar().to_string(), rel.to_string()))
            },
            |ui, (s, d, codigo, rel)| {
                IMPORTACAO.with(|i| {
                    let mut i = i.borrow_mut();
                    i.fila.remove(0);
                    i.feitos += 1;
                });
                mostrar_codigo(ui, (s, d), &codigo, &rel);
            },
        );
    });

    let fraca = ui.as_weak();
    ac.on_codigo_ok(move || {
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

/// Sair, bloquear, desbloquear com PIN e bloqueio por inatividade.
fn ligar_sessao(ui: &Principal) {
    let ac = ui.global::<Ac>();
    let fraca = ui.as_weak();
    ac.on_sair(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = estado();
        let r = est.borrow_mut().salvar();
        if let Err(e) = r {
            return servicos::avisar(&ui, &e.0);
        }
        est.borrow_mut().fechar();
        voltar_ao_acesso(&ui);
    });

    let fraca = ui.as_weak();
    ac.on_bloquear(move || {
        if let Some(ui) = fraca.upgrade() {
            bloquear(&ui);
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
                ui.invoke_focar();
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
            // e o backup automático no intervalo escolhido (o original confere de hora em hora)
            if ui.global::<Ac>().get_fase() == "app" {
                crate::telas::config::dados::automatico(&ui, &mut estado().borrow_mut());
            }
        });
    });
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

fn mostrar_codigo(ui: &Principal, pendente: Pendente, codigo: &str, relatorio: &str) {
    PENDENTE.with(|p| *p.borrow_mut() = Some(pendente));
    let ac = ui.global::<Ac>();
    ac.set_codigo(codigo.into());
    ac.set_relatorio(relatorio.into());
    ac.set_perfis(modelo(&perfis(&raiz())));
    ac.set_vista("codigo".into());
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
    ac.set_codigo(SharedString::new());
    ac.set_relatorio(SharedString::new());
    ac.set_fase("app".into());
    crate::tema::atualizar(ui, &e.dados.cfg.extras);
    crate::telas::contas::reiniciar();
    crate::telas::receb::reiniciar();
    crate::telas::comissoes::reiniciar();
    crate::mostrar(ui, &e);
    // backup automático "ao abrir o app" (se o último tem mais de backupHoras)
    crate::telas::config::dados::automatico(ui, &mut e);
    // e o PDF do mês que passou, se o "Relatório automático" está ligado
    crate::telas::config::relatorios::automatico(ui, &mut e);
    // e o aviso do dia, se já deu o horário
    crate::rotina::avisar(ui, &mut e);
    drop(e);
    // se o tablet gravou algo mais novo na pasta da sincronização, oferece carregar
    crate::telas::config::sync::verificar(ui, &est);
    // e as novidades, na primeira vez numa versão nova
    crate::telas::config::ajuda::ao_entrar(ui, &est);
    // e se há versão nova (uma vez por dia)
    crate::telas::config::ajuda::checar_versao(ui, &est.borrow(), false);
    ui.invoke_focar();
}

fn bloquear(ui: &Principal) {
    let e = estado();
    let e = e.borrow();
    if !e.sessao.as_ref().is_some_and(Sessao::tem_pin) {
        return;
    }
    let ac = ui.global::<Ac>();
    ac.set_ola(e.primeiro_nome().map_or_else(|| "Sessão bloqueada".into(), |n| format!("Olá, {n}")).into());
    ac.set_pin_erro(SharedString::new());
    ui.global::<crate::CfSeg>().set_codigo(SharedString::new());
    ui.set_busca_visivel(false);
    ui.set_confirmar_visivel(false);
    ac.set_fase("cadeado".into());
}

pub(crate) fn voltar_ao_acesso(ui: &Principal) {
    let lista = perfis(&raiz());
    let ac = ui.global::<Ac>();
    ac.set_vista(if lista.is_empty() { "inicio" } else { "entrar" }.into());
    ac.set_perfis(modelo(&lista));
    ac.set_perfil_atual(0);
    ac.set_erro(SharedString::new());
    ac.set_info(SharedString::new());
    ui.global::<crate::CfSeg>().set_codigo(SharedString::new());
    ac.set_em_demo(false);
    ac.set_tem_pin(false);
    ac.set_boas_vindas(false);
    // a tela de acesso não é de nenhum perfil: volta à aparência padrão
    crate::tema::atualizar(ui, &fc_core::entidades::Extras::new());
    ac.set_fase("acesso".into());
}

fn modelo(v: &[String]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.iter().map(SharedString::from).collect::<Vec<_>>()))
}
