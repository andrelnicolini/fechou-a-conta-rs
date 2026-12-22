//! Prova do passo 0: o SQLCipher compila no Windows, cifra o arquivo e a cópia pela API de backup abre com a mesma chave.
use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::time::Duration;

const CHAVE: &str = "x'2DD29CA851E7B56E4697B0E1F08507293D761A05CE4D1B628663F411A8086D99'";
const ERRADA: &str = "x'0000000000000000000000000000000000000000000000000000000000000000'";

fn abrir(caminho: &std::path::Path, chave: &str) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(caminho, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
    c.pragma_update(None, "key", chave)?;
    // a chave só é conferida na primeira leitura
    c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
    Ok(c)
}

#[test]
fn banco_cifrado_abre_so_com_a_chave_certa_e_a_copia_tambem() {
    let pasta = tempfile::tempdir().unwrap();
    let db = pasta.path().join("perfil.db");
    {
        let c = abrir(&db, CHAVE).unwrap();
        let versao: String = c.query_row("PRAGMA cipher_version", [], |r| r.get(0)).unwrap();
        assert!(!versao.is_empty(), "não é SQLCipher");
        c.execute_batch("CREATE TABLE contas (id TEXT PRIMARY KEY, desc TEXT, centavos INTEGER); INSERT INTO contas VALUES ('a1', 'Conta de luz', 18745);").unwrap();
    }
    // o arquivo em disco não tem o texto às claras
    let bruto = std::fs::read(&db).unwrap();
    assert!(!bruto.windows(12).any(|j| j == b"Conta de luz"), "texto apareceu sem cifra");
    assert!(!bruto.starts_with(b"SQLite format 3"), "cabeçalho de SQLite comum");

    let c = abrir(&db, CHAVE).unwrap();
    let centavos: i64 = c.query_row("SELECT centavos FROM contas WHERE id = 'a1'", [], |r| r.get(0)).unwrap();
    assert_eq!(centavos, 18_745);
    assert!(abrir(&db, ERRADA).is_err(), "abriu com a chave errada");

    // cópia pela API de backup, com o destino aberto com a mesma chave
    let copia = pasta.path().join("copia.db");
    {
        let mut destino = abrir(&copia, CHAVE).unwrap();
        Backup::new(&c, &mut destino).unwrap().run_to_completion(64, Duration::ZERO, None).unwrap();
    }
    let d = abrir(&copia, CHAVE).unwrap();
    let desc: String = d.query_row("SELECT desc FROM contas", [], |r| r.get(0)).unwrap();
    assert_eq!(desc, "Conta de luz");
    assert!(abrir(&copia, ERRADA).is_err());
}
