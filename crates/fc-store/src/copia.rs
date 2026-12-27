//! Cópia consistente do banco (já cifrada) e verificação de integridade.

use std::path::Path;
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::backup::Backup;
use secrecy::SecretBox;

use crate::{ErroBase, abrir_conexao};

/// Copia o banco inteiro para `destino` pela API de backup do SQLite, com o destino aberto antes com a chave:
/// a cópia nunca existe sem cifra, nem pela metade se o app gravar durante a cópia.
///
/// # Errors
/// Erro de SQL ou de arquivo.
pub fn copiar_cifrado(origem: &Connection, destino: &Path, chave: &SecretBox<[u8; 32]>) -> Result<(), ErroBase> {
    let mut d = abrir_conexao(destino, chave)?;
    Backup::new(origem, &mut d)?.run_to_completion(256, Duration::ZERO, None)?;
    d.pragma_update(None, "journal_mode", "DELETE")?; // a cópia é um arquivo só, sem -wal ao lado
    // uma cópia que não abre não protege nada: confere antes de dizer que deu certo
    verificar_integridade(&d)
}

/// `cipher_integrity_check` (páginas adulteradas) + `quick_check` (estrutura).
///
/// # Errors
/// `Integridade` com os problemas encontrados.
pub fn verificar_integridade(c: &Connection) -> Result<(), ErroBase> {
    let mut problemas: Vec<String> =
        c.prepare("PRAGMA cipher_integrity_check")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let quick: Vec<String> = c.prepare("PRAGMA quick_check")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    problemas.extend(quick.into_iter().filter(|q| q != "ok"));
    if problemas.is_empty() { Ok(()) } else { Err(ErroBase::Integridade(problemas)) }
}
