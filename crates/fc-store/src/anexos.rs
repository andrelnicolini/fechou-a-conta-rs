//! Arquivos presos a contas (fotos, PDFs e XMLs de notas), guardados cifrados dentro do próprio banco.

use rusqlite::{Connection, OptionalExtension, params};

use crate::ErroBase;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anexo {
    pub id: String,
    /// "conta" (o original só prende anexos em contas).
    pub dono_tipo: String,
    pub dono_id: String,
    pub nome: String,
    pub mime: String,
    pub dados: Vec<u8>,
    /// ISO 8601.
    pub criado_em: String,
}

/// Grava (ou substitui) um anexo.
///
/// # Errors
/// Erro de SQL.
pub fn guardar(c: &Connection, a: &Anexo) -> Result<(), ErroBase> {
    c.execute(
        "INSERT OR REPLACE INTO anexos (id, dono_tipo, dono_id, nome, mime, dados, criado_em) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![a.id, a.dono_tipo, a.dono_id, a.nome, a.mime, a.dados, a.criado_em],
    )?;
    Ok(())
}

/// # Errors
/// Erro de SQL.
pub fn ler(c: &Connection, id: &str) -> Result<Option<Anexo>, ErroBase> {
    Ok(c.query_row(
        "SELECT id, dono_tipo, dono_id, nome, mime, dados, criado_em FROM anexos WHERE id = ?1",
        [id],
        |r| {
            Ok(Anexo {
                id: r.get(0)?,
                dono_tipo: r.get(1)?,
                dono_id: r.get(2)?,
                nome: r.get(3)?,
                mime: r.get(4)?,
                dados: r.get(5)?,
                criado_em: r.get(6)?,
            })
        },
    )
    .optional()?)
}

/// # Errors
/// Erro de SQL.
pub fn apagar(c: &Connection, id: &str) -> Result<bool, ErroBase> {
    Ok(c.execute("DELETE FROM anexos WHERE id = ?1", [id])? > 0)
}
