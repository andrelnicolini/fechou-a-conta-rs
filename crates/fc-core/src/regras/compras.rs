//! Etiquetas, cobranças que se repetem e garantias (o original não tem). Tudo fica em `extras` ou é calculado na hora.

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::data::dias;
use crate::dinheiro::Centavos;
use crate::entidades::{Dados, Extras};
use crate::id::Id;
use crate::regras::categorizacao::sem_acento;
use crate::regras::relatorios::tem_sufixo_parcela;

/// As etiquetas de uma conta ou compra (`extras.tags`).
#[must_use]
pub fn etiquetas(extras: &Extras) -> Vec<String> {
    let l = extras.get("tags").and_then(serde_json::Value::as_array);
    l.into_iter().flatten().filter_map(|t| t.as_str().map(str::to_owned)).collect()
}

/// "viagem, #Reforma" → guarda as duas, sem repetir. Em branco, tira.
pub fn guardar_etiquetas(extras: &mut Extras, texto: &str) {
    let mut l: Vec<&str> = Vec::new();
    for t in texto.split([',', ';', '#']).map(str::trim).filter(|t| !t.is_empty()) {
        if !l.iter().any(|x| sem_acento(x) == sem_acento(t)) {
            l.push(t);
        }
    }
    if l.is_empty() {
        extras.remove("tags");
    } else {
        extras.insert("tags".into(), l.into());
    }
}

/// Quanto foi para cada etiqueta: (nome, lançamentos, total), por nome. `conta` escolhe pela data. As faturas não têm
/// etiqueta: quem tem são as compras delas.
#[must_use]
pub fn por_etiqueta(d: &Dados, conta: impl Fn(NaiveDate) -> bool) -> Vec<(String, usize, Centavos)> {
    let contas = d.contas.iter().map(|c| (&c.extras, c.venc, c.valor));
    let compras = d.compras.iter().map(|c| (&c.extras, c.data, c.valor));
    let mut l: Vec<(String, usize, Centavos)> = Vec::new();
    for (extras, data, valor) in contas.chain(compras) {
        for t in etiquetas(extras) {
            let i = l.iter().position(|x| sem_acento(&x.0) == sem_acento(&t)).unwrap_or_else(|| {
                l.push((t.clone(), 0, Centavos::ZERO));
                l.len() - 1
            });
            if conta(data) {
                l[i].1 += 1;
                l[i].2 += valor;
            }
        }
    }
    l.sort_by_cached_key(|x| sem_acento(&x.0));
    l
}

/// Uma cobrança que se repete: assinatura, mensalidade, anuidade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assinatura {
    pub nome: String,
    pub valor: Centavos,
    pub ultima: NaiveDate,
    pub vezes: usize,
    /// Todo mês; senão, uma vez por ano.
    pub mensal: bool,
    /// O valor de antes e o dia em que mudou, na última mudança.
    pub mudou: Option<(Centavos, NaiveDate)>,
}

impl Assinatura {
    #[must_use]
    pub fn por_ano(&self) -> Centavos {
        if self.mensal { Centavos(self.valor.0 * 12) } else { self.valor }
    }
}

type Cobranca = (NaiveDate, Centavos);

/// As palavras do nome, sem as que têm número ("NETFLIX 4412" e "Netflix" são a mesma).
fn chave(nome: &str) -> String {
    let nome = sem_acento(nome);
    let palavras = nome.split(|c: char| !c.is_alphanumeric());
    palavras.filter(|p| !p.is_empty() && !p.contains(|c: char| c.is_ascii_digit())).collect::<Vec<_>>().join(" ")
}

/// Contas, compras à vista no cartão e saídas do extrato que voltam todo mês (3 vezes ou mais) ou todo ano (2 ou mais),
/// quase sempre com o mesmo valor, e que ainda estão ativas. Da mais cara no ano para a mais barata.
#[must_use]
pub fn assinaturas(d: &Dados, hoje: NaiveDate) -> Vec<Assinatura> {
    let contas = d
        .contas
        .iter()
        .filter(|c| c.cartao_id.is_none() && !c.extras.contains_key("divida") && !tem_sufixo_parcela(&c.desc));
    let compras = d.compras.iter().filter(|c| c.parcelas <= 1);
    let extrato = d.extrato.iter().filter(|l| l.valor.0 < 0 && l.conc.is_none());
    let todas = contas
        .map(|c| (c.desc.as_str(), c.venc, c.valor))
        .chain(compras.map(|c| (c.desc.as_str(), c.data, c.valor)))
        .chain(extrato.map(|l| (l.desc.as_str(), l.data, -l.valor)));
    let mut grupos: HashMap<String, (&str, Vec<Cobranca>)> = HashMap::new();
    for (nome, data, valor) in todas.filter(|x| x.1 <= hoje && x.2.0 > 0) {
        let k = chave(nome);
        if !k.is_empty() {
            grupos.entry(k).or_insert((nome, Vec::new())).1.push((data, valor));
        }
    }
    let mut l: Vec<Assinatura> = grupos.into_values().filter_map(|(nome, v)| repetida(nome, v, hoje)).collect();
    l.sort_by(|a, b| b.por_ano().cmp(&a.por_ano()).then_with(|| a.nome.cmp(&b.nome)));
    l
}

fn repetida(nome: &str, mut v: Vec<Cobranca>, hoje: NaiveDate) -> Option<Assinatura> {
    v.sort_unstable();
    // a mesma cobrança lançada e também no extrato
    v.dedup_by(|b, a| a.1 == b.1 && dias(a.0, b.0) <= 5);
    let achar = |passo: std::ops::RangeInclusive<i64>, minimo: usize| {
        let seguidas = v.windows(2).rev().take_while(|w| passo.contains(&dias(w[0].0, w[1].0))).count() + 1;
        let l = &v[v.len() - seguidas..];
        (seguidas >= minimo && dias(l[seguidas - 1].0, hoje) <= passo.end() + 5).then_some(l)
    };
    let (l, mensal) = achar(20..=40, 3).map(|l| (l, true)).or_else(|| achar(350..=380, 2).map(|l| (l, false)))?;
    let mudancas: Vec<_> = l.windows(2).filter(|w| w[0].1 != w[1].1).collect();
    // luz, água, mercado: cada mês um valor
    if mudancas.len() > ((l.len() - 1) / 4).max(1) {
        return None;
    }
    let mudou = mudancas.last().map(|w| (w[0].1, w[1].0));
    let (ultima, valor) = *l.last()?;
    if mudou.is_some_and(|(antes, _)| valor.0 > antes.0 * 2 || valor.0 * 2 < antes.0) {
        return None;
    }
    Some(Assinatura { nome: nome.to_owned(), valor, ultima, vezes: l.len(), mensal, mudou })
}

/// Um produto de nota com garantia (`extras.garantia` do item: o último dia dela).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Garantia {
    pub conta: Id,
    /// A posição do item na nota.
    pub item: usize,
    pub produto: String,
    pub loja: String,
    pub comprado: NaiveDate,
    pub ate: NaiveDate,
}

/// A que acaba primeiro vem primeiro.
#[must_use]
pub fn garantias(d: &Dados) -> Vec<Garantia> {
    let mut l: Vec<Garantia> = Vec::new();
    for c in &d.contas {
        let Some(nota) = &c.nota else { continue };
        for (item, i) in nota.itens.iter().flatten().enumerate() {
            let Some(ate) = i.extras.get("garantia").and_then(|g| g.as_str()?.parse().ok()) else { continue };
            l.push(Garantia {
                conta: c.id.clone(),
                item,
                produto: i.desc.clone(),
                loja: nota.loja.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| c.desc.clone()),
                comprado: nota.emissao.unwrap_or(c.venc),
                ate,
            });
        }
    }
    l.sort_by_key(|g| g.ate);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dia(t: &str) -> NaiveDate {
        t.parse().unwrap()
    }

    #[test]
    fn etiquetas_sem_repetir_e_somadas() {
        let mut x = Extras::new();
        guardar_etiquetas(&mut x, " Viagem, #reforma ;viagem,");
        assert_eq!(etiquetas(&x), ["Viagem", "reforma"]);
        guardar_etiquetas(&mut x, " , ");
        assert!(x.is_empty());
        let d: Dados = serde_json::from_value(serde_json::json!({
            "contas": [{ "id": "1", "desc": "Hotel", "valor": 500, "venc": "2026-12-01", "tags": ["Viagem"] }],
            "compras": [{ "id": "2", "cartaoId": "c", "desc": "Mala", "valor": 200, "data": "2026-11-01", "parcelas": 1, "tags": ["viagem"] }]
        }))
        .unwrap();
        assert_eq!(por_etiqueta(&d, |_| true), [("Viagem".into(), 2, Centavos(700))]);
        assert_eq!(por_etiqueta(&d, |x| x >= dia("2026-12-01")), [("Viagem".into(), 1, Centavos(500))]);
    }

    #[test]
    fn acha_as_repetidas_e_a_mudanca_de_preco() {
        let conta = |n: u32, desc: &str, valor: i64, venc: &str| serde_json::json!({ "id": format!("{desc}{n}"), "desc": desc, "valor": valor, "venc": venc });
        let compra = |n: u32, desc: &str, valor: i64, data: &str| serde_json::json!({ "id": format!("k{desc}{n}"), "cartaoId": "c", "desc": desc, "valor": valor, "data": data, "parcelas": 1 });
        let d: Dados = serde_json::from_value(serde_json::json!({
            "contas": [
                conta(1, "Luz", 100, "2026-10-10"), conta(2, "Luz", 130, "2026-11-10"), conta(3, "Luz", 90, "2026-12-10"),
                conta(4, "Seguro", 9_000, "2025-12-01"), conta(5, "Seguro", 9_500, "2026-12-01"),
                conta(6, "Academia", 80, "2026-05-10"), conta(7, "Academia", 80, "2026-06-10"), conta(8, "Academia", 80, "2026-07-10"),
                conta(9, "TV (01/03)", 50, "2026-10-01"), conta(10, "TV (02/03)", 50, "2026-11-01"), conta(11, "TV (03/03)", 50, "2026-12-01")
            ],
            "compras": [
                compra(1, "NETFLIX 1234", 4_490, "2026-10-15"), compra(2, "Netflix", 4_490, "2026-11-15"), compra(3, "Netflix 99", 5_990, "2026-12-15"),
                compra(4, "Mercado", 100, "2026-12-01"), compra(5, "Mercado", 100, "2026-12-08"), compra(6, "Mercado", 100, "2026-12-16")
            ],
            "extrato": [{ "id": "e", "data": "2026-12-16", "desc": "NETFLIX", "valor": -5_990 }]
        }))
        .unwrap();
        let l = assinaturas(&d, dia("2026-12-27"));
        let v: Vec<_> =
            l.iter().map(|a| (a.nome.as_str(), a.valor.0, a.mensal, a.por_ano().0, a.mudou.map(|m| m.0.0))).collect();
        assert_eq!(
            v,
            [("NETFLIX 1234", 5_990, true, 71_880, Some(4_490)), ("Seguro", 9_500, false, 9_500, Some(9_000))]
        );
        assert_eq!(l[0].vezes, 3, "a do extrato é a mesma de dezembro; luz varia, academia parou, TV é parcela");
    }

    #[test]
    fn garantias_pela_data_em_que_acabam() {
        let d: Dados = serde_json::from_value(serde_json::json!({ "contas": [
            { "id": "1", "desc": "Loja", "valor": 500, "venc": "2026-12-01", "nota": { "loja": "Magazine", "emissao": "2026-11-28", "itens": [
                { "desc": "Cabo", "valor": 10 },
                { "desc": "TV", "valor": 100, "garantia": "2027-11-28" },
                { "desc": "Fone", "valor": 100, "garantia": "2027-02-28" }
            ] } }
        ]}))
        .unwrap();
        let v: Vec<_> = garantias(&d).into_iter().map(|g| (g.produto, g.item, g.comprado)).collect();
        assert_eq!(v, [("Fone".into(), 2, dia("2026-11-28")), ("TV".into(), 1, dia("2026-11-28"))]);
    }
}
