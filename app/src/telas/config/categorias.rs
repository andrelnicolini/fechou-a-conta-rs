//! Configurações › Categorias e entradas: subcategorias (`cat.paiId`), regras aprendidas (`db.regras`) e o dia do
//! lembrete das entradas fixas (`plat.lembrete`, o mesmo `entradas::lembrete` de Cadastros › Fontes).

use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::categorizacao::{aprender, chave_desc};
use slint::{ComponentHandle, SharedString};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo, opcoes};
use crate::telas::contas::cats_em_ordem;
use crate::telas::entradas;
use crate::{CfCats, LinhaFonteCfg, LinhaRegra, LinhaSubcat, Principal, servicos};

/// Os grupos possíveis para a categoria `id`: as de cima (sem grupo), menos ela mesma.
fn grupos<'a>(d: &'a Dados, id: &'a Id) -> impl Iterator<Item = (&'a Id, &'a str)> {
    d.cats.iter().filter(move |c| c.pai_id.is_none() && c.id != *id).map(|c| (&c.id, c.nome.as_str()))
}

/// As regras em ordem alfabética, com o índice em `db.regras` (o que os botões mandam de volta).
fn regras_em_ordem(d: &Dados) -> Vec<usize> {
    let mut v: Vec<usize> = (0..d.regras.len()).collect();
    v.sort_by(|a, b| d.regras[*a].chave.cmp(&d.regras[*b].chave));
    v
}

fn nomes(primeiro: Option<&str>, l: impl Iterator<Item = String>) -> slint::ModelRc<SharedString> {
    opcoes(primeiro.map(String::from).into_iter().chain(l).map(SharedString::from).collect())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfCats>();
    c.set_subcats(modelo(
        d.cats
            .iter()
            .map(|k| {
                let opcoes: Vec<&Id> = grupos(d, &k.id).map(|(id, _)| id).collect();
                LinhaSubcat {
                    nome: format!("{} {}", k.icone.as_deref().unwrap_or(""), k.nome).trim().into(),
                    opcoes: nomes(Some("— nenhum (fica sozinha) —"), grupos(d, &k.id).map(|(_, n)| n.to_owned())),
                    pai: k
                        .pai_id
                        .as_ref()
                        .and_then(|p| opcoes.iter().position(|o| *o == p))
                        .map_or(0, |i| i32::try_from(i + 1).unwrap_or(0)),
                    grupo: d.cats.iter().any(|f| f.pai_id.as_ref() == Some(&k.id)),
                    contas: i32::try_from(d.contas.iter().filter(|x| x.cat_id.as_ref() == Some(&k.id)).count())
                        .unwrap_or(i32::MAX),
                }
            })
            .collect(),
    ));
    let cats = cats_em_ordem(d);
    let pos = |id: &Id| cats.iter().position(|(c, _)| c == id).map_or(0, |i| i32::try_from(i + 1).unwrap_or(0));
    c.set_cats(nomes(Some("— nenhuma —"), cats.iter().map(|(_, n)| n.clone())));
    c.set_cats_nova(nomes(None, cats.iter().map(|(_, n)| n.clone())));
    c.set_regras(modelo(
        regras_em_ordem(d)
            .into_iter()
            .map(|i| LinhaRegra {
                chave: d.regras[i].chave.as_str().into(),
                cat: pos(&d.regras[i].cat_id),
                i: i32::try_from(i).unwrap_or(-1),
            })
            .collect(),
    ));
    c.set_fontes(modelo(
        d.plats
            .iter()
            .map(|p| LinhaFonteCfg {
                nome: format!("{} {}", p.icone.as_deref().unwrap_or(""), p.nome).trim().into(),
                dia: p.lembrete.map_or_default(|x| x.to_string()).into(),
                entradas: i32::try_from(
                    d.receb.iter().filter(|r| r.origem.as_deref() == Some(p.nome.as_str())).count(),
                )
                .unwrap_or(i32::MAX),
            })
            .collect(),
    ));
}

/// Põe a categoria `i` dentro do grupo `g` (0 = sozinha). `false` se não mudou.
fn mudar_grupo(d: &mut Dados, i: usize, g: usize) -> bool {
    let Some(id) = d.cats.get(i).map(|c| c.id.clone()) else { return false };
    if d.cats.iter().any(|f| f.pai_id.as_ref() == Some(&id)) {
        return false; // já é um grupo: não vira subcategoria
    }
    let pai = g.checked_sub(1).and_then(|g| grupos(d, &id).nth(g)).map(|(p, _)| p.clone());
    let c = &mut d.cats[i];
    if c.pai_id == pai {
        return false;
    }
    c.pai_id = pai;
    true
}

fn nova_regra(ui: &Principal, e: &mut AppEstado) {
    let c = ui.global::<CfCats>();
    let texto = c.get_chave();
    if chave_desc(&texto).encode_utf16().count() < 3 {
        servicos::avisar(ui, "⚠️ Use pelo menos 3 letras.");
        return;
    }
    let cats = cats_em_ordem(&e.dados);
    let Some((cat, _)) = usize::try_from(c.get_cat_nova()).ok().and_then(|i| cats.get(i)) else {
        servicos::avisar(ui, "⚠️ Escolha a categoria.");
        return;
    };
    aprender(&mut e.dados, &texto, cat);
    c.set_chave(SharedString::new());
    gravar(ui, e);
    servicos::avisar(ui, "🧠 Regra salva");
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfCats>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_grupo(move |i, g| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if let (Ok(i), Ok(g)) = (usize::try_from(i), usize::try_from(g))
            && mudar_grupo(&mut e.dados, i, g)
        {
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "✅ Salvo");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_regra_cat(move |i, k| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Ok(i) = usize::try_from(i) else { return };
        if i >= e.dados.regras.len() {
            return;
        }
        // "— nenhuma —" apaga a regra, como no original
        match usize::try_from(k - 1).ok().and_then(|k| cats_em_ordem(&e.dados).into_iter().nth(k)) {
            Some((cat, _)) => e.dados.regras[i].cat_id = cat,
            None => {
                e.dados.regras.remove(i);
            }
        }
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "✅ Salvo");
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_regra_tirar(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if let Ok(i) = usize::try_from(i)
            && i < e.dados.regras.len()
        {
            e.dados.regras.remove(i);
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_regra_nova(move || {
        if let Some(ui) = fraca.upgrade() {
            nova_regra(&ui, &mut est.borrow_mut());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_dia(move |i, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(id) = usize::try_from(i).ok().and_then(|i| e.dados.plats.get(i)).map(|p| p.id.clone()) else {
            return;
        };
        if entradas::lembrete(&mut e.dados, &id, &texto) {
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "✅ Salvo");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;

    #[test]
    fn grupo_nao_vira_subcategoria_e_regras_em_ordem() {
        let mut d = dados_novos();
        let (a, b) = (d.cats[0].id.clone(), d.cats[1].id.clone());
        // a segunda vai para dentro da primeira (a primeira é a 1ª opção dos grupos da segunda)
        assert!(mudar_grupo(&mut d, 1, 1));
        assert_eq!(d.cats[1].pai_id.as_ref(), Some(&a));
        assert!(!mudar_grupo(&mut d, 0, 1), "a primeira já é um grupo");
        assert!(mudar_grupo(&mut d, 1, 0));
        assert!(d.cats[1].pai_id.is_none());
        aprender(&mut d, "Posto Shell", &b);
        aprender(&mut d, "Farmácia", &a);
        let ordem: Vec<&str> = regras_em_ordem(&d).into_iter().map(|i| d.regras[i].chave.as_str()).collect();
        assert_eq!(ordem, ["farmacia", "posto shell"]);
    }
}
