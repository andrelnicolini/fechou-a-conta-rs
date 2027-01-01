//! Configurações › Sincronização: a pasta do Drive/OneDrive onde o PC e o tablet trocam `minhas-contas-sync.json`
//! (o mesmo arquivo do app antigo e do APK). O PC lê ao entrar e no "Sincronizar agora" e grava 3 s depois de cada
//! mudança nos dados, nunca por cima do que o tablet salvou e ele ainda não viu. A lógica de decidir e de aplicar fica em `fc_sync::pasta`.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, SecondsFormat, Utc};
use fc_core::regras::analises as an;
use fc_sync::pasta::{self as sp, Contagem, Decisao};
use serde_json::{Value, json};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, gravar_sem_perguntar, modelo};
use crate::{CfSync, LinhaSync, Principal, arquivos, servicos, tema};

thread_local! {
    static RELOGIO: Timer = Timer::default();
    /// O pacote lido que espera a resposta do "carregar?" (a confirmação não bloqueia).
    static PENDENTE: RefCell<Option<Value>> = const { RefCell::new(None) };
    /// O envio está falhando e a pessoa já foi avisada (o app tenta de novo a cada minuto).
    static FALHANDO: Cell<bool> = const { Cell::new(false) };
}

/// Falta mandar mudanças para o tablet?
fn falta_enviar(e: &AppEstado) -> bool {
    e.sessao.is_some() && pasta(e).is_some() && e.dados.cfg.mudou_desde_sync == Some(true)
}

/// Antes de sair ou fechar: manda agora o que esperava os 3 segundos.
pub fn enviar_pendente(ui: &Principal, est: &Estado) {
    if falta_enviar(&est.borrow()) {
        escrever(ui, est, None);
    }
}

/// Ao entrar: se o tablet não tem novidade, manda o que ficou por enviar da última vez.
pub fn ao_entrar(ui: &Principal, est: &Estado) {
    FALHANDO.set(false);
    if !verificar(ui, est) && falta_enviar(&est.borrow()) {
        est.borrow_mut().sync.mudou(Instant::now());
    }
}

/// Desligou a troca (ou excluiu o perfil): o arquivo que ficou na pasta não tem cifra, então oferece apagar.
pub fn oferecer_apagar(ui: &Principal, pasta: &std::path::Path) {
    let arq = pasta.join(sp::ARQUIVO);
    if !arq.is_file() {
        return;
    }
    let fraca = ui.as_weak();
    let txt = format!(
        "O arquivo da troca com o tablet continua em {}, SEM cifra: quem abrir essa pasta vê os dados. Apagar esse arquivo? (O tablet guarda a cópia dele.)",
        pasta.display()
    );
    servicos::escolher(
        ui,
        &txt,
        ("Apagar o arquivo", move || {
            let Some(ui) = fraca.upgrade() else { return };
            match std::fs::remove_file(&arq) {
                Ok(()) => servicos::avisar(&ui, "🗑️ Arquivo da troca apagado"),
                Err(erro) => servicos::avisar(&ui, &format!("⚠️ Não consegui apagar {}: {erro}", arq.display())),
            }
        }),
        ("Deixar lá", || {}),
    );
}

pub fn pasta(e: &AppEstado) -> Option<PathBuf> {
    let p = e.dados.cfg.extras.get("pastaSync").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    Some(PathBuf::from(p))
}

fn quando(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map_or_else(|_| iso.to_owned(), |d| crate::telas::comum::dia_e_hora(&d.with_timezone(&Local)))
}

/// `registrarSync`: guarda as 20 últimas no histórico deste aparelho.
fn registrar(e: &mut AppEstado, oque: &str) {
    let item = json!({
        "q": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        "t": oque,
        "n": format!("{} contas · {} entradas", e.dados.contas.len(), e.dados.receb.len()),
    });
    let mut hist = e.dados.cfg.extras.get("syncHist").and_then(Value::as_array).cloned().unwrap_or_default();
    hist.insert(0, item);
    hist.truncate(20);
    e.dados.cfg.extras.insert("syncHist".into(), Value::Array(hist));
    e.sincronizado();
}

/// `syncEscrever`: grava o pacote na pasta. `false` (com aviso) se a pasta sumiu, se deu erro ou se o tablet salvou
/// algo que este computador ainda não viu; `trocar` é o `salvoEm` do pacote que a pessoa mandou trocar.
fn escrever(ui: &Principal, est: &Estado, trocar: Option<&str>) -> bool {
    let mut e = est.borrow_mut();
    let Some(p) = pasta(&e) else { return false };
    if e.sessao.is_none() {
        return false;
    }
    match sp::escrever(&p, &e.dados, Utc::now(), trocar) {
        Ok(salvo_em) => {
            FALHANDO.set(false);
            e.dados.cfg.extras.insert("ultimaSync".into(), salvo_em.into());
            registrar(&mut e, "📤 Enviado para a pasta");
            gravar(ui, &mut e);
            true
        }
        // um aviso, e não a pergunta: ela abriria no meio do que a pessoa está digitando
        Err(sp::ErroSync::HaNovo) => {
            let (fraca, est) = (ui.as_weak(), est.clone());
            servicos::avisar_com(
                ui,
                "🔄 O tablet salvou dados novos. Os deste computador ainda não foram enviados.",
                "Ver",
                move || {
                    if let Some(ui) = fraca.upgrade() {
                        verificar(&ui, &est);
                    }
                },
            );
            false
        }
        Err(erro) => {
            // tenta de novo em um minuto, sem repetir o aviso
            e.sync.mudou(Instant::now() + Duration::from_secs(57));
            if !FALHANDO.replace(true) {
                servicos::avisar(ui, &format!("⚠️ Não consegui enviar para o tablet: {erro}. Vou continuar tentando."));
            }
            false
        }
    }
}

fn qtd(c: &Contagem) -> String {
    format!(
        "{} contas, {} entradas, {} bancos, {} compras no cartão, {} aplicações, {} itens do extrato",
        c.contas, c.receb, c.bancos, c.compras, c.aplic, c.extrato
    )
}

/// Troca os dados deste computador pelos do pacote (com backup antes; sem backup, não troca).
fn receber(ui: &Principal, est: &Estado) {
    let Some(pacote) = PENDENTE.with(|p| p.borrow_mut().take()) else { return };
    let mut e = est.borrow_mut();
    if let Err(erro) = super::dados::fazer(&mut e) {
        return servicos::avisar(ui, &format!("⚠️ Não carreguei: o backup antes falhou ({}).", erro.0));
    }
    if let Err(erro) = sp::aplicar(&mut e.dados, &pacote) {
        return servicos::avisar(ui, &format!("⚠️ Sincronização: {erro}"));
    }
    registrar(&mut e, "📥 Recebido do outro aparelho");
    e.mes = an::mes_de(&e.dados.cfg, e.hoje);
    // `registrar` já marcou os dados recebidos como sincronizados: gravar não conta como mudança daqui
    gravar_sem_perguntar(ui, &mut e);
    tema::atualizar(ui, &e.dados.cfg.extras);
    servicos::avisar(ui, "🔄 Dados sincronizados");
}

/// "Manter os deste computador": grava por cima do pacote do tablet que a pessoa viu (`salvo_em`).
fn manter(ui: &Principal, est: &Estado, salvo_em: String) -> impl FnOnce() + 'static {
    let (fraca, est) = (ui.as_weak(), est.clone());
    move || {
        PENDENTE.with(|x| x.borrow_mut().take());
        if let Some(ui) = fraca.upgrade()
            && escrever(&ui, &est, Some(&salvo_em))
        {
            servicos::avisar(&ui, "🔄 Mantidos os dados deste computador");
        }
    }
}

/// `syncVerificar`/`aplicarSync`: lê o arquivo mais novo da pasta e, se for o caso, pergunta. Devolve `true` se
/// abriu uma pergunta (quem chamou não grava por cima antes da resposta).
pub fn verificar(ui: &Principal, est: &Estado) -> bool {
    let (pacote, decisao) = {
        let e = est.borrow();
        let Some(p) = pasta(&e).filter(|_| e.sessao.is_some()) else { return false };
        let Some(novidade) = sp::novidade(&p, &e.dados) else { return false };
        novidade
    };
    match decisao {
        Decisao::Invalido | Decisao::MesmoAparelho | Decisao::Velho { .. } => false,
        Decisao::Novo { salvo_em } => {
            PENDENTE.with(|x| *x.borrow_mut() = Some(pacote));
            let (fraca, est) = (ui.as_weak(), est.clone());
            servicos::escolher(
                ui,
                &format!(
                    "O tablet salvou dados em {}. Quem manda é este computador: os dados daqui continuam, e o tablet recebe uma cópia deles.\n\nSó carregue os do tablet se foi lá que você lançou algo novo. Eles SUBSTITUEM todos os deste computador (com um backup antes).",
                    quando(&salvo_em)
                ),
                ("Manter os deste computador", manter(ui, &est, salvo_em.clone())),
                ("Carregar os do tablet", move || fraca.upgrade().iter().for_each(|ui| receber(ui, &est))),
            );
            true
        }
        Decisao::Conflito { salvo_em, este, outro } => {
            PENDENTE.with(|x| *x.borrow_mut() = Some(pacote));
            let texto = format!(
                "⚠️ O tablet e este computador mudaram desde a última troca.\n\nESTE computador: {}.\nO TABLET (salvo em {}): {}.\n\nManter os deste: o tablet recebe uma cópia. Usar os do tablet: os deste computador vão para o backup.",
                qtd(&este),
                quando(&salvo_em),
                qtd(&outro)
            );
            let (fraca, est) = (ui.as_weak(), est.clone());
            servicos::escolher(
                ui,
                &texto,
                ("Manter os deste computador", manter(ui, &est, salvo_em)),
                ("Usar os do tablet", move || fraca.upgrade().iter().for_each(|ui| receber(ui, &est))),
            );
            true
        }
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let c = ui.global::<CfSync>();
    c.set_com_sessao(e.sessao.is_some());
    let ultima = e.dados.cfg.extras.get("ultimaSync").and_then(Value::as_str).map(quando);
    c.set_ligada(pasta(e).is_some());
    c.set_info(
        pasta(e)
            .map_or_else(
                || "Desligada.".to_owned(),
                |p| {
                    let u = ultima.map_or_default(|u| format!(" · última: {u}"));
                    format!("🔄 Ligada · pasta: {}{u}", p.display())
                },
            )
            .into(),
    );
    let hist = e.dados.cfg.extras.get("syncHist").and_then(Value::as_array).cloned().unwrap_or_default();
    let linhas = hist.iter().map(|h| {
        let txt = |k: &str| h.get(k).and_then(Value::as_str).unwrap_or("—").to_owned();
        LinhaSync { quando: quando(&txt("q")).into(), oque: txt("t").into(), itens: txt("n").into() }
    });
    c.set_historico(modelo(linhas.collect()));
}

fn escolher_pasta(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_SYNC é a pasta escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SYNC").ok()).flatten();
    if let Some(p) = teste {
        return usar_pasta(ui, est, Path::new(&p));
    }
    let janela = arquivos::janela(ui, "PASTA DO GOOGLE DRIVE PARA A SINCRONIZAÇÃO").pick_folder();
    let est = est.clone();
    arquivos::escolher(ui, janela, move |ui, p| usar_pasta(ui, &est, p.path()));
}

fn usar_pasta(ui: &Principal, est: &Estado, p: &Path) {
    est.borrow_mut().dados.cfg.extras.insert("pastaSync".into(), p.display().to_string().into());
    gravar(ui, &mut est.borrow_mut());
    // se o tablet já gravou algo lá, oferece carregar antes de gravar por cima
    if !verificar(ui, est) && escrever(ui, est, None) {
        servicos::avisar(ui, "🔄 Sincronização ligada");
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfSync>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_escolher_pasta(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(
            &ui,
            "O arquivo da sincronização fica SEM cifra (o app do tablet só lê assim): quem abrir essa pasta vê os seus dados. Ligar mesmo assim?",
            move || fraca.upgrade().iter().for_each(|ui| escolher_pasta(ui, &est)),
        );
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_agora(move || {
        let Some(ui) = fraca.upgrade() else { return };
        if !verificar(&ui, &est) && escrever(&ui, &est, None) {
            servicos::avisar(&ui, "🔄 Sincronizado");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_desligar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let antiga = pasta(&e);
        e.dados.cfg.extras.remove("pastaSync");
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "Sincronização desligada");
        if let Some(p) = antiga {
            oferecer_apagar(&ui, &p);
        }
    });
    // grava 3 s depois da última mudança (o Atraso conta a partir de cada `salvar`)
    let (fraca, est) = (ui.as_weak(), estado.clone());
    RELOGIO.with(|t| {
        t.start(TimerMode::Repeated, Duration::from_secs(1), move || {
            let Some(ui) = fraca.upgrade() else { return };
            if est.try_borrow_mut().is_ok_and(|mut e| e.sync.pronto(Instant::now())) {
                escrever(&ui, &est, None);
            }
        });
    });
}
