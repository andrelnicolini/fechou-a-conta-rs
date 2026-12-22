//! Converte as fontes `.woff2` de `reference/fonts/` para `.ttf` em `app/fonts/` e copia as licenças.
//! Uso: `cargo run -p fontes` na raiz do workspace.
use std::{fs, path::Path};

fn main() {
    let (origem, destino) = (Path::new("reference/fonts"), Path::new("app/fonts"));
    fs::create_dir_all(destino).expect("criar app/fonts");
    let mut n = 0;
    for e in fs::read_dir(origem).expect("reference/fonts existe? rode na raiz do workspace") {
        let p = e.unwrap().path();
        let nome = p.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(base) = nome.strip_suffix(".woff2") {
            let ttf = wuff::decompress_woff2(&fs::read(&p).unwrap()).unwrap_or_else(|e| panic!("{nome}: {e:?}"));
            assert!(ttf.starts_with(&[0, 1, 0, 0]) || ttf.starts_with(b"OTTO"), "{nome}: não virou TTF/OTF");
            fs::write(destino.join(format!("{base}.ttf")), ttf).unwrap();
            n += 1;
        } else if nome.ends_with("-LICENSE.txt") {
            fs::copy(&p, destino.join(&nome)).unwrap();
        }
    }
    println!("{n} fontes convertidas em {}", destino.display());
}
