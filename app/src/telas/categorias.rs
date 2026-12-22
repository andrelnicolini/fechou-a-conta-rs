//! Tela "Categorias e orçamentos" (`#boxCats`): criar, renomear, cor, ícone, orçamento por mês e excluir (as
//! contas da categoria ficam "Sem categoria").

use fc_core::data::MESES;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Categoria, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::gasto_cat;
use slint::{ComponentHandle, SharedString};

use super::comum::{com, cor_hex, gravar, modelo};
use super::entradas::cores;
use crate::estado::{AppEstado, Estado};
use crate::{Amostra, Cg, LinhaCat, Principal, servicos};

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

/// Orçamento por mês: um valor maior que zero, ou nenhum. Devolve se mudou.
pub fn limite(d: &mut Dados, id: &Id, texto: &str) -> bool {
    let v = Centavos::ler(texto).filter(|v| v.0 > 0);
    match d.cats.iter_mut().find(|c| c.id == *id) {
        Some(c) if c.limite != v => {
            c.limite = v;
            true
        }
        _ => false,
    }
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

/// Texto do gasto no mês, a porcentagem do orçamento (negativa sem orçamento) e o nível da barra.
fn gasto(d: &Dados, cat: &Categoria, e: &AppEstado) -> (String, f32, i32) {
    let gasto = gasto_cat(d, cat, e.mes);
    let mes = MESES[e.mes.mes as usize - 1];
    match cat.limite.filter(|l| l.0 > 0) {
        None => (format!("{mes}: {gasto}"), -1.0, 0),
        Some(lim) => {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let pct = (gasto.0 as f64 / lim.0 as f64 * 100.0) as f32;
            let nivel = if pct >= 100.0 { 2 } else { i32::from(pct >= 80.0) };
            (format!("{mes}: {gasto} de {lim} · {pct:.0}%"), pct, nivel)
        }
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let cg = ui.global::<Cg>();
    cg.set_cores(modelo(cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect()));
    cg.set_linhas(modelo(
        d.cats
            .iter()
            .map(|c| {
                let (gasto, pct, nivel) = gasto(d, c, e);
                let n = d.contas.iter().filter(|x| x.cat_id.as_ref() == Some(&c.id)).count();
                LinhaCat {
                    id: c.id.as_str().into(),
                    nome: c.nome.as_str().into(),
                    icone: c.icone.as_deref().unwrap_or("").into(),
                    cor: cor_hex(c.cor.as_deref()),
                    hex: c.cor.as_deref().unwrap_or("").into(),
                    limite: c.limite.map_or_default(Centavos::numero).into(),
                    qtd: if n == 1 { "1 conta".into() } else { format!("{n} contas").into() },
                    gasto: gasto.into(),
                    pct,
                    nivel,
                }
            })
            .collect(),
    ));
}

/// Liga um callback `(id, texto)`: `f` muda a categoria e devolve o aviso (se houver) e se gravar.
fn com_texto(
    ui: &Principal,
    estado: &Estado,
    f: fn(&mut Categoria, &str) -> (Option<&'static str>, bool),
) -> impl Fn(SharedString, SharedString) + 'static {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    move |id, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let id = Id(id.to_string());
        let (aviso, mudou) = e.dados.cats.iter_mut().find(|c| c.id == id).map_or((None, false), |c| f(c, &texto));
        if let Some(a) = aviso {
            servicos::avisar(&ui, a);
        }
        if mudou {
            gravar(&ui, &mut e);
        } else {
            mostrar(&ui, &e);
        }
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cg = ui.global::<Cg>();
    cg.on_adicionar(com(ui, estado, |ui, e| {
        let cg = ui.global::<Cg>();
        match adicionar(&mut e.dados, &cg.get_nova(), crate::acesso::novo_id()) {
            Ok(()) => {
                cg.set_nova(SharedString::new());
                servicos::avisar(ui, "🏷️ Categoria adicionada");
                gravar(ui, e);
            }
            Err(erro) => servicos::avisar(ui, &format!("⚠️ {erro}")),
        }
    }));
    // como no original, renomear só recusa o nome vazio
    cg.on_renomear(com_texto(ui, estado, |c, t| {
        let t = t.trim();
        if t.is_empty() || t == c.nome {
            return (None, false);
        }
        t.clone_into(&mut c.nome);
        (Some("🏷️ Categoria renomeada"), true)
    }));
    cg.on_icone(com_texto(ui, estado, |c, t| {
        let icone = Some(t.trim()).filter(|t| !t.is_empty()).unwrap_or("🏷️");
        if c.icone.as_deref() == Some(icone) {
            return (None, false);
        }
        c.icone = Some(icone.to_owned());
        (None, true)
    }));
    cg.on_cor(com_texto(ui, estado, |c, hex| {
        if crate::tema::hex(hex).is_none() || c.cor.as_deref() == Some(hex) {
            return (None, false);
        }
        c.cor = Some(hex.to_owned());
        (None, true)
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cg.on_limite(move |id, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if limite(&mut e.dados, &Id(id.to_string()), &texto) {
            servicos::avisar(&ui, "🎯 Orçamento atualizado");
            gravar(&ui, &mut e);
        } else {
            mostrar(&ui, &e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cg.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let n = est.borrow().dados.contas.iter().filter(|c| c.cat_id.as_ref() == Some(&id)).count();
        let pergunta = if n > 0 {
            format!("{n} conta(s) usam esta categoria e ficarão “Sem categoria”. Excluir mesmo assim?")
        } else {
            "Excluir esta categoria?".into()
        };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            excluir(&mut e.dados, &id);
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorias_criar_orcamento_e_excluir() {
        let mut d = Dados::default();
        adicionar(&mut d, "Casa", Id("c1".into())).unwrap();
        assert!(adicionar(&mut d, " casa ", Id("c2".into())).is_err());
        assert_eq!(d.cats[0].icone.as_deref(), Some("🏷️"));

        assert!(limite(&mut d, &Id("c1".into()), "1.500,00"));
        assert_eq!(d.cats[0].limite, Some(Centavos(150_000)));
        assert!(!limite(&mut d, &Id("c1".into()), "1500"), "mesmo valor: nada muda");
        assert!(limite(&mut d, &Id("c1".into()), "0"), "zero tira o limite");
        assert_eq!(d.cats[0].limite, None);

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
