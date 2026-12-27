//! Tela "Chaves PIX" (`renderPix`): cadastro só para controle, as minhas chaves e as de terceiros.

use fc_core::entidades::{ChavePix, Dados, Extras};
use fc_core::id::Id;
use slint::{ComponentHandle, SharedString};

use super::comum::{com, gravar, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{LinhaPix, Principal, Px, servicos};

pub const TIPOS: [&str; 5] = ["Aleatória", "CNPJ", "CPF", "E-mail", "Telefone"];

/// `normalizarPix`: a chave no formato guardado, ou `None` se não serve para o tipo.
///
/// shortcut: valida só o formato (sem os dígitos verificadores de CPF/CNPJ), como o original.
#[must_use]
pub fn normalizar(tipo: &str, chave: &str) -> Option<String> {
    let dig: String = chave.chars().filter(char::is_ascii_digit).collect();
    let t = chave.trim();
    match tipo {
        "CPF" => (dig.len() == 11).then_some(dig),
        "CNPJ" => (dig.len() == 14).then_some(dig),
        "E-mail" => {
            let (antes, depois) = t.split_once('@')?;
            let ok = !antes.is_empty()
                && !t.contains(char::is_whitespace)
                && !depois.contains('@')
                && depois.char_indices().any(|(i, c)| c == '.' && i > 0 && i + 1 < depois.len());
            ok.then(|| t.to_lowercase())
        }
        "Telefone" => {
            let n = match dig.strip_prefix("55") {
                Some(resto) if resto.len() == 10 || resto.len() == 11 => resto,
                _ => &dig,
            };
            (n.len() == 10 || n.len() == 11).then(|| format!("+55{n}"))
        }
        _ => {
            let partes: Vec<&str> = t.split('-').collect();
            let tamanhos = [8, 4, 4, 4, 12];
            let ok = partes.len() == 5
                && partes.iter().zip(tamanhos).all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()));
            ok.then(|| t.to_lowercase())
        }
    }
}

/// `aoEnviar("fPix")`.
///
/// # Errors
/// Nome vazio ou chave que não serve para o tipo.
pub fn adicionar(
    d: &mut Dados,
    nome: &str,
    tipo: &str,
    chave: &str,
    banco: &str,
    minha: bool,
    id: Id,
) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome.".into());
    }
    let chave = normalizar(tipo, chave).ok_or_else(|| format!("Chave inválida para o tipo {tipo}."))?;
    d.pix.push(ChavePix {
        id,
        nome: Some(nome.to_owned()),
        tipo: Some(tipo.to_owned()),
        chave,
        banco: Some(banco.trim().to_owned()),
        dono: Some(if minha { "minha" } else { "favorecido" }.into()),
        fav_id: None,
        extras: Extras::default(),
    });
    Ok(())
}

/// Troca a chave; se ela não serve para o tipo atual, o tipo acompanha.
///
/// # Errors
/// Não é uma chave de nenhum tipo.
pub fn mudar_chave(p: &mut ChavePix, chave: &str) -> Result<bool, String> {
    // 11 dígitos servem para CPF e para celular: a pontuação de CPF (ou CNPJ) digitada decide
    let doc = if chave.contains('/') {
        Some("CNPJ")
    } else if chave.contains('.') && !chave.contains('@') {
        Some("CPF")
    } else {
        None
    };
    let atual = TIPOS.into_iter().filter(|t| p.tipo.as_deref() == Some(*t));
    let (tipo, chave) = doc
        .into_iter()
        .chain(atual)
        .chain(TIPOS)
        .find_map(|t| normalizar(t, chave).map(|c| (t, c)))
        .ok_or("Isto não é uma chave PIX: use CPF, CNPJ, e-mail, telefone com DDD ou a chave aleatória.")?;
    let mudou = p.chave != chave || p.tipo.as_deref() != Some(tipo);
    (p.tipo, p.chave) = (Some(tipo.to_owned()), chave);
    Ok(mudou)
}

/// # Errors
/// A chave guardada não serve para o tipo novo.
pub fn mudar_tipo(p: &mut ChavePix, tipo: &str) -> Result<bool, String> {
    if p.tipo.as_deref() == Some(tipo) {
        return Ok(false);
    }
    p.chave = normalizar(tipo, &p.chave)
        .ok_or_else(|| format!("Esta chave não é do tipo {tipo}. Mude a chave: o tipo acompanha."))?;
    p.tipo = Some(tipo.to_owned());
    Ok(true)
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let px = ui.global::<Px>();
    let linhas = |minha: bool| {
        modelo(
            e.dados
                .pix
                .iter()
                .filter(|p| (p.dono.as_deref() == Some("minha")) == minha)
                .map(|p| LinhaPix {
                    id: p.id.as_str().into(),
                    nome: p.nome.as_deref().unwrap_or("").into(),
                    tipo: p.tipo.as_deref().unwrap_or("").into(),
                    chave: p.chave.as_str().into(),
                    banco: p.banco.as_deref().unwrap_or("").into(),
                })
                .collect(),
        )
    };
    px.set_minhas(linhas(true));
    px.set_terceiros(linhas(false));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let px = ui.global::<Px>();
    let tipo = TIPOS[usize::try_from(px.get_tipo()).unwrap_or(0).min(4)];
    let r = adicionar(
        &mut e.dados,
        &px.get_nome(),
        tipo,
        &px.get_chave(),
        &px.get_banco(),
        px.get_dono() == 1,
        crate::acesso::novo_id(),
    );
    match r {
        Ok(()) => {
            for set in [Px::set_nome, Px::set_chave, Px::set_banco] {
                set(&px, SharedString::new());
            }
            servicos::fechar_form(ui);
            servicos::avisar(ui, "⚡ Chave PIX adicionada");
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let px = ui.global::<Px>();
    px.on_adicionar(com(ui, estado, ao_adicionar));
    let fraca = ui.as_weak();
    px.on_copiada(move || {
        if let Some(ui) = fraca.upgrade() {
            servicos::avisar(&ui, "📋 Chave copiada");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    px.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, "Excluir esta chave PIX?", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.pix.retain(|p| p.id.as_str() != id.as_str());
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_cada_tipo_de_chave() {
        assert_eq!(normalizar("CPF", "123.456.789-09").as_deref(), Some("12345678909"));
        assert_eq!(normalizar("CPF", "123"), None);
        assert_eq!(normalizar("CNPJ", "12.345.678/0001-99").as_deref(), Some("12345678000199"));
        assert_eq!(normalizar("E-mail", " Ana@Exemplo.com ").as_deref(), Some("ana@exemplo.com"));
        assert_eq!(normalizar("E-mail", "ana@exemplo"), None);
        assert_eq!(
            normalizar("E-mail", "ana@.exemplo.com").as_deref(),
            Some("ana@.exemplo.com"),
            "como a regex do original"
        );
        assert_eq!(normalizar("Telefone", "(11) 98765-4321").as_deref(), Some("+5511987654321"));
        assert_eq!(normalizar("Telefone", "+55 11 98765-4321").as_deref(), Some("+5511987654321"));
        assert_eq!(normalizar("Telefone", "9876"), None);
        let uuid = "123E4567-E89B-12D3-A456-426614174000";
        assert_eq!(normalizar("Aleatória", uuid).as_deref(), Some("123e4567-e89b-12d3-a456-426614174000"));
        assert_eq!(normalizar("Aleatória", "abc"), None);
    }

    #[test]
    fn adiciona_minha_e_de_terceiros() {
        let mut d = Dados::default();
        assert_eq!(
            adicionar(&mut d, "Eu", "CPF", "1", "", true, Id("x".into())).unwrap_err(),
            "Chave inválida para o tipo CPF."
        );
        adicionar(&mut d, "Eu", "E-mail", "eu@casa.com", " Nubank ", true, Id("a".into())).unwrap();
        adicionar(&mut d, "Pintor", "CPF", "12345678909", "", false, Id("b".into())).unwrap();
        assert_eq!(d.pix[0].dono.as_deref(), Some("minha"));
        assert_eq!(d.pix[0].banco.as_deref(), Some("Nubank"));
        assert_eq!(d.pix[1].dono.as_deref(), Some("favorecido"));
    }
}
