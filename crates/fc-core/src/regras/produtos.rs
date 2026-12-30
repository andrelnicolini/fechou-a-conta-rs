//! Meus Produtos: o que a pessoa tem para vender e as vendas de cada um (`eu.extras.produtos`, que o original não tem).
//! O dinheiro da venda é uma entrada de sempre, em `receb`; o que ficou na plataforma não passa pelo banco.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::categorizacao::sem_acento;
use super::conciliacao::soltar;
use crate::dinheiro::Centavos;
use crate::entidades::{Dados, Eu, Extras, Recebimento};
use crate::id::Id;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Anuncio {
    /// Nome da fonte (coleção `plats`); vazio = sem plataforma.
    pub onde: String,
    pub link: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Venda {
    pub id: String,
    pub data: NaiveDate,
    pub qtd: u32,
    /// O que o comprador pagou, por tudo.
    pub valor: Centavos,
    pub taxa: Centavos,
    pub frete: Centavos,
    /// O custo de tudo o que saiu, no dia da venda.
    pub custo: Centavos,
    pub onde: String,
    /// A entrada em Meu Movimento; sem ela, o dinheiro ficou na plataforma.
    pub entrada: Option<Id>,
    /// O que ficou na plataforma já foi sacado.
    pub sacada: bool,
}

impl Venda {
    /// O que chega para a pessoa.
    #[must_use]
    pub fn liquido(&self) -> Centavos {
        self.valor - self.taxa - self.frete
    }

    #[must_use]
    pub fn sobrou(&self) -> Centavos {
        self.liquido() - self.custo
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Produto {
    pub id: String,
    pub nome: String,
    pub tipo: String,
    pub preco: Centavos,
    /// Quanto custou cada um: só serve para o lucro.
    pub custo: Option<Centavos>,
    /// Quantos ainda tem; `None` = feito sob demanda, não acaba.
    pub qtd: Option<u32>,
    pub reservado: bool,
    pub estado: String,
    pub autor: String,
    pub editora: String,
    pub ano: String,
    pub isbn: String,
    pub obs: String,
    pub anuncios: Vec<Anuncio>,
    /// O arquivo da foto (anexo do perfil).
    pub foto: Option<String>,
    pub vendas: Vec<Venda>,
}

impl Produto {
    /// Ainda há o que vender.
    #[must_use]
    pub fn tem(&self) -> bool {
        self.qtd != Some(0)
    }
}

/// Onde está o dinheiro de uma venda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dinheiro {
    NoBanco,
    AReceber(NaiveDate),
    NaPlataforma,
    Sacado,
    /// A entrada foi excluída em Meu Movimento.
    SemEntrada,
}

#[must_use]
pub fn dinheiro(d: &Dados, v: &Venda) -> Dinheiro {
    match &v.entrada {
        None if v.sacada => Dinheiro::Sacado,
        None => Dinheiro::NaPlataforma,
        Some(id) => match d.receb.iter().find(|r| r.id == *id) {
            Some(r) if r.recebido => Dinheiro::NoBanco,
            Some(r) => Dinheiro::AReceber(r.data),
            None => Dinheiro::SemEntrada,
        },
    }
}

#[must_use]
pub fn produtos(d: &Dados) -> Vec<Produto> {
    let guardados = d.eu.first().and_then(|e| e.extras.get("produtos")).and_then(|v| v.as_array());
    guardados.into_iter().flatten().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect()
}

pub fn guardar(d: &mut Dados, mut l: Vec<Produto>) {
    if d.eu.is_empty() {
        d.eu.push(Eu::default());
    }
    l.sort_by_key(|p| sem_acento(&p.nome));
    d.eu[0].extras.insert("produtos".into(), serde_json::to_value(l).unwrap_or_default());
}

/// Põe o produto na lista ou troca o que tem o mesmo id.
pub fn salvar(d: &mut Dados, p: Produto) {
    let mut l = produtos(d);
    match l.iter_mut().find(|x| x.id == p.id) {
        Some(x) => *x = p,
        None => l.push(p),
    }
    guardar(d, l);
}

/// Tira o produto e o histórico de vendas dele. As entradas em Meu Movimento ficam: o dinheiro entrou mesmo.
pub fn excluir(d: &mut Dados, id: &str) -> bool {
    let mut l = produtos(d);
    let antes = l.len();
    l.retain(|p| p.id != id);
    let tirou = l.len() < antes;
    if tirou {
        guardar(d, l);
    }
    tirou
}

/// A fonte mudou de nome: os anúncios e as vendas acompanham.
pub fn renomear_onde(d: &mut Dados, velho: &str, novo: &str) {
    let mut l = produtos(d);
    let anuncios = l
        .iter_mut()
        .flat_map(|p| p.anuncios.iter_mut().map(|a| &mut a.onde).chain(p.vendas.iter_mut().map(|v| &mut v.onde)));
    let mut mudou = false;
    for onde in anuncios.filter(|o| *o == velho) {
        novo.clone_into(onde);
        mudou = true;
    }
    if mudou {
        guardar(d, l);
    }
}

/// O que a pessoa respondeu sobre o dinheiro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destino {
    Banco(Id),
    AReceber(Id, NaiveDate),
    Plataforma,
}

/// Registra a venda, baixa a quantidade e cria a entrada quando o dinheiro vai para o banco.
/// `v.id`, `v.custo` e `v.entrada` são preenchidos aqui.
///
/// # Errors
/// O que está errado, para mostrar embaixo do campo.
pub fn vender(
    d: &mut Dados,
    produto: &str,
    mut v: Venda,
    destino: Destino,
    novo_id: &mut dyn FnMut() -> Id,
) -> Result<(), String> {
    let mut l = produtos(d);
    let p = l.iter_mut().find(|p| p.id == produto).ok_or("Esse produto não existe mais.")?;
    if v.qtd == 0 {
        return Err("Escreva quantos vendeu.".into());
    }
    if let Some(tem) = p.qtd {
        p.qtd = Some(tem.checked_sub(v.qtd).ok_or(format!("Escreva quantos vendeu: você tem {tem}."))?);
    }
    if v.valor.0 <= 0 {
        return Err("Informe o valor da venda.".into());
    }
    if v.liquido().0 <= 0 {
        return Err("A taxa e o frete não podem passar do valor da venda.".into());
    }
    v.id = novo_id().0;
    v.custo = Centavos(p.custo.unwrap_or_default().0 * i64::from(v.qtd));
    p.reservado = false;
    let (banco, data, recebido) = match destino {
        Destino::Plataforma => (None, v.data, false),
        Destino::Banco(b) => (Some(b), v.data, true),
        Destino::AReceber(b, quando) => (Some(b), quando, false),
    };
    if banco.is_some() {
        let mut r = Recebimento {
            id: novo_id(),
            desc: Some(format!("Venda — {}", p.nome)),
            valor: v.liquido(),
            data,
            recebido: false,
            origem: (!v.onde.is_empty()).then(|| v.onde.clone()),
            banco_id: banco,
            cat_id: None,
            obs: None,
            comissao: None,
            produto: None,
            venda: None,
            pct: None,
            extras: Extras::default(),
        };
        if recebido {
            r.marcar(Some(data));
        }
        v.entrada = Some(r.id.clone());
        d.receb.push(r);
    }
    p.vendas.push(v);
    guardar(d, l);
    Ok(())
}

/// Desfaz a venda: o produto volta para a lista e a entrada dela sai de Meu Movimento.
pub fn desfazer(d: &mut Dados, venda: &str) -> bool {
    let mut l = produtos(d);
    let Some((p, i)) =
        l.iter_mut().find_map(|p| Some((p.vendas.iter().position(|v| v.id == venda)?, p))).map(|x| (x.1, x.0))
    else {
        return false;
    };
    let v = p.vendas.remove(i);
    p.qtd = p.qtd.map(|q| q + v.qtd);
    if let Some(id) = v.entrada {
        d.receb.retain(|r| r.id != id);
        soltar(d, &id);
    }
    guardar(d, l);
    true
}

/// O saldo que estava na plataforma foi sacado (ou não foi). Não lança nada: o saque aparece no extrato do banco.
pub fn sacar(d: &mut Dados, venda: &str) -> bool {
    let mut l = produtos(d);
    let Some(v) = l.iter_mut().flat_map(|p| &mut p.vendas).find(|v| v.id == venda && v.entrada.is_none()) else {
        return false;
    };
    v.sacada = !v.sacada;
    guardar(d, l);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dia(t: &str) -> NaiveDate {
        t.parse().unwrap()
    }

    fn com(qtd: Option<u32>) -> Dados {
        let mut d = Dados::default();
        let anuncios = vec![Anuncio { onde: "Shopee".into(), link: "https://exemplo".into() }];
        let custo = Some(Centavos(1_000));
        salvar(
            &mut d,
            Produto {
                id: "p".into(),
                nome: "Livro".into(),
                preco: Centavos(5_000),
                custo,
                qtd,
                anuncios,
                reservado: true,
                ..Produto::default()
            },
        );
        d
    }

    fn venda(qtd: u32) -> Venda {
        let onde = "Shopee".to_owned();
        Venda {
            data: dia("2026-12-10"),
            qtd,
            valor: Centavos(5_000 * i64::from(qtd)),
            taxa: Centavos(600),
            frete: Centavos(400),
            onde,
            ..Venda::default()
        }
    }

    fn ids() -> impl FnMut() -> Id {
        let mut n = 0;
        move || {
            n += 1;
            Id(n.to_string())
        }
    }

    #[test]
    fn a_venda_baixa_a_quantidade_e_lanca_o_que_sobra() {
        let (mut d, mut id) = (com(Some(2)), ids());
        let banco = Id("b".into());
        vender(&mut d, "p", venda(2), Destino::Banco(banco.clone()), &mut id).unwrap();
        let p = &produtos(&d)[0];
        assert_eq!((p.qtd, p.tem(), p.reservado), (Some(0), false, false));
        assert_eq!((p.vendas[0].liquido(), p.vendas[0].sobrou()), (Centavos(9_000), Centavos(7_000)));
        let r = &d.receb[0];
        assert_eq!((r.valor, r.recebido, r.banco_id.as_ref()), (Centavos(9_000), true, Some(&banco)));
        assert_eq!((r.origem.as_deref(), r.recebido_em()), (Some("Shopee"), Some(dia("2026-12-10"))));
        assert_eq!(dinheiro(&d, &p.vendas[0]), Dinheiro::NoBanco);
        assert!(vender(&mut d, "p", venda(1), Destino::Plataforma, &mut id).unwrap_err().contains("você tem 0"));
        let v = produtos(&d)[0].vendas[0].id.clone();
        assert!(desfazer(&mut d, &v) && d.receb.is_empty() && !desfazer(&mut d, &v));
        assert_eq!((produtos(&d)[0].qtd, produtos(&d)[0].vendas.len()), (Some(2), 0), "voltou como estava");
    }

    #[test]
    fn a_receber_na_plataforma_e_sob_demanda() {
        let (mut d, mut id) = (com(None), ids());
        vender(&mut d, "p", venda(1), Destino::AReceber(Id("b".into()), dia("2026-12-20")), &mut id).unwrap();
        vender(&mut d, "p", venda(1), Destino::Plataforma, &mut id).unwrap();
        let p = produtos(&d).remove(0);
        assert_eq!((p.qtd, p.tem(), d.receb.len()), (None, true, 1), "na plataforma não entra no banco");
        assert_eq!(dinheiro(&d, &p.vendas[0]), Dinheiro::AReceber(dia("2026-12-20")));
        assert_eq!(dinheiro(&d, &p.vendas[1]), Dinheiro::NaPlataforma);
        assert!(sacar(&mut d, &p.vendas[1].id) && !sacar(&mut d, &p.vendas[0].id));
        assert_eq!(dinheiro(&d, &produtos(&d)[0].vendas[1]), Dinheiro::Sacado);
        d.receb.clear();
        assert_eq!(dinheiro(&d, &p.vendas[0]), Dinheiro::SemEntrada);
    }

    #[test]
    fn valores_errados_nao_mudam_nada() {
        let mut d = com(Some(1));
        let antes = d.clone();
        for v in [venda(0), Venda { valor: Centavos(0), ..venda(1) }, Venda { taxa: Centavos(5_000), ..venda(1) }] {
            assert!(vender(&mut d, "p", v, Destino::Banco(Id("b".into())), &mut ids()).is_err());
        }
        assert_eq!(d, antes);
        renomear_onde(&mut d, "Shopee", "Loja");
        assert_eq!(produtos(&d)[0].anuncios[0].onde, "Loja");
        assert!(excluir(&mut d, "p") && !excluir(&mut d, "p"));
    }
}
