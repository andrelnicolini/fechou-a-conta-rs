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
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zeroize::Zeroizing;

pub use repositorios::Entidade;
use repositorios::{gravar_tabela, ler_o_que_der};

#[derive(Debug, thiserror::Error)]
pub enum ErroBase {
    #[error("chave errada ou arquivo que não é um banco do Fechou a Conta!")]
    ChaveErrada,
    #[error("o arquivo dos dados não está na pasta do perfil")]
    Ausente,
    #[error("os dados foram gravados por uma versão mais nova do app")]
    VersaoNova,
    #[error("erro no banco: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("erro de JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("erro ao atualizar o banco: {0}")]
    Migracao(rusqlite_migration::Error),
    #[error("banco danificado: {}", .0.join("; "))]
    Integridade(Vec<String>),
}

impl ErroBase {
    /// O arquivo dos dados está estragado ou sumiu (com a chave certa, só um backup resolve).
    #[must_use]
    pub fn danificado(&self) -> bool {
        use rusqlite::ErrorCode as C;
        match self {
            Self::ChaveErrada | Self::Ausente | Self::Integridade(_) => true,
            Self::Sql(e) => matches!(e.sqlite_error_code(), Some(C::DatabaseCorrupt | C::NotADatabase)),
            _ => false,
        }
    }
}

impl From<rusqlite_migration::Error> for ErroBase {
    fn from(e: rusqlite_migration::Error) -> Self {
        use rusqlite_migration::{Error as E, MigrationDefinitionError as D};
        match e {
            E::MigrationDefinition(D::DatabaseTooFarAhead) => Self::VersaoNova,
            outro => Self::Migracao(outro),
        }
    }
}

/// Uma linha que esta versão não consegue ler: sai das coleções, mas o texto dela é devolvido para ser guardado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ilegivel {
    pub tabela: String,
    pub dados: String,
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
    c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|e| {
        // só "não é um banco" quer dizer chave errada; arquivo ocupado ou erro de disco é outra coisa
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::NotADatabase) { ErroBase::ChaveErrada } else { e.into() }
    })?;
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

    /// Abre o banco de um perfil que já existe: sem o arquivo (ou com ele vazio), o SQLite criaria outro em branco e
    /// pareceria que os dados sumiram.
    ///
    /// # Errors
    /// `Ausente` e os de `abrir`.
    pub fn abrir_existente(caminho: &Path, chave: &SecretBox<[u8; 32]>) -> Result<Self, ErroBase> {
        if std::fs::metadata(caminho).map_or(0, |m| m.len()) == 0 {
            return Err(ErroBase::Ausente);
        }
        Self::abrir(caminho, chave)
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
    /// Erro de SQL, ou `Integridade` se alguma linha não pôde ser lida.
    pub fn carregar_dados(&self) -> Result<Dados, ErroBase> {
        let (d, ruins) = self.carregar_o_que_der()?;
        if ruins.is_empty() {
            Ok(d)
        } else {
            Err(ErroBase::Integridade(ruins.into_iter().map(|r| format!("linha ilegível em {}", r.tabela)).collect()))
        }
    }

    /// Como `carregar_dados`, mas uma linha estragada não impede as outras de abrir: ela volta na lista.
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn carregar_o_que_der(&self) -> Result<(Dados, Vec<Ilegivel>), ErroBase> {
        let c = &self.conn;
        let mut ruins = Vec::new();
        let r = &mut ruins;
        let mut cfg = Map::new();
        let mut st = c.prepare("SELECT chave, valor_json FROM cfg")?;
        for linha in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (k, v) = linha?;
            // cada opção é conferida sozinha: uma estragada volta ao padrão sem levar as outras junto
            match serde_json::from_str::<Value>(&v) {
                Ok(x) if com_padrao(Value::Object(Map::from_iter([(k.clone(), x.clone())]))).is_ok() => {
                    cfg.insert(k, x);
                }
                _ => r.push(Ilegivel { tabela: format!("cfg.{k}"), dados: v }),
            }
        }
        let d = Dados {
            contas: ler_o_que_der(c, "contas", r)?,
            receb: ler_o_que_der(c, "receb", r)?,
            bancos: ler_o_que_der(c, "bancos", r)?,
            aplic: ler_o_que_der(c, "aplic", r)?,
            pix: ler_o_que_der(c, "pix", r)?,
            extrato: ler_o_que_der(c, "extrato", r)?,
            cats: ler_o_que_der(c, "cats", r)?,
            plats: ler_o_que_der(c, "plats", r)?,
            fixas: ler_o_que_der(c, "fixas", r)?,
            regras: ler_o_que_der(c, "regras", r)?,
            cartoes: ler_o_que_der(c, "cartoes", r)?,
            compras: ler_o_que_der(c, "compras", r)?,
            lojas: ler_o_que_der(c, "lojas", r)?,
            favs: ler_o_que_der(c, "favs", r)?,
            saldos: ler_o_que_der(c, "saldos", r)?,
            eu: ler_o_que_der(c, "eu", r)?,
            cfg: com_padrao(Value::Object(cfg))?,
        };
        Ok((d, ruins))
    }

    /// Substitui tudo pelo conteúdo de `d`, numa transação só.
    ///
    /// # Errors
    /// Erro de SQL ou JSON; nesse caso o banco fica como estava.
    pub fn gravar_dados(&mut self, d: &Dados) -> Result<(), ErroBase> {
        self.gravar_mudancas(d, None)
    }

    /// Como `gravar_dados`, mas só reescreve as coleções diferentes das de `antes` (o que está gravado agora).
    ///
    /// # Errors
    /// Como `gravar_dados`.
    pub fn gravar_mudancas(&mut self, d: &Dados, antes: Option<&Dados>) -> Result<(), ErroBase> {
        macro_rules! gravar {
            ($c:ident: $($t:ident)*) => {$(
                if antes.is_none_or(|a| a.$t != d.$t) {
                    gravar_tabela($c, stringify!($t), &d.$t)?;
                }
            )*};
        }
        self.transacao(|c| {
            gravar!(c: contas receb bancos aplic pix extrato cats plats fixas regras cartoes compras lojas favs saldos eu);
            if antes.is_none_or(|a| a.cfg != d.cfg) {
                gravar_cfg(c, &d.cfg)?;
            }
            Ok(())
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
