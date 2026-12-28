//! Histórico de acessos do perfil: quando entrou e quando erraram a senha ou o PIN. Fica em `acessos.txt`, ao lado do
//! cofre, porque um erro de senha acontece antes de o banco abrir. Só tem datas: nem senha, nem nada digitado.

use std::path::Path;

use chrono::{Local, NaiveDateTime};

const ARQUIVO: &str = "acessos.txt";
const MAXIMO: usize = 200;
const FORMATO: &str = "%Y-%m-%dT%H:%M:%S";

pub const ENTROU: &str = "entrou";
pub const SENHA_NOVA: &str = "senha-nova";
pub const SENHA_ERRADA: &str = "senha";
pub const RESPOSTA_ERRADA: &str = "resposta";
pub const PIN_ERRADO: &str = "pin";

fn texto(o_que: &str) -> Option<&'static str> {
    Some(match o_que {
        ENTROU => "Entrou no app",
        SENHA_NOVA => "Entrou criando uma senha nova",
        SENHA_ERRADA => "⚠️ Senha errada",
        RESPOSTA_ERRADA => "⚠️ Resposta secreta errada",
        PIN_ERRADO => "⚠️ PIN errado",
        _ => return None,
    })
}

/// Anota agora. Uma falha aqui não impede ninguém de entrar.
pub fn anotar(pasta: &Path, o_que: &str) {
    if !pasta.is_dir() {
        return;
    }
    let arq = pasta.join(ARQUIVO);
    let antes = std::fs::read_to_string(&arq).unwrap_or_default();
    let nova = format!("{}|{o_que}", Local::now().format(FORMATO));
    let mut linhas: Vec<&str> = antes.lines().chain([nova.as_str()]).collect();
    linhas.drain(..linhas.len().saturating_sub(MAXIMO));
    let _ = std::fs::write(arq, linhas.join("\n"));
}

/// Do mais novo para o mais antigo; uma linha estragada fica de fora.
pub fn ler(pasta: &Path) -> Vec<(NaiveDateTime, &'static str)> {
    let t = std::fs::read_to_string(pasta.join(ARQUIVO)).unwrap_or_default();
    t.lines()
        .rev()
        .filter_map(|l| {
            let (quando, o_que) = l.split_once('|')?;
            Some((NaiveDateTime::parse_from_str(quando, FORMATO).ok()?, texto(o_que)?))
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn guarda_os_ultimos_e_pula_o_que_esta_estragado() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(ARQUIVO), "lixo\n2026-12-27T08:00:00|inventado\n").unwrap();
        for _ in 0..MAXIMO {
            anotar(dir.path(), ENTROU);
        }
        anotar(dir.path(), PIN_ERRADO);
        let l = ler(dir.path());
        assert_eq!((l.len(), l[0].1), (MAXIMO, "⚠️ PIN errado"));
        anotar(&dir.path().join("nao-existe"), ENTROU);
        assert!(!dir.path().join("nao-existe").exists(), "não cria pasta de perfil");
    }
}
