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

/// Quantos anexos há no banco ("O que está guardado").
///
/// # Errors
/// Erro de SQL.
pub fn contar(c: &Connection) -> Result<usize, ErroBase> {
    let n: i64 = c.query_row("SELECT count(*) FROM anexos", [], |r| r.get(0))?;
    Ok(usize::try_from(n).unwrap_or(0))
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

/// Apaga os anexos que nenhuma conta usa mais (conta excluída, nota tirada, arquivo removido). Roda ao abrir
/// o perfil, e não na hora, para o "Desfazer" das telas ainda achar os arquivos. Devolve quantos apagou.
///
/// # Errors
/// Erro de SQL.
pub fn apagar_orfaos(c: &Connection, usados: &[&str]) -> Result<usize, ErroBase> {
    let ids: Vec<String> =
        c.prepare("SELECT id FROM anexos")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut n = 0;
    for id in ids.iter().filter(|id| !usados.contains(&id.as_str())) {
        n += usize::from(apagar(c, id)?);
    }
    Ok(n)
}
