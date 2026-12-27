//! Registro de erros: `erros.txt`, na pasta dos perfis. Só a data, a versão e o lugar do código; nunca a mensagem, que
//! pode trazer um nome ou um valor.

use std::io::Write;

/// Acima disto o arquivo recomeça: um erro repetido não enche o disco.
const LIMITE: u64 = 100_000;

fn linha(lugar: &str) -> String {
    format!("{} v{} {lugar}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), env!("CARGO_PKG_VERSION"))
}

/// Anota toda falha do programa, também as das tarefas de fundo.
pub fn ligar() {
    let padrao = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let lugar = p.location().map_or_else(|| "?".to_owned(), |l| format!("{}:{}", l.file(), l.line()));
        let caminho = crate::acesso::raiz().join("erros.txt");
        let cheio = std::fs::metadata(&caminho).is_ok_and(|m| m.len() > LIMITE);
        let arquivo = std::fs::OpenOptions::new().create(true).write(true).append(!cheio).truncate(cheio).open(caminho);
        if let Ok(mut f) = arquivo {
            let _ = f.write_all(linha(&lugar).as_bytes());
        }
        padrao(p);
    }));
}
