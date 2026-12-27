//! Espera crescente depois de erros (1 s, 2 s, 4 s… até 30 s), contada em `tentativas.json`, separado do
//! `chaves.json`: apagar este arquivo só zera a espera, não abre nada.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{ErroCofre, gravar_atomico};

pub(crate) const ARQUIVO: &str = "tentativas.json";

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Tentativas {
    erros: u32,
    /// Segundos desde 1970 do último erro.
    ultimo: u64,
}

impl Tentativas {
    pub(crate) fn ler(dir: &Path) -> Self {
        std::fs::read(dir.join(ARQUIVO)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Segundos que ainda faltam esperar em `agora`.
    pub(crate) fn falta(&self, agora: u64) -> u64 {
        if self.erros == 0 {
            return 0;
        }
        let espera = (1u64 << (self.erros - 1).min(5)).min(30);
        (self.ultimo + espera).saturating_sub(agora)
    }

    pub(crate) fn conferir(dir: &Path, agora: u64) -> Result<(), ErroCofre> {
        let mut t = Self::ler(dir);
        if t.ultimo > agora {
            // o relógio do computador voltou: sem isto, a espera duraria até ele alcançar a hora do último erro
            t.ultimo = agora;
            gravar_atomico(&dir.join(ARQUIVO), &serde_json::to_vec(&t)?)?;
        }
        match t.falta(agora) {
            0 => Ok(()),
            segundos => Err(ErroCofre::Espere { segundos }),
        }
    }

    pub(crate) fn errou(dir: &Path, agora: u64) -> Result<(), ErroCofre> {
        let mut t = Self::ler(dir);
        t.erros = t.erros.saturating_add(1);
        t.ultimo = agora;
        gravar_atomico(&dir.join(ARQUIVO), &serde_json::to_vec(&t)?)
    }

    pub(crate) fn acertou(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(ARQUIVO)); // sem arquivo = sem espera
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn relogio_atrasado_nao_prende_ninguem() {
        let dir = tempfile::tempdir().unwrap();
        Tentativas::errou(dir.path(), 1_000_000).unwrap();
        assert!(Tentativas::conferir(dir.path(), 100).is_err(), "a espera normal continua");
        assert!(Tentativas::conferir(dir.path(), 105).is_ok());
    }

    #[test]
    fn espera_dobra_ate_30s() {
        let t = |erros| Tentativas { erros, ultimo: 100 }.falta(100);
        assert_eq!([t(0), t(1), t(2), t(3), t(5), t(6), t(40)], [0, 1, 2, 4, 16, 30, 30]);
        assert_eq!(Tentativas { erros: 3, ultimo: 100 }.falta(103), 1);
        assert_eq!(Tentativas { erros: 3, ultimo: 100 }.falta(104), 0);
    }
}
