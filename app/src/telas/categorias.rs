//! Tela "Categorias e orçamentos" (`#boxCats`): criar, renomear, cor, ícone, orçamento por mês e excluir (as
//! contas da categoria ficam "Sem categoria").

use fc_core::data::MESES;
use fc_core::entidades::{Categoria, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::gasto_cat;
use slint::ComponentHandle;

use super::comum::gravar;
use super::entradas::cores;
use crate::estado::{AppEstado, Estado};
use crate::{Principal, servicos};

/// `fCatNova`.
///
/// # Errors
/// Nome vazio ou repetido.
pub fn adicionar(d: &mut Dados, nome: &str, id: Id) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome da categoria.".into());
    }
    if d.cats.iter().any(|c| c.nome.to_lowercase() == nome.to_lowercase()) {
        return Err("Já existe uma categoria com esse nome.".into());
    }
    let paleta = cores();
    let cor = paleta.get(d.cats.len() % paleta.len().max(1)).map(|c| (*c).to_owned());
    d.cats.push(Categoria {
        id,
        nome: nome.to_owned(),
        cor,
        icone: Some("🏷️".into()),
        limite: None,
        pai_id: None,
        extras: Extras::default(),
    });
    Ok(())
}

/// `excluirCat` depois do "sim": as contas da categoria ficam sem categoria.
pub fn excluir(d: &mut Dados, id: &Id) {
    for c in &mut d.contas {
        if c.cat_id.as_ref() == Some(id) {
            c.cat_id = None;
        }
    }
    d.cats.retain(|c| c.id != *id);
}

/// Texto do gasto no mês e o nível: 0 normal, 1 passou de 80% do orçamento, 2 estourou.
pub fn gasto(d: &Dados, cat: &Categoria, e: &AppEstado) -> (String, i32) {
    let gasto = gasto_cat(d, cat, e.mes);
    let mes = MESES[e.mes.mes as usize - 1];
    match cat.limite.filter(|l| l.0 > 0) {
        None => (format!("{mes}: {gasto}"), 0),
        Some(lim) => {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let pct = (gasto.0 as f64 / lim.0 as f64 * 100.0) as f32;
            let nivel = if pct >= 100.0 { 2 } else { i32::from(pct >= 80.0) };
            (format!("{mes}: {gasto} de {lim} · {pct:.0}%"), nivel)
        }
    }
}

pub fn ao_excluir(ui: &Principal, est: &Estado, id: &str) {
    let id = Id(id.to_owned());
    let n = est.borrow().dados.contas.iter().filter(|c| c.cat_id.as_ref() == Some(&id)).count();
    let pergunta = if n > 0 {
        format!("{n} conta(s) usam esta categoria e ficarão “Sem categoria”. Excluir mesmo assim?")
    } else {
        "Excluir esta categoria?".into()
    };
    let (fraca, est) = (ui.as_weak(), est.clone());
    servicos::confirmar(ui, &pergunta, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        excluir(&mut e.dados, &id);
        gravar(&ui, &mut e);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorias_criar_e_excluir() {
        let mut d = Dados::default();
        adicionar(&mut d, "Casa", Id("c1".into())).unwrap();
        assert!(adicionar(&mut d, " casa ", Id("c2".into())).is_err());
        assert_eq!(d.cats[0].icone.as_deref(), Some("🏷️"));

        let f = super::super::contas::Formulario {
            desc: "Luz".into(),
            valor: "100,00".into(),
            venc: "10/12/2026".into(),
            cat: Some(Id("c1".into())),
            ..Default::default()
        };
        super::super::contas::salvar(&mut d, &f, None, || Id("k".into())).unwrap();
        assert_eq!(d.contas[0].cat_id, Some(Id("c1".into())));
        excluir(&mut d, &Id("c1".into()));
        assert_eq!(d.cats.len(), 0);
        assert_eq!(d.contas[0].cat_id, None, "a conta fica sem categoria");
    }
}
