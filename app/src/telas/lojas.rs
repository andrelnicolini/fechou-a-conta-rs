//! Tela "Estabelecimentos" (`renderLojas`): as lojas, a categoria que as notas delas recebem e o que já se gastou.

use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados, Extras, Loja};
use fc_core::id::Id;
use fc_core::regras::analises::mes_de;
use fc_core::regras::categorizacao::sem_acento;
use slint::{ComponentHandle, SharedString};

use super::bancos::fmt_doc;
use super::comum::{com, gravar, indice, modelo, opcoes};
use super::contas::cats_em_ordem;
use crate::estado::{AppEstado, Estado};
use crate::{LinhaLoja, Lj, Principal, servicos};

/// `achaLoja`: pelo CNPJ, ou pelo nome quando um dos dois não tem CNPJ.
#[must_use]
pub fn acha_loja<'a>(d: &'a Dados, cnpj: &str, nome: &str) -> Option<&'a Loja> {
    let cnpj_de = |l: &Loja| l.cnpj.as_deref().unwrap_or("").to_owned();
    d.lojas.iter().find(|l| {
        (!cnpj.is_empty() && cnpj_de(l) == cnpj)
            || ((cnpj_de(l).is_empty() || cnpj.is_empty())
                && !nome.is_empty()
                && sem_acento(&l.nome) == sem_acento(nome))
    })
}

/// `contasDaLoja`: contas com nota desse CNPJ ou com o nome da loja na nota.
pub fn contas_da_loja<'a>(d: &'a Dados, l: &'a Loja) -> impl Iterator<Item = &'a Conta> {
    let cnpj = l.cnpj.as_deref().filter(|c| !c.is_empty());
    d.contas.iter().filter(move |c| {
        c.nota.as_ref().is_some_and(|n| {
            (cnpj.is_some() && n.cnpj.as_deref() == cnpj)
                || sem_acento(n.loja.as_deref().unwrap_or("")) == sem_acento(&l.nome)
        })
    })
}

/// `aoEnviar("fLoja")`.
///
/// # Errors
/// Nome vazio, CNPJ sem 14 números ou loja repetida.
pub fn adicionar(d: &mut Dados, nome: &str, cnpj: &str, cat_id: Option<Id>, id: Id) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome do estabelecimento.".into());
    }
    let cnpj: String = cnpj.chars().filter(char::is_ascii_digit).collect();
    if !cnpj.is_empty() && cnpj.len() != 14 {
        return Err("O CNPJ precisa ter 14 números (ou deixe em branco).".into());
    }
    if acha_loja(d, &cnpj, nome).is_some() {
        return Err("Este estabelecimento já está cadastrado.".into());
    }
    d.lojas.push(Loja { id, nome: nome.to_owned(), cnpj: Some(cnpj), cat_id, extras: Extras::default() });
    Ok(())
}

/// Renomeia a loja; as notas ligadas a ela pelo nome acompanham. `Ok(false)`: nada mudou.
///
/// # Errors
/// Nome vazio ou de outra loja.
pub fn renomear(d: &mut Dados, id: &Id, novo: &str) -> Result<bool, String> {
    let Some(antigo) = d.lojas.iter().find(|l| l.id == *id).map(|l| l.nome.clone()) else { return Ok(false) };
    if novo.is_empty() {
        return Err("O nome não pode ficar vazio.".into());
    }
    if novo == antigo {
        return Ok(false);
    }
    if d.lojas.iter().any(|l| l.id != *id && sem_acento(&l.nome) == sem_acento(novo)) {
        return Err("Já existe um estabelecimento com esse nome.".into());
    }
    for n in d.contas.iter_mut().filter_map(|c| c.nota.as_mut()) {
        if n.loja.as_deref().is_some_and(|l| sem_acento(l) == sem_acento(&antigo)) {
            n.loja = Some(novo.to_owned());
        }
    }
    if let Some(l) = d.lojas.iter_mut().find(|l| l.id == *id) {
        novo.clone_into(&mut l.nome);
    }
    Ok(true)
}

/// `cnpj`: só os números, ou vazio.
///
/// # Errors
/// CNPJ de outra loja.
pub fn mudar_cnpj(d: &mut Dados, id: &Id, cnpj: &str) -> Result<bool, String> {
    if !cnpj.is_empty() && d.lojas.iter().any(|l| l.id != *id && l.cnpj.as_deref() == Some(cnpj)) {
        return Err("Este CNPJ já é de outro estabelecimento.".into());
    }
    match d.lojas.iter_mut().find(|l| l.id == *id) {
        Some(l) if l.cnpj.as_deref().unwrap_or("") != cnpj => {
            l.cnpj = Some(cnpj.to_owned());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// As categorias do campo, com "Sem categoria" primeiro.
pub fn cats(d: &Dados) -> Vec<Option<Id>> {
    std::iter::once(None).chain(cats_em_ordem(d).into_iter().map(|(id, _)| Some(id))).collect()
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let lj = ui.global::<Lj>();
    let ids = cats(d);
    lj.set_cats(opcoes(
        std::iter::once(SharedString::from("Sem categoria"))
            .chain(cats_em_ordem(d).into_iter().map(|(_, n)| SharedString::from(n)))
            .collect(),
    ));
    let mut lojas: Vec<&Loja> = d.lojas.iter().collect();
    lojas.sort_by_key(|l| sem_acento(&l.nome));
    lj.set_linhas(modelo(
        lojas
            .into_iter()
            .map(|l| {
                let (qtd, total) = contas_da_loja(d, l).fold((0, Centavos(0)), |(n, t), c| (n + 1, t + c.valor));
                let no_mes: Centavos =
                    contas_da_loja(d, l).filter(|c| mes_de(&d.cfg, c.venc) == e.mes).map(|c| c.valor).sum();
                LinhaLoja {
                    id: l.id.as_str().into(),
                    nome: l.nome.as_str().into(),
                    cnpj: l.cnpj.as_deref().filter(|c| !c.is_empty()).map_or_else(|| "—".into(), fmt_doc).into(),
                    cat: indice(&ids, &l.cat_id),
                    qtd: qtd.to_string().into(),
                    total: total.to_string().into(),
                    no_mes: no_mes.to_string().into(),
                }
            })
            .collect(),
    ));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let lj = ui.global::<Lj>();
    let cat = cats(&e.dados).get(usize::try_from(lj.get_cat()).unwrap_or(0)).cloned().flatten();
    match adicionar(&mut e.dados, &lj.get_nome(), &lj.get_cnpj(), cat, crate::acesso::novo_id()) {
        Ok(()) => {
            lj.set_nome(SharedString::new());
            lj.set_cnpj(SharedString::new());
            lj.set_cat(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, "🏪 Estabelecimento adicionado");
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let lj = ui.global::<Lj>();
    lj.on_adicionar(com(ui, estado, ao_adicionar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    lj.on_mudar_cat(move |id, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let cat = cats(&e.dados).get(usize::try_from(i).unwrap_or(0)).cloned().flatten();
        if let Some(l) = e.dados.lojas.iter_mut().find(|l| l.id.as_str() == id.as_str()) {
            l.cat_id = cat;
            servicos::avisar(&ui, "🏷️ Categoria do estabelecimento atualizada");
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    lj.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(
            &ui,
            "Excluir este estabelecimento? As contas e notas continuam.",
            move || {
                let Some(ui) = fraca.upgrade() else { return };
                let mut e = est.borrow_mut();
                e.dados.lojas.retain(|l| l.id.as_str() != id.as_str());
                gravar(&ui, &mut e);
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loja_cnpj_repetida_e_contas() {
        let mut d = Dados::default();
        assert_eq!(
            adicionar(&mut d, "Mercado", "12.345", None, Id("x".into())).unwrap_err(),
            "O CNPJ precisa ter 14 números (ou deixe em branco)."
        );
        adicionar(&mut d, "Supermercado Bom Preço", "12.345.678/0001-99", None, Id("a".into())).unwrap();
        assert_eq!(d.lojas[0].cnpj.as_deref(), Some("12345678000199"));
        assert_eq!(
            adicionar(&mut d, "Outro nome", "12345678000199", None, Id("b".into())).unwrap_err(),
            "Este estabelecimento já está cadastrado.",
            "mesmo CNPJ"
        );
        adicionar(&mut d, "Padaria", "", None, Id("c".into())).unwrap();
        assert!(adicionar(&mut d, "padária", "", None, Id("d".into())).is_err(), "mesmo nome sem acento");
        assert_eq!(contas_da_loja(&d, &d.lojas[0]).count(), 0);

        let c = Id("c".into());
        assert!(renomear(&mut d, &c, "supermercado bom preco").is_err(), "nome de outra");
        assert_eq!(renomear(&mut d, &c, "Padaria Central"), Ok(true));
        assert!(mudar_cnpj(&mut d, &c, "12345678000199").is_err(), "CNPJ de outra");
        assert_eq!(mudar_cnpj(&mut d, &c, ""), Ok(false));
    }
}
