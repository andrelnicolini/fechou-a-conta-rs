//! Abrir um arquivo guardado (nota, boleto, comprovante) no programa do computador.

use crate::estado::Estado;
use crate::{Principal, servicos};
use std::path::PathBuf;

/// Só o que o app sabe guardar: um arquivo com outra terminação poderia ser um programa.
const TIPOS: [&str; 13] =
    ["pdf", "png", "jpg", "jpeg", "webp", "xml", "txt", "gif", "bmp", "heic", "heif", "tif", "tiff"];

fn pasta() -> PathBuf {
    std::env::temp_dir().join("fechou-a-conta-comprovantes")
}

/// Um nome que vale no Windows, com a terminação conferida. `None` se o tipo não é dos que o app guarda.
fn nome_seguro(nome: &str) -> Option<String> {
    let (base, ext) = nome.rsplit_once('.')?;
    let ext = ext.to_lowercase();
    if !TIPOS.contains(&ext.as_str()) {
        return None;
    }
    let base: String =
        base.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { c } else { '_' }).take(80).collect();
    // o "comprovante" na frente evita os nomes reservados ("CON", "NUL")
    Some(format!("comprovante {}.{ext}", base.trim()))
}

/// As cópias abertas não são cifradas: saem do computador ao sair do perfil e ao abrir o app. As que ainda estão
/// abertas em outro programa ficam para a próxima vez.
pub fn limpar() {
    let _ = std::fs::remove_dir_all(pasta());
}

pub fn abrir(ui: &Principal, est: &Estado, id: &str) {
    let e = est.borrow();
    let nome = e.dados.contas.iter().flat_map(|c| c.anexos.iter().flatten()).find(|a| a.id.as_str() == id);
    let Some(nome) = nome.map(|a| a.nome.clone().unwrap_or_default()) else { return };
    let Some(arquivo) = nome_seguro(&nome) else {
        return servicos::avisar(ui, "⚠️ Não abri: o nome do arquivo não termina como PDF, foto, XML ou texto.");
    };
    let bytes = match e.sessao.as_ref().map(|s| s.ler_anexo(id)) {
        Some(Ok(Some(b))) => b,
        Some(Err(_)) => return servicos::avisar(ui, "⚠️ Não consegui ler esse arquivo."),
        _ => return servicos::avisar(ui, "Esse arquivo não está neste computador (foi guardado em outro aparelho)."),
    };
    let caminho = pasta().join(arquivo);
    let feito = std::fs::create_dir_all(pasta())
        .and_then(|()| std::fs::write(&caminho, bytes))
        .and_then(|()| open::that_detached(&caminho));
    if feito.is_err() {
        servicos::avisar(ui, "⚠️ Não consegui abrir. Se o arquivo já está aberto, feche e tente de novo.");
    }
}

#[cfg(test)]
mod testes {
    use super::nome_seguro;

    #[test]
    fn so_abre_documento_e_foto() {
        assert_eq!(nome_seguro("Conta de luz.PDF").as_deref(), Some("comprovante Conta de luz.pdf"));
        assert_eq!(nome_seguro("..\\..\\x/y.png").as_deref(), Some("comprovante ______x_y.png"));
        assert_eq!(nome_seguro("nota.pdf.exe"), None);
        assert_eq!(nome_seguro("sem tipo"), None);
    }
}
