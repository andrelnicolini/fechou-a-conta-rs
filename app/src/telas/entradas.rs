//! Tela "Fontes de entrada" (`#boxPlats`): criar, renomear (as entradas acompanham), cor, ícone, dia do lembrete e
//! excluir (só sem entradas e se sobrar ao menos uma).

use fc_core::config::CONSTANTES;
use fc_core::entidades::{Dados, Extras, Fonte};
use fc_core::id::Id;
use slint::{ComponentHandle, SharedString};

use super::comum::{cor_hex, gravar, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{Amostra, En, LinhaFonte, Principal, servicos};

/// `CORES_CAT` do original: a cor de cada fonte nova, em rodízio.
pub fn cores() -> Vec<&'static str> {
    CONSTANTES["CORES_CAT"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).collect()
}

fn mesmo_nome(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `fPlatNova`.
///
/// # Errors
/// Nome vazio ou repetido.
pub fn adicionar(d: &mut Dados, nome: &str, id: Id) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome da fonte.".into());
    }
    if d.plats.iter().any(|p| mesmo_nome(&p.nome, nome)) {
        return Err("Já existe uma fonte com esse nome.".into());
    }
    let paleta = cores();
    let cor = paleta.get(d.plats.len() % paleta.len().max(1)).map(|c| (*c).to_owned());
    d.plats.push(Fonte {
        id,
        nome: nome.to_owned(),
        cor,
        icone: Some("🛍️".into()),
        lembrete: None,
        extras: Extras::default(),
    });
    Ok(())
}

/// Renomeia a fonte e as entradas dela (`origem` guarda o nome). `Ok(false)`: nada mudou.
///
/// # Errors
/// Outro fonte já tem esse nome.
pub fn renomear(d: &mut Dados, id: &Id, novo: &str) -> Result<bool, String> {
    let novo = novo.trim();
    let Some(antigo) = d.plats.iter().find(|p| p.id == *id).map(|p| p.nome.clone()) else { return Ok(false) };
    if novo.is_empty() || novo == antigo {
        return Ok(false);
    }
    if d.plats.iter().any(|p| p.id != *id && mesmo_nome(&p.nome, novo)) {
        return Err("Já existe uma fonte com esse nome.".into());
    }
    for r in &mut d.receb {
        if r.origem.as_deref() == Some(antigo.as_str()) {
            r.origem = Some(novo.to_owned());
        }
    }
    if let Some(p) = d.plats.iter_mut().find(|p| p.id == *id) {
        novo.clone_into(&mut p.nome);
    }
    Ok(true)
}

/// Dia do lembrete mensal: 1 a 31, ou nenhum. Devolve se mudou.
pub fn lembrete(d: &mut Dados, id: &Id, texto: &str) -> bool {
    let dia = texto.trim().parse::<u32>().ok().filter(|d| (1..=31).contains(d));
    match d.plats.iter_mut().find(|p| p.id == *id) {
        Some(p) if p.lembrete != dia => {
            p.lembrete = dia;
            true
        }
        _ => false,
    }
}

/// `excluirPlat`, antes da confirmação: o motivo para não excluir, se houver.
#[must_use]
pub fn impedimento(d: &Dados, id: &Id) -> Option<String> {
    let p = d.plats.iter().find(|p| p.id == *id)?;
    let n = d.receb.iter().filter(|r| r.origem.as_deref() == Some(p.nome.as_str())).count();
    if n > 0 {
        return Some(format!("{n} entrada(s) usam “{}”. Mude a fonte delas antes de excluir.", p.nome));
    }
    (d.plats.len() == 1).then(|| "Mantenha pelo menos uma fonte de entrada.".into())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let en = ui.global::<En>();
    en.set_cores(modelo(cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect()));
    en.set_linhas(modelo(
        d.plats
            .iter()
            .map(|p| LinhaFonte {
                id: p.id.as_str().into(),
                nome: p.nome.as_str().into(),
                icone: p.icone.as_deref().unwrap_or("").into(),
                cor: cor_hex(p.cor.as_deref()),
                hex: p.cor.as_deref().unwrap_or("").into(),
                lembrete: p.lembrete.map_or_default(|d| d.to_string()).into(),
                qtd: d.receb.iter().filter(|r| r.origem.as_deref() == Some(p.nome.as_str())).count().to_string().into(),
            })
            .collect(),
    ));
}

/// Liga um callback `(id, texto)` a `f`; `f` devolve o aviso a mostrar (ou nada) e se gravar.
fn com_texto(
    ui: &Principal,
    estado: &Estado,
    f: fn(&mut AppEstado, &Id, &str) -> (Option<String>, bool),
) -> impl Fn(SharedString, SharedString) + 'static {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    move |id, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let (aviso, mudou) = f(&mut e, &Id(id.to_string()), &texto);
        if let Some(a) = aviso {
            servicos::avisar(&ui, &a);
        }
        if mudou {
            gravar(&ui, &mut e);
        } else {
            mostrar(&ui, &e);
        }
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let en = ui.global::<En>();
    en.on_adicionar(super::comum::com(ui, estado, |ui, e| {
        let en = ui.global::<En>();
        match adicionar(&mut e.dados, &en.get_nova(), crate::acesso::novo_id()) {
            Ok(()) => {
                en.set_nova(SharedString::new());
                servicos::avisar(ui, "🛍️ Fonte adicionada");
                gravar(ui, e);
            }
            Err(erro) => servicos::avisar(ui, &format!("⚠️ {erro}")),
        }
    }));
    en.on_renomear(com_texto(ui, estado, |e, id, t| match renomear(&mut e.dados, id, t) {
        Ok(true) => (Some("🛍️ Fonte renomeada".into()), true),
        Ok(false) => (None, false),
        Err(erro) => (Some(format!("⚠️ {erro}")), false),
    }));
    en.on_icone(com_texto(ui, estado, |e, id, t| {
        let icone = Some(t.trim()).filter(|t| !t.is_empty()).unwrap_or("🛍️").to_owned();
        match e.dados.plats.iter_mut().find(|p| p.id == *id) {
            Some(p) if p.icone.as_deref() != Some(icone.as_str()) => {
                p.icone = Some(icone);
                (None, true)
            }
            _ => (None, false),
        }
    }));
    en.on_lembrete(com_texto(ui, estado, |e, id, t| {
        if lembrete(&mut e.dados, id, t) { (Some("🔔 Lembrete atualizado".into()), true) } else { (None, false) }
    }));
    en.on_cor(com_texto(ui, estado, |e, id, hex| match e.dados.plats.iter_mut().find(|p| p.id == *id) {
        Some(p) if crate::tema::hex(hex).is_some() => {
            p.cor = Some(hex.to_owned());
            (None, true)
        }
        _ => (None, false),
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    en.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let e = est.borrow();
        if let Some(motivo) = impedimento(&e.dados, &id) {
            servicos::avisar(&ui, &format!("⚠️ {motivo}"));
            return;
        }
        let nome = e.dados.plats.iter().find(|p| p.id == id).map_or_default(|p| p.nome.clone());
        drop(e);
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, &format!("Excluir a fonte “{nome}”?"), move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.plats.retain(|p| p.id != id);
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fontes_criar_renomear_lembrete_e_excluir() {
        let mut d = Dados::default();
        assert!(adicionar(&mut d, "  ", Id("x".into())).is_err());
        adicionar(&mut d, "Salário", Id("1".into())).unwrap();
        assert_eq!(adicionar(&mut d, "salário", Id("2".into())).unwrap_err(), "Já existe uma fonte com esse nome.");
        adicionar(&mut d, "Shopee", Id("2".into())).unwrap();
        assert_ne!(d.plats[0].cor, d.plats[1].cor, "cores em rodízio");
        assert_eq!(d.plats[1].icone.as_deref(), Some("🛍️"));

        let f = super::super::receb::Formulario {
            fonte: Some("Salário".into()),
            valor: "1,00".into(),
            data: "05/12/2026".into(),
            ..Default::default()
        };
        super::super::receb::salvar(&mut d, &f, None, || Id("r".into())).unwrap();
        assert_eq!(
            impedimento(&d, &Id("1".into())).unwrap(),
            "1 entrada(s) usam “Salário”. Mude a fonte delas antes de excluir."
        );
        assert!(renomear(&mut d, &Id("1".into()), "shopee").is_err(), "nome de outra fonte");
        assert_eq!(renomear(&mut d, &Id("1".into()), "Emprego"), Ok(true));
        assert_eq!(d.receb[0].origem.as_deref(), Some("Emprego"), "a entrada acompanha");

        assert!(lembrete(&mut d, &Id("1".into()), "5"));
        assert!(lembrete(&mut d, &Id("1".into()), "40"), "fora de 1–31 vira nenhum");
        assert_eq!(d.plats[0].lembrete, None);

        assert_eq!(impedimento(&d, &Id("2".into())), None);
        d.plats.remove(1);
        d.receb.clear();
        assert_eq!(impedimento(&d, &Id("1".into())).unwrap(), "Mantenha pelo menos uma fonte de entrada.");
    }
}
