//! Repositório genérico: listar, buscar, inserir, atualizar e apagar qualquer coleção com id.
//! As funções recebem `&Connection`, então servem igual dentro de uma `Transaction`.

use fc_core::entidades::{
    Aplicacao, Banco, Cartao, Categoria, ChavePix, Compra, Conta, ContaFixa, Favorecido, Fonte, LinhaExtrato, Loja,
    Recebimento, RegraCategoria, SaldoMes,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{ErroBase, Ilegivel};

/// Entidade guardada numa tabela de `esquema::M001`, identificada pela coluna gerada `id`.
pub trait Entidade: Serialize + DeserializeOwned {
    const TABELA: &'static str;
    fn chave(&self) -> &str;
}

macro_rules! entidade {
    ($($t:ty => $tabela:literal),* $(,)?) => {$(
        impl Entidade for $t {
            const TABELA: &'static str = $tabela;
            fn chave(&self) -> &str { self.id.as_str() }
        }
    )*};
}
entidade!(
    Conta => "contas", Recebimento => "receb", Banco => "bancos", Aplicacao => "aplic", ChavePix => "pix",
    LinhaExtrato => "extrato", Categoria => "cats", Fonte => "plats", ContaFixa => "fixas", Cartao => "cartoes",
    Compra => "compras", Loja => "lojas", Favorecido => "favs", SaldoMes => "saldos",
);

impl Entidade for RegraCategoria {
    const TABELA: &'static str = "regras";
    fn chave(&self) -> &str {
        &self.chave
    }
}

/// Todos os itens da tabela, na ordem em que foram gravados.
///
/// # Errors
/// Erro de SQL ou JSON inválido.
pub fn ler_tabela<T: DeserializeOwned>(c: &Connection, tabela: &str) -> Result<Vec<T>, ErroBase> {
    let mut st = c.prepare_cached(&format!("SELECT dados FROM {tabela} ORDER BY ordem"))?;
    let linhas = st.query_map([], |r| r.get::<_, String>(0))?;
    linhas.map(|l| Ok(serde_json::from_str(&l?)?)).collect()
}

/// Como `ler_tabela`, mas as linhas que não podem ser lidas vão para `ruins` em vez de parar tudo.
///
/// # Errors
/// Erro de SQL.
pub(crate) fn ler_o_que_der<T: DeserializeOwned>(
    c: &Connection,
    tabela: &str,
    ruins: &mut Vec<Ilegivel>,
) -> Result<Vec<T>, ErroBase> {
    let mut st = c.prepare_cached(&format!("SELECT dados FROM {tabela} ORDER BY ordem"))?;
    let mut v = Vec::new();
    for l in st.query_map([], |r| r.get::<_, String>(0))? {
        let dados = l?;
        match serde_json::from_str(&dados) {
            Ok(x) => v.push(x),
            Err(_) => ruins.push(Ilegivel { tabela: tabela.to_owned(), dados }),
        }
    }
    Ok(v)
}

/// # Errors
/// Erro de SQL ou de JSON.
pub fn gravar_tabela<T: Serialize>(c: &Connection, tabela: &str, itens: &[T]) -> Result<(), ErroBase> {
    c.execute(&format!("DELETE FROM {tabela}"), [])?;
    let mut st = c.prepare_cached(&format!("INSERT INTO {tabela} (dados) VALUES (?1)"))?;
    for x in itens {
        st.execute([serde_json::to_string(x)?])?;
    }
    Ok(())
}

/// # Errors
/// Erro de SQL ou de JSON.
pub fn listar<T: Entidade>(c: &Connection) -> Result<Vec<T>, ErroBase> {
    ler_tabela(c, T::TABELA)
}

/// # Errors
/// Erro de SQL ou de JSON.
pub fn buscar<T: Entidade>(c: &Connection, id: &str) -> Result<Option<T>, ErroBase> {
    let sql = format!("SELECT dados FROM {} WHERE id = ?1 ORDER BY ordem LIMIT 1", T::TABELA);
    let txt: Option<String> = c.prepare_cached(&sql)?.query_row([id], |r| r.get(0)).optional()?;
    txt.map(|t| serde_json::from_str(&t)).transpose().map_err(Into::into)
}

/// Acrescenta no fim da coleção.
///
/// # Errors
/// Erro de SQL ou de JSON.
pub fn inserir<T: Entidade>(c: &Connection, x: &T) -> Result<(), ErroBase> {
    c.prepare_cached(&format!("INSERT INTO {} (dados) VALUES (?1)", T::TABELA))?
        .execute([serde_json::to_string(x)?])?;
    Ok(())
}

/// Troca o item de mesmo id mantendo a posição. Devolve `false` se não havia.
///
/// # Errors
/// Erro de SQL ou de JSON.
pub fn atualizar<T: Entidade>(c: &Connection, x: &T) -> Result<bool, ErroBase> {
    let sql = format!("UPDATE {} SET dados = ?1 WHERE id = ?2", T::TABELA);
    Ok(c.prepare_cached(&sql)?.execute(params![serde_json::to_string(x)?, x.chave()])? > 0)
}

/// Devolve `false` se não havia.
///
/// # Errors
/// Erro de SQL.
pub fn apagar<T: Entidade>(c: &Connection, id: &str) -> Result<bool, ErroBase> {
    Ok(c.prepare_cached(&format!("DELETE FROM {} WHERE id = ?1", T::TABELA))?.execute([id])? > 0)
}
