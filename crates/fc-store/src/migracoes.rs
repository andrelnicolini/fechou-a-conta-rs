//! Migrações em ordem; a versão fica no `user_version` do SQLite.

use rusqlite_migration::{M, Migrations};

use crate::esquema;

const LISTA: &[M<'static>] = &[M::up(esquema::M001)];
pub static MIGRACOES: Migrations<'static> = Migrations::from_slice(LISTA);

#[cfg(test)]
mod testes {
    #[test]
    fn migracoes_validas() {
        super::MIGRACOES.validate().unwrap();
    }
}
