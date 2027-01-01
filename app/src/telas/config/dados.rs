//! Configurações › Backup e dados: backup `.fcbak` (automático e na hora), escolher e abrir a pasta, exportar o JSON
//! legível, o que está guardado, modo demonstração e "Apagar todos os dados" (os painéis da aba `dados` do original).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, SecondsFormat, Utc};
use fc_core::entidades::{Dados, Eu};
use fc_core::regras::analises as an;
use fc_core::regras::compras::cadastradas;
use fc_report::csv::{Cel, Secao};
use serde_json::{Value, json};
use slint::ComponentHandle;

use crate::acesso::{self, Erro, Sessao, historico};
use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{dia_e_hora, gravar, gravar_sem_perguntar, modelo};
use crate::telas::notas::eh_doc;
use crate::telas::protegido;
use crate::{CfDados, InfoPar, Principal, arquivos, servicos, tema};

thread_local! {
    /// Depois de uma falha, o backup automático espera 1 hora para tentar de novo (o original tenta de hora em hora).
    static FALHOU: Cell<Option<Instant>> = const { Cell::new(None) };
    /// O problema do backup automático já foi mostrado desde que a pessoa entrou.
    static AVISOU: Cell<bool> = const { Cell::new(false) };
}

/// Chaves da tabela `meta` (só deste computador): a pasta da segunda cópia e se ela já foi oferecida.
const SEGUNDA: &str = "segundaPasta";
const OFERECIDA: &str = "segundaOferecida";
/// Quantos acessos o quadro mostra.
const ACESSOS: usize = 12;

fn num(e: &AppEstado, k: &str, padrao: u64) -> u64 {
    e.dados.cfg.extras.get(k).and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(padrao)
}

fn escolhida(e: &AppEstado) -> Option<PathBuf> {
    e.dados.cfg.extras.get("pastaBackup").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from)
}

/// A pasta escolhida em "Escolher pasta…" (se ainda existe) ou a padrão.
fn pasta(e: &AppEstado) -> PathBuf {
    fc_sync::backup::pasta_destino(escolhida(e).as_deref(), &acesso::pasta_backups_padrao())
}

/// A pasta do `OneDrive` ou do Google Drive deste computador (nome, pasta). Nenhuma com `FC_DADOS`, que é de teste.
fn nuvem() -> Option<&'static (&'static str, PathBuf)> {
    static NUVEM: std::sync::OnceLock<Option<(&'static str, PathBuf)>> = std::sync::OnceLock::new();
    NUVEM
        .get_or_init(|| {
            if std::env::var_os("FC_DADOS").is_some() {
                return None;
            }
            let one = ["OneDriveConsumer", "OneDrive"].iter().filter_map(std::env::var_os).map(PathBuf::from);
            let google = ('D'..='Z')
                .flat_map(|l| ["Meu Drive", "My Drive"].map(|n| ("Google Drive", PathBuf::from(format!("{l}:\\{n}")))));
            one.map(|p| ("OneDrive", p)).chain(google).find(|(_, p)| p.is_dir())
        })
        .as_ref()
}

fn ultimo(e: &AppEstado) -> Option<DateTime<Utc>> {
    let q = e.dados.cfg.extras.get("ultimoBackup")?.get("quando")?.as_str()?;
    DateTime::parse_from_rfc3339(q).ok().map(|d| d.with_timezone(&Utc))
}

fn agora_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// `backupAuto` do original: faz o backup e anota em `cfg.ultimoBackup` (que alimenta o lembrete de backup). Devolve
/// também o que não saiu como a pessoa pediu (a pasta escolhida sumiu, a segunda cópia falhou).
// shortcut: roda na thread da interface; com centenas de MB de comprovantes pode travar alguns segundos. Se isso
// aparecer, abrir uma conexão própria numa thread à parte.
pub(crate) fn fazer(e: &mut AppEstado) -> Result<(PathBuf, Option<String>), Erro> {
    let manter = usize::try_from(num(e, "backupManter", 30)).unwrap_or(30);
    fazer_mantendo(e, manter)
}

/// Como `fazer`, escolhendo quantos ficam (antes de restaurar, o rodízio não pode apagar o que vai ser restaurado).
pub(crate) fn fazer_mantendo(e: &mut AppEstado, manter: usize) -> Result<(PathBuf, Option<String>), Erro> {
    let destino = pasta(e);
    let Some(s) = e.sessao.as_ref() else { return Err(Erro("No modo demonstração não há backup.".into())) };
    let arq = s.backup(&destino, manter, Local::now())?;
    let mut avisos = Vec::new();
    if let Some(p) = escolhida(e).filter(|p| *p != destino) {
        avisos.push(format!(
            "A pasta escolhida para o backup ({}) não foi encontrada. Ele ficou em {}.",
            p.display(),
            destino.display()
        ));
    }
    if let Some(p) = s.local(SEGUNDA)
        && let Err(erro) = fc_sync::backup::copiar_para(&arq, std::path::Path::new(&p), s.perfil(), manter)
    {
        avisos.push(format!("A segunda cópia do backup, em {p}, não foi feita: {erro}."));
    }
    let nome = arq.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
    e.dados.cfg.extras.insert(
        "ultimoBackup".into(),
        json!({ "quando": agora_iso(), "pasta": destino.display().to_string(), "arquivo": nome }),
    );
    e.salvar()?;
    Ok((arq, (!avisos.is_empty()).then(|| avisos.join("\n\n"))))
}

/// Entrou num perfil: um problema no backup automático volta a ser mostrado.
pub fn ao_entrar() {
    FALHOU.set(None);
    AVISOU.set(false);
}

/// Ao entrar e de tempos em tempos: backup se o último tem mais de `backupHoras` (padrão 6). Só com perfil aberto.
pub fn automatico(ui: &Principal, e: &mut AppEstado) {
    let horas = u32::try_from(num(e, "backupHoras", 6)).unwrap_or(6);
    let esperando = FALHOU.get().is_some_and(|t| t.elapsed() < Duration::from_secs(3600));
    if e.sessao.is_none() || esperando || !fc_sync::backup::vencido(ultimo(e), Utc::now(), horas) {
        return;
    }
    let problema = match fazer(e) {
        Ok((_, aviso)) => {
            FALHOU.set(None);
            aviso
        }
        Err(erro) => {
            FALHOU.set(Some(Instant::now()));
            Some(format!("O backup automático falhou: {}", erro.0))
        }
    };
    let Some(problema) = problema else { return };
    // uma vez por entrada fica na tela até a pessoa ler, se não for no meio de outra coisa
    let ocupada = ui.get_confirmar_visivel() || !ui.global::<crate::Form>().get_aberto().is_empty();
    if AVISOU.get() || ocupada {
        servicos::avisar(ui, &format!("⚠️ {problema}"));
    } else {
        AVISOU.set(true);
        servicos::alertar(ui, &format!("⚠️ {problema}"));
    }
}

/// Uma vez por perfil, oferece a segunda cópia no `OneDrive` ou no Google Drive, se este computador tem um dos dois.
pub fn oferecer_segunda(ui: &Principal, e: &AppEstado) {
    let (Some(s), Some((nome, raiz))) = (&e.sessao, nuvem()) else { return };
    if s.local(OFERECIDA).is_some() || s.local(SEGUNDA).is_some() || pasta(e).starts_with(raiz) {
        return;
    }
    let _ = s.definir_local(OFERECIDA, Some("1"));
    let fraca = ui.as_weak();
    servicos::avisar_com(
        ui,
        &format!("☁️ Guardar uma segunda cópia do backup no {nome}?"),
        "Guardar",
        move || {
            if let Some(ui) = fraca.upgrade() {
                ui.global::<CfDados>().invoke_segunda_nuvem();
            }
        },
    );
}

/// Liga a segunda cópia em `p` (ou desliga) e já faz um backup.
fn definir_segunda(ui: &Principal, est: &Estado, p: Option<PathBuf>) {
    let r = est
        .borrow()
        .sessao
        .as_ref()
        .map(|s| s.definir_local(SEGUNDA, p.as_ref().map(|p| p.display().to_string()).as_deref()));
    match (r, p) {
        (Some(Ok(())), Some(_)) => backup_agora(ui, est, "☁️ Segunda cópia ligada e backup feito"),
        (Some(Ok(())), None) => {
            mostrar(ui, &est.borrow());
            servicos::avisar(ui, "A segunda cópia foi desligada. Os arquivos que já estão lá continuam lá.");
        }
        (Some(Err(erro)), _) => servicos::avisar(ui, &format!("⚠️ {}", erro.0)),
        (None, _) => {}
    }
}

fn tamanho(b: u64) -> String {
    if b < 1024 * 1024 {
        format!("{} KB", b.div_ceil(1024))
    } else {
        #[allow(clippy::cast_precision_loss, reason = "só para mostrar, com uma casa")]
        let mb = b as f64 / (1024.0 * 1024.0);
        format!("{mb:.1} MB").replace('.', ",")
    }
}

/// Quantos registros há de cada coisa.
fn resumo(e: &AppEstado) -> Vec<(&'static str, String)> {
    let (d, s) = (&e.dados, e.sessao.as_ref());
    let encerrados = d.bancos.iter().filter(|b| b.encerrado == Some(true)).count();
    vec![
        ("Contas a pagar", d.contas.len().to_string()),
        ("Entradas", d.receb.len().to_string()),
        ("Bancos", format!("{} ({encerrados} encerrado(s))", d.bancos.len())),
        ("Cartões e compras", format!("{} cartão(ões) · {} compra(s)", d.cartoes.len(), d.compras.len())),
        ("Notas e documentos", d.contas.iter().filter(|c| eh_doc(c)).count().to_string()),
        ("Comprovantes anexados", s.and_then(Sessao::qtd_anexos).map_or_else(|| "—".into(), |n| n.to_string())),
        ("Extrato importado", format!("{} lançamento(s)", d.extrato.len())),
        ("Aplicações", d.aplic.len().to_string()),
        ("Assinaturas cadastradas", cadastradas(d).len().to_string()),
        ("Tamanho dos dados (cifrados)", s.and_then(Sessao::tamanho).map_or_else(|| "—".into(), tamanho)),
        ("Perfil", s.map_or_else(|| "Dados de exemplo".into(), |s| s.perfil().to_owned())),
    ]
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let cf = ui.global::<CfDados>();
    let s = e.sessao.as_ref();
    let onde = pasta(e);
    cf.set_com_sessao(s.is_some());
    cf.set_pasta(onde.display().to_string().into());
    cf.set_segunda(s.and_then(|s| s.local(SEGUNDA)).unwrap_or_default().into());
    cf.set_nuvem(if s.is_some() { nuvem().map_or("", |n| n.0) } else { "" }.into());
    cf.set_horas(i32::try_from(num(e, "backupHoras", 6)).unwrap_or(6));
    let qtd = s.map_or(0, |s| fc_sync::backup::listar(&onde, s.perfil()).len());
    cf.set_info(
        ultimo(e)
            .map_or_else(
                || "Nenhum backup feito ainda.".to_owned(),
                |u| format!("Último: {} · {qtd} backup(s) deste perfil na pasta", dia_e_hora(&u.with_timezone(&Local))),
            )
            .into(),
    );
    let guardadas = s.map_or_default(|s| acesso::guardadas(&acesso::raiz(), s.perfil()));
    cf.set_guardadas(
        if guardadas.is_empty() {
            String::new()
        } else {
            format!(
                "🗂️ {} cópia(s) guardada(s) ao restaurar um backup, com {}. São os dados de antes de cada restauração.",
                guardadas.len(),
                tamanho(acesso::tamanho_de(&guardadas))
            )
        }
        .into(),
    );
    let par = |(a, b): (&str, String)| InfoPar { a: a.into(), b: b.into() };
    cf.set_resumo(modelo(resumo(e).into_iter().map(par).collect()));
    cf.set_onde(
        s.map_or_else(
            || "Só na memória: nos dados de exemplo nada é gravado.".to_owned(),
            |s| format!("Neste computador, cifrado: só abre com a sua senha. Pasta: {}", s.pasta().display()),
        )
        .into(),
    );
    let acessos = s.map_or_default(|s| historico::ler(s.pasta()));
    let linha = |(q, t): &(chrono::NaiveDateTime, &str)| InfoPar {
        a: q.format("%d/%m/%Y %H:%M").to_string().into(),
        b: (*t).into(),
    };
    cf.set_acessos(modelo(acessos.iter().take(ACESSOS).map(linha).collect()));
}

pub(crate) fn backup_agora(ui: &Principal, est: &Estado, aviso: &str) {
    let mut e = est.borrow_mut();
    match fazer(&mut e) {
        Ok((_, problema)) => {
            crate::mostrar(ui, &e);
            match problema {
                None => servicos::avisar(ui, aviso),
                Some(p) => servicos::alertar(ui, &format!("Backup feito, mas:\n\n⚠️ {p}")),
            }
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ {}", erro.0)),
    }
}

fn escolher_pasta(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_SALVAR é a pasta escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SALVAR").ok()).flatten();
    if let Some(p) = teste {
        return usar_pasta(ui, est, &PathBuf::from(p));
    }
    let atual = pasta(&est.borrow());
    let janela = arquivos::janela(ui, "PASTA PARA OS BACKUPS AUTOMÁTICOS").set_directory(&atual).pick_folder();
    let est = est.clone();
    arquivos::escolher(ui, janela, move |ui, p| usar_pasta(ui, &est, p.path()));
}

fn usar_pasta(ui: &Principal, est: &Estado, p: &Path) {
    est.borrow_mut().dados.cfg.extras.insert("pastaBackup".into(), p.display().to_string().into());
    backup_agora(ui, est, "📁 Pasta escolhida e backup feito");
}

fn abrir_pasta(ui: &Principal, est: &Estado) {
    let p = pasta(&est.borrow());
    match std::fs::create_dir_all(&p) {
        Ok(()) => arquivos::abrir(ui, p),
        Err(erro) => servicos::avisar(ui, &format!("⚠️ Não consegui abrir a pasta: {erro}")),
    }
}

/// Apaga de vez as cópias que `restaurar_backup` guardou deste perfil. Os backups `.fcbak` ficam.
fn apagar_guardadas(ui: &Principal, est: &Estado) {
    let e = est.borrow();
    let Some(s) = &e.sessao else { return };
    let falhou = acesso::guardadas(&acesso::raiz(), s.perfil()).iter().find_map(|p| std::fs::remove_dir_all(p).err());
    mostrar(ui, &e);
    servicos::avisar(
        ui,
        &falhou.map_or_else(
            || "🗑️ Cópias apagadas. Os seus backups continuam na pasta deles.".into(),
            |erro| format!("⚠️ Não consegui apagar tudo: {erro}"),
        ),
    );
}

fn exportar_json(ui: &Principal, est: &Estado) {
    let r = {
        let e = est.borrow();
        let perfil = e.sessao.as_ref().map_or("Dados de exemplo", Sessao::perfil);
        fc_sync::backup::exportar_json_legivel(&e.dados, perfil).map(|j| (j, e.hoje))
    };
    let (json, hoje) = match r {
        Ok(x) => x,
        Err(erro) => return servicos::avisar(ui, &format!("⚠️ {erro}")),
    };
    let nome = format!("fechou-a-conta-backup-{}.json", hoje.format("%Y-%m-%d"));
    let est = est.clone();
    let tipo = ("Backup legível (JSON)", "json");
    super::super::relatorio::salvar_como(ui, &nome, tipo, json.into_bytes(), move |ui| {
        let mut e = est.borrow_mut();
        // conta para o lembrete de backup, como no original
        e.dados.cfg.extras.insert("ultimoExport".into(), agora_iso().into());
        gravar(ui, &mut e);
        servicos::avisar(ui, "💾 Backup legível salvo");
    });
}

/// Volta o perfil a um perfil novo (categorias padrão). Ficam as escolhas do backup e o `dispositivo`. A troca com o
/// tablet é desligada: ligada, ela mandaria o perfil vazio por cima dos dados que estão lá.
fn limpar(ui: &Principal, e: &mut AppEstado) {
    let manter: Vec<(String, Value)> = ["pastaBackup", "ultimoBackup", "backupManter", "backupHoras"]
        .into_iter()
        .filter_map(|k| e.dados.cfg.extras.get(k).map(|v| (k.to_owned(), v.clone())))
        .collect();
    let dispositivo = e.dados.cfg.dispositivo.take();
    let com_tablet = e.dados.cfg.extras.get("pastaSync").and_then(Value::as_str).is_some_and(|p| !p.is_empty());
    e.dados = acesso::dados_novos();
    e.dados.cfg.extras.extend(manter);
    if dispositivo.is_some() {
        e.dados.cfg.dispositivo = dispositivo;
    }
    e.mes = an::mes_de(&e.dados.cfg, e.hoje);
    gravar_sem_perguntar(ui, e);
    if let Some(s) = &e.sessao {
        // sem contas, todos os comprovantes ficam sem dono
        let _ = s.apagar_anexos_orfaos(&e.dados);
    }
    tema::atualizar(ui, &e.dados.cfg.extras);
    if com_tablet {
        servicos::alertar(
            ui,
            "🗑️ Dados apagados. A senha e o PIN continuam os mesmos.\n\nA troca com o tablet foi desligada, para não apagar os dados de lá. Para ligar de novo: Configurações › Backup.",
        );
    } else {
        servicos::avisar(ui, "🗑️ Dados apagados. A senha e o PIN continuam os mesmos.");
    }
}

fn apagar(ui: &Principal, est: &Estado) {
    let mut e = est.borrow_mut();
    match fazer(&mut e) {
        Ok(_) => limpar(ui, &mut e),
        Err(erro) => {
            drop(e);
            let (fraca, est) = (ui.as_weak(), est.clone());
            let txt = format!("Não consegui guardar a cópia de segurança ({}). Apagar mesmo assim?", erro.0);
            servicos::confirmar(ui, &txt, move || {
                if let Some(ui) = fraca.upgrade() {
                    limpar(&ui, &mut est.borrow_mut());
                }
            });
        }
    }
}

/// "Baixar meus dados": o que o app sabe de quem usa, num PDF.
fn meus_dados(ui: &Principal, est: &Estado) {
    let (d, secoes, dia) = {
        let e = est.borrow();
        let d = &e.dados;
        let txt = |s: &str| Cel::Txt(s.to_owned());
        let secao = |titulo, cab: &[&str], larga, linhas| Secao {
            titulo,
            cab: cab.iter().map(|c| (*c).to_owned()).collect(),
            linhas,
            larga,
            vazio: "Nada cadastrado.",
        };
        let mut v = vec![secao("Dados pessoais", &["Campo", "Valor"], 1, super::eu::para_pdf(d))];
        for (titulo, linhas) in super::eu_listas::para_pdf(d) {
            v.push(secao(titulo, &["Tipo", "Dado", "Detalhe"], 1, linhas));
        }
        let opc = |o: &Option<String>| txt(o.as_deref().unwrap_or(""));
        let contas =
            d.bancos.iter().map(|b| vec![txt(&b.nome), opc(&b.tipo), opc(&b.agencia), opc(&b.conta)]).collect();
        v.push(secao("Contas em bancos", &["Banco", "Tipo", "Agência", "Conta"], 0, contas));
        let extra = |c: &fc_core::entidades::Cartao, k| txt(c.extras.get(k).and_then(Value::as_str).unwrap_or(""));
        let cartoes = d.cartoes.iter().map(|c| vec![txt(&c.nome), extra(c, "apelido"), extra(c, "final4")]).collect();
        v.push(secao("Cartões", &["Cartão", "Apelido", "Final"], 0, cartoes));
        let pix = d
            .pix
            .iter()
            .map(|p| vec![opc(&p.nome), opc(&p.tipo), txt(&crate::telas::pix::na_tela(p)), opc(&p.banco)])
            .collect();
        v.push(secao("Chaves PIX", &["Nome", "Tipo", "Chave", "Banco"], 2, pix));
        let resto = resumo(&e).into_iter().map(|(a, b)| vec![txt(a), Cel::Txt(b)]).collect();
        v.push(secao("O que mais está guardado", &["O quê", "Quanto"], 0, resto));
        (d.clone(), v, e.hoje)
    };
    crate::telas::relatorio::salvar_pdf(ui, &format!("meus-dados-{}.pdf", dia.format("%Y-%m-%d")), move || {
        fc_report::pdf::meus_dados(&d, Local::now().date_naive(), &secoes)
    });
}

/// Limpa o Meu Perfil (dados, foto, apelido, endereços e contatos). Contas, vendas e notas ficam; os bens, as
/// assinaturas e os produtos à venda também, que só estão guardados no mesmo lugar.
fn tirar_pessoais(d: &mut Dados) {
    if let Some(mut eu) = std::mem::take(&mut d.eu).into_iter().next() {
        eu.extras.retain(|k, _| matches!(k.as_str(), "bens" | "assinaturas" | "produtos"));
        if !eu.extras.is_empty() {
            d.eu.push(Eu { extras: eu.extras, ..Eu::default() });
        }
    }
    d.cfg.extras.remove("nome");
    d.cfg.extras.remove("avatar");
}

fn apagar_pessoais(ui: &Principal, est: &Estado) {
    let mut e = est.borrow_mut();
    if e.sessao.is_some()
        && let Err(erro) = fazer(&mut e)
    {
        return servicos::avisar(
            ui,
            &format!("⚠️ Nada foi apagado: não consegui guardar o backup antes ({}).", erro.0),
        );
    }
    tirar_pessoais(&mut e.dados);
    super::eu_listas::esvaziar();
    gravar(ui, &mut e);
    servicos::avisar(ui, "🗑️ Dados pessoais apagados. O resto continua igual.");
}

fn perguntar_apagar(ui: &Principal, est: Estado) {
    let fraca = ui.as_weak();
    servicos::confirmar(
        ui,
        "Apagar TODOS os dados deste perfil? Antes, uma cópia vai para a pasta de backups.",
        move || {
            let Some(ui) = fraca.upgrade() else { return };
            let fraca = ui.as_weak();
            servicos::confirmar(
                &ui,
                "Tem certeza? Contas, entradas, bancos, cartões, documentos e comprovantes deste perfil vão sumir.",
                move || {
                    if let Some(ui) = fraca.upgrade() {
                        apagar(&ui, &est);
                    }
                },
            );
        },
    );
}

#[allow(clippy::too_many_lines, reason = "uma lista de ligações")]
pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfDados>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_backup_agora(move || {
        if let Some(ui) = fraca.upgrade() {
            backup_agora(&ui, &est, "💾 Backup feito");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_escolher_pasta(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_pasta(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_segunda_nuvem(move || {
        if let (Some(ui), Some((_, raiz))) = (fraca.upgrade(), nuvem()) {
            definir_segunda(&ui, &est, Some(raiz.join("Fechou a Conta").join("Backups")));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_segunda_escolher(move || {
        let Some(ui) = fraca.upgrade() else { return };
        // só em testes (build de depuração): FC_SALVAR é a pasta escolhida, sem abrir o diálogo
        let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SALVAR").ok()).flatten();
        if let Some(p) = teste {
            return definir_segunda(&ui, &est, Some(p.into()));
        }
        let janela = arquivos::janela(&ui, "PASTA DA SEGUNDA CÓPIA DO BACKUP").pick_folder();
        let est = est.clone();
        arquivos::escolher(&ui, janela, move |ui, p| definir_segunda(ui, &est, Some(arquivos::caminho(&p))));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_segunda_desligar(move || {
        if let Some(ui) = fraca.upgrade() {
            definir_segunda(&ui, &est, None);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_abrir_pasta(move || {
        if let Some(ui) = fraca.upgrade() {
            abrir_pasta(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_apagar_guardadas(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(
            &ui,
            "Apagar de vez as cópias guardadas ao restaurar? Não dá para desfazer. Os dados de agora e os backups continuam.",
            move || {
                if let Some(ui) = fraca.upgrade() {
                    apagar_guardadas(&ui, &est);
                }
            },
        );
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_exportar_json(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Salvar todos os seus dados num arquivo sem cifra.", move |ui| {
            let fraca = ui.as_weak();
            servicos::confirmar(
                ui,
                "O arquivo .json fica sem cifra: quem abrir vê todos os seus dados. Ele serve para levar os dados a outro programa. Salvar mesmo assim?",
                move || {
                    if let Some(ui) = fraca.upgrade() {
                        exportar_json(&ui, &est);
                    }
                },
            );
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_apagar_tudo(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Apagar todos os dados deste perfil.", move |ui| perguntar_apagar(ui, est));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_meus_dados(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Salvar os seus dados num PDF sem senha.", move |ui| meus_dados(ui, &est));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_apagar_pessoais(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let est = est.clone();
        protegido::pedir(&ui, "Apagar os dados do Meu Perfil.", move |ui| {
            let fraca = ui.as_weak();
            servicos::confirmar(
                ui,
                "Apagar nome, CPF, foto, endereços, contatos e tudo o que está no Meu Perfil? Contas, vendas e notas ficam. Antes, uma cópia vai para a pasta de backups.",
                move || {
                    if let Some(ui) = fraca.upgrade() {
                        apagar_pessoais(&ui, &est);
                    }
                },
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apagar_pessoais_deixa_o_resto() {
        let mut d = acesso::dados_demo(chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        d.cfg.extras.insert("avatar".into(), "🐶".into());
        let antes = d.clone();
        tirar_pessoais(&mut d);
        assert!(d.eu.is_empty() && !d.cfg.extras.contains_key("nome") && !d.cfg.extras.contains_key("avatar"));
        assert_eq!((&d.contas, &d.receb, &d.bancos, &d.pix), (&antes.contas, &antes.receb, &antes.bancos, &antes.pix));
        d.eu = vec![
            serde_json::from_value(json!({ "doc": "1", "renda": 5, "bens": [1], "assinaturas": [2], "produtos": [3] }))
                .unwrap(),
        ];
        tirar_pessoais(&mut d);
        assert_eq!(serde_json::to_value(&d.eu).unwrap(), json!([{ "bens": [1], "assinaturas": [2], "produtos": [3] }]));
    }

    #[test]
    fn tamanho_legivel() {
        assert_eq!(tamanho(1), "1 KB");
        assert_eq!(tamanho(300 * 1024), "300 KB");
        assert_eq!(tamanho(5 * 1024 * 1024 + 512 * 1024), "5,5 MB");
    }

    #[test]
    fn backup_e_apagar_tudo_num_perfil_de_teste() {
        let raiz = tempfile::tempdir().unwrap();
        let d = acesso::dados_demo(chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        let senha = secrecy::SecretString::from("segredo1".to_owned());
        let pergunta = (fc_vault::pergunta::PERGUNTAS[0].to_owned(), "Rex Pastor".to_owned());
        let s = Sessao::criar_com(raiz.path(), "Casa", &senha, &d, fc_vault::Kdf::MINIMO, &pergunta).unwrap();
        let mut e = AppEstado::novo(d, chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        e.sessao = Some(s);
        let destino = raiz.path().join("bk");
        e.dados.cfg.extras.insert("pastaBackup".into(), destino.display().to_string().into());
        std::fs::create_dir_all(&destino).unwrap();
        let (arq, aviso) = fazer(&mut e).unwrap();
        assert!(arq.starts_with(&destino) && arq.exists() && aviso.is_none());
        assert!(ultimo(&e).is_some(), "anota o último backup");
        assert_eq!(fc_sync::backup::listar(&destino, "Casa").len(), 1);
        // a segunda cópia vai junto; se ela falhar, o backup vale e a pessoa fica sabendo
        let nuvem = raiz.path().join("nuvem");
        e.sessao.as_ref().unwrap().definir_local(SEGUNDA, Some(&nuvem.display().to_string())).unwrap();
        assert!(fazer(&mut e).unwrap().1.is_none());
        assert_eq!(fc_sync::backup::listar(&nuvem, "Casa").len(), 1);
        std::fs::remove_dir_all(&nuvem).unwrap();
        std::fs::write(&nuvem, b"um arquivo no lugar da pasta").unwrap();
        assert!(fazer(&mut e).unwrap().1.unwrap().contains("segunda cópia"));
        e.sessao = None;
        assert!(fazer(&mut e).is_err(), "sem perfil aberto não há backup");
    }
}
