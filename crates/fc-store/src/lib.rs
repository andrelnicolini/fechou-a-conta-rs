//! Banco SQLite criptografado (SQLCipher): um arquivo por perfil, aberto com a chave crua vinda do cofre.
//! Este crate não conhece senha.

pub mod anexos;
pub mod copia;
pub mod esquema;
pub mod migracoes;
pub mod repositorios;

use std::fmt::Write as _;
use std::path::Path;

use fc_core::config::com_padrao;
use fc_core::entidades::Dados;
use rusqlite::{Connection, OpenFlags, Transaction};
use secrecy::{ExposeSecret, SecretBox};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

pub use repositorios::Entidade;
use repositorios::{gravar_tabela, ler_tabela};

#[derive(Debug, thiserror::Error)]
pub enum ErroBase {
    #[error("chave errada ou arquivo que não é um banco do Fechou a Conta!")]
    ChaveErrada,
    #[error("erro no banco: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("erro de JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("erro ao atualizar o banco: {0}")]
    Migracao(#[from] rusqlite_migration::Error),
    #[error("banco danificado: {}", .0.join("; "))]
    Integridade(Vec<String>),
}

/// Conexão aberta com o banco de um perfil.
pub struct Base {
    conn: Connection,
}

/// Abre (ou cria) o arquivo com `PRAGMA key` e confere a chave na primeira leitura.
pub(crate) fn abrir_conexao(caminho: &Path, chave: &SecretBox<[u8; 32]>) -> Result<Connection, ErroBase> {
    let c = Connection::open_with_flags(caminho, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
    let mut sql = Zeroizing::new(String::with_capacity(80));
    sql.push_str("PRAGMA key = \"x'");
    for b in chave.expose_secret() {
        let _ = write!(sql, "{b:02X}");
    }
    sql.push_str("'\";");
    c.execute_batch(&sql)?;
    // chave crua (x'…'): o SQLCipher não roda PBKDF2 a cada abertura; quem deriva da senha é o cofre
    c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|_| ErroBase::ChaveErrada)?;
    Ok(c)
}

impl Base {
    /// # Errors
    /// `ChaveErrada`, erro de SQL ou de migração.
    pub fn abrir(caminho: &Path, chave: &SecretBox<[u8; 32]>) -> Result<Self, ErroBase> {
        let mut conn = abrir_conexao(caminho, chave)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        migracoes::MIGRACOES.to_latest(&mut conn)?;
        Ok(Self { conn })
    }

    #[must_use]
    pub fn conexao(&self) -> &Connection {
        &self.conn
    }

    /// Roda `f` numa transação: tudo ou nada.
    ///
    /// # Errors
    /// O erro de `f` (e então nada do que `f` fez fica gravado) ou do commit.
    pub fn transacao<R>(&mut self, f: impl FnOnce(&Transaction<'_>) -> Result<R, ErroBase>) -> Result<R, ErroBase> {
        let tx = self.conn.transaction()?;
        let r = f(&tx)?;
        tx.commit()?;
        Ok(r)
    }

    /// Todas as coleções do perfil (o equivalente ao `carregar()` do original, com os padrões de `cfg`).
    ///
    /// # Errors
    /// Erro de SQL ou JSON.
    pub fn carregar_dados(&self) -> Result<Dados, ErroBase> {
        let c = &self.conn;
        let mut cfg = Map::new();
        let mut st = c.prepare("SELECT chave, valor_json FROM cfg")?;
        for linha in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = linha?;
            cfg.insert(k, serde_json::from_str(&v)?);
        }
        Ok(Dados {
            contas: ler_tabela(c, "contas")?,
            receb: ler_tabela(c, "receb")?,
            bancos: ler_tabela(c, "bancos")?,
            aplic: ler_tabela(c, "aplic")?,
            pix: ler_tabela(c, "pix")?,
            extrato: ler_tabela(c, "extrato")?,
            cats: ler_tabela(c, "cats")?,
            plats: ler_tabela(c, "plats")?,
            fixas: ler_tabela(c, "fixas")?,
            regras: ler_tabela(c, "regras")?,
            cartoes: ler_tabela(c, "cartoes")?,
            compras: ler_tabela(c, "compras")?,
            lojas: ler_tabela(c, "lojas")?,
            favs: ler_tabela(c, "favs")?,
            saldos: ler_tabela(c, "saldos")?,
            eu: ler_tabela(c, "eu")?,
            cfg: com_padrao(Value::Object(cfg))?,
        })
    }

    /// Substitui tudo pelo conteúdo de `d`, numa transação só.
    ///
    /// # Errors
    /// Erro de SQL ou JSON; nesse caso o banco fica como estava.
    pub fn gravar_dados(&mut self, d: &Dados) -> Result<(), ErroBase> {
        self.transacao(|c| {
            gravar_tabela(c, "contas", &d.contas)?;
            gravar_tabela(c, "receb", &d.receb)?;
            gravar_tabela(c, "bancos", &d.bancos)?;
            gravar_tabela(c, "aplic", &d.aplic)?;
            gravar_tabela(c, "pix", &d.pix)?;
            gravar_tabela(c, "extrato", &d.extrato)?;
            gravar_tabela(c, "cats", &d.cats)?;
            gravar_tabela(c, "plats", &d.plats)?;
            gravar_tabela(c, "fixas", &d.fixas)?;
            gravar_tabela(c, "regras", &d.regras)?;
            gravar_tabela(c, "cartoes", &d.cartoes)?;
            gravar_tabela(c, "compras", &d.compras)?;
            gravar_tabela(c, "lojas", &d.lojas)?;
            gravar_tabela(c, "favs", &d.favs)?;
            gravar_tabela(c, "saldos", &d.saldos)?;
            gravar_tabela(c, "eu", &d.eu)?;
            gravar_cfg(c, &d.cfg)
        })
    }

    /// # Errors
    /// Ver `copia::copiar_cifrado`.
    pub fn copiar_cifrado(&self, destino: &Path, chave: &SecretBox<[u8; 32]>) -> Result<(), ErroBase> {
        copia::copiar_cifrado(&self.conn, destino, chave)
    }

    /// Valor da tabela `meta` (dados locais do perfil que não vão para backup nem sincronização, como o PIN).
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn ler_meta(&self, chave: &str) -> Result<Option<String>, ErroBase> {
        use rusqlite::OptionalExtension;
        Ok(self.conn.query_row("SELECT valor FROM meta WHERE chave = ?1", [chave], |r| r.get(0)).optional()?.flatten())
    }

    /// Grava (`Some`) ou apaga (`None`) um valor da tabela `meta`.
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn gravar_meta(&self, chave: &str, valor: Option<&str>) -> Result<(), ErroBase> {
        match valor {
            Some(v) => self.conn.execute("INSERT OR REPLACE INTO meta (chave, valor) VALUES (?1, ?2)", [chave, v])?,
            None => self.conn.execute("DELETE FROM meta WHERE chave = ?1", [chave])?,
        };
        Ok(())
    }

    /// # Errors
    /// Ver `copia::verificar_integridade`.
    pub fn verificar_integridade(&self) -> Result<(), ErroBase> {
        copia::verificar_integridade(&self.conn)
    }
}

/// Uma linha por chave de `cfg`, para a sincronização poder separar as locais (`CFG_LOCAL`).
fn gravar_cfg(c: &Connection, cfg: &fc_core::config::Config) -> Result<(), ErroBase> {
    c.execute("DELETE FROM cfg", [])?;
    let Value::Object(m) = serde_json::to_value(cfg)? else { return Ok(()) };
    let mut st = c.prepare_cached("INSERT INTO cfg (chave, valor_json) VALUES (?1, ?2)")?;
    for (k, v) in m {
        st.execute([k, v.to_string()])?;
    }
    Ok(())
}
