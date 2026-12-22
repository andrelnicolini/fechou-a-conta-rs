//! Backup cifrado `.fcbak`: um ZIP com `manifesto.json`, a cópia do `chaves.json` e o `dados.db` (que já é
//! cifrado). Abre com a senha da época do backup ou com a pergunta secreta (ou o código de recuperação) da época. Rodízio por perfil.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Utc};
use fc_core::entidades::Dados;
use fc_legacy::exportar::backup_v4;
use fc_store::{Base, ErroBase};
use fc_vault::{Cofre, ErroCofre};
use secrecy::SecretBox;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

pub const EXTENSAO: &str = "fcbak";
const MANIFESTO: &str = "manifesto.json";
const CHAVES: &str = "chaves.json";
const BANCO: &str = "dados.db";
/// Rodízio: quantos backups de cada perfil ficam (o original aceita de 5 a 500; padrão 30).
pub const MANTER_PADRAO: usize = 30;
/// Tamanho máximo de cada parte ao restaurar (proteção contra ZIP malicioso).
const MAX_BANCO: u64 = 4 * 1024 * 1024 * 1024;
const MAX_PEQUENO: u64 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ErroBackup {
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("arquivo de backup inválido: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("arquivo de backup inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Base(#[from] ErroBase),
    #[error("{0}")]
    Cofre(#[from] ErroCofre),
    #[error("a pasta de destino já tem um perfil: restaure numa pasta vazia")]
    NaoVazia,
    #[error("arquivo de backup inválido: {0}")]
    Invalido(&'static str),
}

/// O que vai escrito dentro do backup, para conferir antes de restaurar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifesto {
    pub versao: u32,
    pub app: String,
    pub perfil: String,
    pub criado_em: String,
}

/// Parte do nome do arquivo que identifica o perfil (só letras, números e hífen).
fn slug(perfil: &str) -> String {
    let s: String = perfil.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
    let s = s.trim_matches('-').to_owned();
    if s.is_empty() { "perfil".into() } else { s }
}

fn prefixo(perfil: &str) -> String {
    format!("fechou-a-conta_{}_", slug(perfil))
}

/// Pasta escolhida pelo usuário; se ela sumiu (OneDrive desconectado, pendrive), a padrão.
#[must_use]
pub fn pasta_destino(escolhida: Option<&Path>, padrao: &Path) -> PathBuf {
    escolhida.filter(|p| p.is_dir()).map_or_else(|| padrao.to_path_buf(), Path::to_path_buf)
}

/// Já passou o intervalo `backupHoras` (padrão 6) desde o último backup?
#[must_use]
pub fn vencido(ultimo: Option<DateTime<Utc>>, agora: DateTime<Utc>, horas: u32) -> bool {
    let horas = if horas == 0 { 6 } else { horas };
    ultimo.is_none_or(|u| agora.signed_duration_since(u) > chrono::Duration::hours(i64::from(horas)))
}

/// Faz o backup do perfil aberto em `destino` e apaga os mais antigos do mesmo perfil além de `manter`.
/// `pasta_perfil` é onde está o `chaves.json`. Devolve o caminho do arquivo criado.
///
/// # Errors
/// Erro de arquivo, do banco ou do ZIP. O arquivo só aparece com o nome final quando está completo.
pub fn fazer(
    base: &Base,
    chave: &SecretBox<[u8; 32]>,
    pasta_perfil: &Path,
    destino: &Path,
    perfil: &str,
    agora: DateTime<Local>,
    manter: usize,
) -> Result<PathBuf, ErroBackup> {
    fs::create_dir_all(destino)?;
    let nome = format!("{}{}.{EXTENSAO}", prefixo(perfil), agora.format("%Y-%m-%d_%H%M%S"));
    let final_ = destino.join(&nome);
    let tmp_db = destino.join(format!(".{nome}.db.tmp"));
    let tmp_zip = destino.join(format!(".{nome}.tmp"));
    let feito = (|| -> Result<(), ErroBackup> {
        let _ = fs::remove_file(&tmp_db);
        base.copiar_cifrado(&tmp_db, chave)?;
        let manifesto = Manifesto {
            versao: 1,
            app: "Fechou a Conta!".into(),
            perfil: perfil.into(),
            criado_em: agora.to_rfc3339(),
        };
        let mut z = zip::ZipWriter::new(fs::File::create(&tmp_zip)?);
        let opc = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file(MANIFESTO, opc)?;
        z.write_all(&serde_json::to_vec_pretty(&manifesto)?)?;
        z.start_file(CHAVES, opc)?;
        z.write_all(&Cofre::exportar_envelope(pasta_perfil)?)?;
        // o banco já é cifrado: comprimir não ganha nada
        z.start_file(
            BANCO,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true),
        )?;
        std::io::copy(&mut fs::File::open(&tmp_db)?, &mut z)?;
        z.finish()?.sync_all()?;
        fs::rename(&tmp_zip, &final_)?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp_db);
    if feito.is_err() {
        let _ = fs::remove_file(&tmp_zip);
    }
    feito?;
    rodizio(destino, perfil, manter)?;
    Ok(final_)
}

/// Backups deste perfil na pasta, do mais antigo para o mais novo (o nome tem a data).
#[must_use]
pub fn listar(pasta: &Path, perfil: &str) -> Vec<PathBuf> {
    let pre = prefixo(perfil);
    let fim = format!(".{EXTENSAO}");
    let mut v: Vec<PathBuf> = fs::read_dir(pasta).map_or_else(
        |_| Vec::new(),
        |it| {
            it.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&pre) && n.ends_with(&fim))
                })
                .collect()
        },
    );
    v.sort();
    v
}

/// Apaga os backups mais antigos **deste perfil** além de `manter` (limitado a 5..=500).
///
/// # Errors
/// Erro ao apagar um arquivo.
pub fn rodizio(pasta: &Path, perfil: &str, manter: usize) -> Result<usize, ErroBackup> {
    let manter = manter.clamp(5, 500);
    let v = listar(pasta, perfil);
    let sobra = v.len().saturating_sub(manter);
    for p in &v[..sobra] {
        fs::remove_file(p)?;
    }
    Ok(sobra)
}

fn ler_parte(z: &mut zip::ZipArchive<fs::File>, nome: &str, max: u64) -> Result<Vec<u8>, ErroBackup> {
    let f = z.by_name(nome)?;
    if f.size() > max {
        return Err(ErroBackup::Invalido("parte grande demais"));
    }
    let mut v = Vec::new();
    f.take(max + 1).read_to_end(&mut v)?;
    if v.len() as u64 > max {
        return Err(ErroBackup::Invalido("parte grande demais"));
    }
    Ok(v)
}

/// Lê só o manifesto (para mostrar de que perfil e de quando é o backup).
///
/// # Errors
/// Se não for um `.fcbak`.
pub fn manifesto(arquivo: &Path) -> Result<Manifesto, ErroBackup> {
    let mut z = zip::ZipArchive::new(fs::File::open(arquivo)?)?;
    let m: Manifesto = serde_json::from_slice(&ler_parte(&mut z, MANIFESTO, MAX_PEQUENO)?)?;
    if m.versao != 1 {
        return Err(ErroBackup::Invalido("versão desconhecida"));
    }
    Ok(m)
}

/// Restaura o backup numa pasta de perfil vazia (`chaves.json` + `dados.db`). Depois disso o perfil abre com
/// `Cofre::desbloquear` (senha da época) ou `Cofre::recuperar_pergunta` / `recuperar_hello` / `recuperar_codigo`.
///
/// # Errors
/// `NaoVazia` se a pasta já tem um perfil; arquivo inválido; erro de arquivo.
pub fn restaurar(arquivo: &Path, pasta_perfil: &Path) -> Result<Manifesto, ErroBackup> {
    if pasta_perfil.join(CHAVES).exists() || pasta_perfil.join(BANCO).exists() {
        return Err(ErroBackup::NaoVazia);
    }
    let m = manifesto(arquivo)?;
    let mut z = zip::ZipArchive::new(fs::File::open(arquivo)?)?;
    let chaves = ler_parte(&mut z, CHAVES, MAX_PEQUENO)?;
    fs::create_dir_all(pasta_perfil)?;
    let tmp = pasta_perfil.join(format!("{BANCO}.tmp"));
    {
        let f = z.by_name(BANCO)?;
        if f.size() > MAX_BANCO {
            return Err(ErroBackup::Invalido("banco grande demais"));
        }
        let mut saida = fs::File::create(&tmp)?;
        std::io::copy(&mut f.take(MAX_BANCO), &mut saida)?;
        saida.sync_all()?;
    }
    fs::rename(&tmp, pasta_perfil.join(BANCO))?;
    fs::write(pasta_perfil.join(CHAVES), chaves)?;
    Ok(m)
}

/// "Exportar JSON legível": backup v4 do original, **sem cifra** (a interface avisa antes).
///
/// # Errors
/// Nunca na prática (só se o JSON não puder ser montado).
pub fn exportar_json_legivel(d: &Dados, perfil: &str) -> Result<String, ErroBackup> {
    Ok(serde_json::to_string_pretty(&backup_v4(d, perfil))?)
}
