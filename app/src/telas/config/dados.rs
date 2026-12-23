//! Configurações › Backup e dados: backup `.fcbak` (automático e na hora), escolher e abrir a pasta, exportar o JSON
//! legível, o que está guardado, modo demonstração e "Apagar todos os dados" (os painéis da aba `dados` do original).

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, SecondsFormat, Utc};
use fc_core::regras::analises as an;
use serde_json::{Value, json};
use slint::ComponentHandle;

use crate::acesso::{self, Erro, Sessao};
use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::telas::notas::eh_doc;
use crate::{CfDados, InfoPar, Principal, servicos, tema};

thread_local! {
    /// Depois de uma falha, o backup automático espera 1 hora para tentar de novo (o original tenta de hora em hora).
    static FALHOU: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn num(e: &AppEstado, k: &str, padrao: u64) -> u64 {
    e.dados.cfg.extras.get(k).and_then(Value::as_u64).filter(|n| *n > 0).unwrap_or(padrao)
}

/// A pasta escolhida em "Escolher pasta…" (se ainda existe) ou a padrão.
fn pasta(e: &AppEstado) -> PathBuf {
    let escolhida =
        e.dados.cfg.extras.get("pastaBackup").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from);
    fc_sync::backup::pasta_destino(escolhida.as_deref(), &acesso::pasta_backups_padrao())
}

fn ultimo(e: &AppEstado) -> Option<DateTime<Utc>> {
    let q = e.dados.cfg.extras.get("ultimoBackup")?.get("quando")?.as_str()?;
    DateTime::parse_from_rfc3339(q).ok().map(|d| d.with_timezone(&Utc))
}

fn agora_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// `backupAuto` do original: faz o backup e anota em `cfg.ultimoBackup` (que alimenta o lembrete de backup).
// shortcut: roda na thread da interface; com centenas de MB de comprovantes pode travar alguns segundos. Se isso
// aparecer, abrir uma conexão própria numa thread à parte.
pub(crate) fn fazer(e: &mut AppEstado) -> Result<PathBuf, Erro> {
    let destino = pasta(e);
    let manter = usize::try_from(num(e, "backupManter", 30)).unwrap_or(30);
    let Some(s) = e.sessao.as_ref() else { return Err(Erro("No modo demonstração não há backup.".into())) };
    let arq = s.backup(&destino, manter, Local::now())?;
    let nome = arq.file_name().map_or_default(|n| n.to_string_lossy().into_owned());
    e.dados.cfg.extras.insert(
        "ultimoBackup".into(),
        json!({ "quando": agora_iso(), "pasta": destino.display().to_string(), "arquivo": nome }),
    );
    e.salvar()?;
    Ok(arq)
}

/// Ao entrar e de tempos em tempos: backup se o último tem mais de `backupHoras` (padrão 6). Só com perfil aberto.
pub fn automatico(ui: &Principal, e: &mut AppEstado) {
    let horas = u32::try_from(num(e, "backupHoras", 6)).unwrap_or(6);
    let esperando = FALHOU.get().is_some_and(|t| t.elapsed() < Duration::from_secs(3600));
    if e.sessao.is_none() || esperando || !fc_sync::backup::vencido(ultimo(e), Utc::now(), horas) {
        return;
    }
    match fazer(e) {
        Ok(_) => FALHOU.set(None),
        Err(erro) => {
            FALHOU.set(Some(Instant::now()));
            servicos::avisar(ui, &format!("⚠️ O backup automático falhou: {}", erro.0));
        }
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

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let cf = ui.global::<CfDados>();
    let d = &e.dados;
    let s = e.sessao.as_ref();
    let onde = pasta(e);
    cf.set_com_sessao(s.is_some());
    cf.set_pasta(onde.display().to_string().into());
    cf.set_horas(i32::try_from(num(e, "backupHoras", 6)).unwrap_or(6));
    let qtd = s.map_or(0, |s| fc_sync::backup::listar(&onde, s.perfil()).len());
    cf.set_info(
        ultimo(e)
            .map_or_else(
                || "Nenhum backup feito ainda.".to_owned(),
                |u| {
                    format!(
                        "Último: {} · {qtd} backup(s) deste perfil na pasta",
                        u.with_timezone(&Local).format("%d/%m/%Y às %H:%M")
                    )
                },
            )
            .into(),
    );
    let encerrados = d.bancos.iter().filter(|b| b.encerrado == Some(true)).count();
    let linhas = [
        ("Contas a pagar", d.contas.len().to_string()),
        ("Entradas", d.receb.len().to_string()),
        ("Bancos", format!("{} ({encerrados} encerrado(s))", d.bancos.len())),
        ("Cartões e compras", format!("{} cartão(ões) · {} compra(s)", d.cartoes.len(), d.compras.len())),
        ("Notas e documentos", d.contas.iter().filter(|c| eh_doc(c)).count().to_string()),
        ("Comprovantes anexados", s.and_then(Sessao::qtd_anexos).map_or_else(|| "—".into(), |n| n.to_string())),
        ("Extrato importado", format!("{} lançamento(s)", d.extrato.len())),
        ("Cofrinhos e aplicações", d.aplic.len().to_string()),
        ("Tamanho dos dados (cifrados)", s.and_then(Sessao::tamanho).map_or_else(|| "—".into(), tamanho)),
        ("Perfil", s.map_or_else(|| "Dados de exemplo".into(), |s| s.perfil().to_owned())),
    ];
    cf.set_resumo(modelo(linhas.into_iter().map(|(a, b)| InfoPar { a: a.into(), b: b.into() }).collect()));
}

pub(crate) fn backup_agora(ui: &Principal, est: &Estado, aviso: &str) {
    let mut e = est.borrow_mut();
    match fazer(&mut e) {
        Ok(_) => {
            crate::mostrar(ui, &e);
            servicos::avisar(ui, aviso);
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ {}", erro.0)),
    }
}

fn escolher_pasta(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_SALVAR é a pasta escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SALVAR").ok()).flatten();
    let atual = pasta(&est.borrow());
    // o diálogo fica fora do borrow: enquanto ele está aberto, o relógio do app continua rodando
    let Some(p) = teste.map(PathBuf::from).or_else(|| {
        rfd::FileDialog::new().set_title("Pasta para os backups automáticos").set_directory(&atual).pick_folder()
    }) else {
        return;
    };
    est.borrow_mut().dados.cfg.extras.insert("pastaBackup".into(), p.display().to_string().into());
    backup_agora(ui, est, "📁 Pasta escolhida e backup feito");
}

fn abrir_pasta(ui: &Principal, est: &Estado) {
    let p = pasta(&est.borrow());
    if let Err(erro) = std::fs::create_dir_all(&p).and_then(|()| open::that_detached(&p)) {
        servicos::avisar(ui, &format!("⚠️ Não consegui abrir a pasta: {erro}"));
    }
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
    if super::super::relatorio::salvar_como(ui, &nome, "Backup legível (JSON)", "json", json.as_bytes()).is_some() {
        let mut e = est.borrow_mut();
        // conta para o lembrete de backup, como no original
        e.dados.cfg.extras.insert("ultimoExport".into(), agora_iso().into());
        gravar(ui, &mut e);
        servicos::avisar(ui, "💾 Backup legível salvo");
    }
}

/// Volta o perfil a um perfil novo (categorias padrão). Como o original, ficam a pasta de backup, a da sincronização
/// e o `dispositivo` (mais o registro do último backup).
fn limpar(ui: &Principal, e: &mut AppEstado) {
    let manter: Vec<(String, Value)> = ["pastaBackup", "ultimoBackup", "pastaSync"]
        .into_iter()
        .filter_map(|k| e.dados.cfg.extras.get(k).map(|v| (k.to_owned(), v.clone())))
        .collect();
    let dispositivo = e.dados.cfg.dispositivo.take();
    e.dados = acesso::dados_novos();
    e.dados.cfg.extras.extend(manter);
    if dispositivo.is_some() {
        e.dados.cfg.dispositivo = dispositivo;
    }
    e.mes = an::mes_de(&e.dados.cfg, e.hoje);
    gravar(ui, e);
    if let Some(s) = &e.sessao {
        // sem contas, todos os comprovantes ficam sem dono
        let _ = s.apagar_anexos_orfaos(&e.dados);
    }
    tema::atualizar(ui, &e.dados.cfg.extras);
    servicos::avisar(ui, "🗑️ Dados apagados. A senha e o PIN continuam os mesmos.");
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
    c.on_abrir_pasta(move || {
        if let Some(ui) = fraca.upgrade() {
            abrir_pasta(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_exportar_json(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(
            &ui,
            "O arquivo .json fica sem cifra: quem abrir vê todos os seus dados. Ele serve para levar os dados a outro programa. Salvar mesmo assim?",
            move || {
                if let Some(ui) = fraca.upgrade() {
                    exportar_json(&ui, &est);
                }
            },
        );
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_apagar_tudo(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(
            &ui,
            "Apagar TODOS os dados deste perfil? Antes, uma cópia vai para a pasta de backups.",
            move || {
                let Some(ui) = fraca.upgrade() else { return };
                let (fraca, est) = (ui.as_weak(), est.clone());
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
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let pergunta = (fc_vault::pergunta::PERGUNTAS[0].to_owned(), "Rex".to_owned());
        let s = Sessao::criar_com(raiz.path(), "Casa", &senha, &d, fc_vault::Kdf::MINIMO, &pergunta).unwrap();
        let mut e = AppEstado::novo(d, chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        e.sessao = Some(s);
        let destino = raiz.path().join("bk");
        e.dados.cfg.extras.insert("pastaBackup".into(), destino.display().to_string().into());
        std::fs::create_dir_all(&destino).unwrap();
        let arq = fazer(&mut e).unwrap();
        assert!(arq.starts_with(&destino) && arq.exists());
        assert!(ultimo(&e).is_some(), "anota o último backup");
        assert_eq!(fc_sync::backup::listar(&destino, "Casa").len(), 1);
        e.sessao = None;
        assert!(fazer(&mut e).is_err(), "sem perfil aberto não há backup");
    }
}
