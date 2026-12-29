//! Compras em marketplace (o original não tem). O gasto é a conta ou a compra do cartão de sempre; aqui só fica o pedido
//! (`extras.pedido`): produto, entrega, devolução e os códigos. Sem o pedido, o app reconhece pelo nome.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

use crate::data::dias;
use crate::dinheiro::Centavos;
use crate::entidades::{Conta, Dados, Extras};
use crate::id::Id;
use crate::regras::categorizacao::sem_acento;
use crate::regras::compras::chave;
use crate::regras::relatorios::tem_sufixo_parcela;

/// Os que a pessoa pode escolher, em ordem alfabética, e como aparecem no extrato, na fatura e na nota (com um espaço no
/// começo; no fim, só quando a palavra é inteira). Sem nada: também tem loja de rua, ou o nome não basta.
pub const MARKETPLACES: [(&str, &[&str]); 14] = [
    ("AliExpress", &[" aliexpress", " ali express"]),
    ("Amazon", &[" amazon ", " amazonmktplc", " amzn"]),
    ("Americanas", &[]),
    ("Casas Bahia", &[]),
    ("Elo7", &[]),
    ("Enjoei", &[" enjoei"]),
    ("Magalu", &[" magalu", " magazine luiza"]),
    ("Mercado Livre", &[" mercado livre", " mercadolivre", " mercadolibre"]),
    ("OLX", &[" olx "]),
    ("Shein", &[" shein"]),
    ("Shopee", &[" shopee", " shpp "]),
    ("Temu", &[" temu "]),
    ("TikTok Shop", &[" tiktok shop", " tiktokshop"]),
    ("Outro", &[]),
];

/// O marketplace pelo nome. As assinaturas da Amazon não são compra.
#[must_use]
pub fn marketplace(texto: &str) -> Option<&'static str> {
    let t = format!(" {} ", chave(texto));
    let (nome, _) = MARKETPLACES.iter().find(|m| m.1.iter().any(|p| t.contains(p)))?;
    let assinatura =
        ["prime", "music", "kindle", "video", "audible", "aws"].iter().any(|p| t.contains(&format!(" {p}")));
    (*nome != "Amazon" || !assinatura).then_some(nome)
}

#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pedido {
    pub loja: String,
    pub produto: String,
    pub numero: String,
    pub rastreio: String,
    /// Até quando deve chegar.
    pub chega: Option<NaiveDate>,
    pub recebido: Option<NaiveDate>,
    pub devolvido: Option<NaiveDate>,
    /// O dia em que o dinheiro voltou.
    pub reembolso: Option<NaiveDate>,
    /// Reconhecida pelo nome, mas não é compra de marketplace.
    pub fora: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situacao {
    /// Sem nada sobre a entrega.
    Comprada,
    ACaminho,
    Atrasada,
    Recebida,
    /// Falta o dinheiro voltar.
    Devolvida,
    Reembolsada,
}

impl Pedido {
    #[must_use]
    pub fn situacao(&self, hoje: NaiveDate) -> Situacao {
        if self.reembolso.is_some() {
            Situacao::Reembolsada
        } else if self.devolvido.is_some() {
            Situacao::Devolvida
        } else if self.recebido.is_some() {
            Situacao::Recebida
        } else if self.chega.is_some_and(|c| c < hoje) {
            Situacao::Atrasada
        } else if self.chega.is_some() || !self.numero.is_empty() || !self.rastreio.is_empty() {
            Situacao::ACaminho
        } else {
            Situacao::Comprada
        }
    }
}

/// Uma compra da aba, seja no cartão ou numa conta. As parcelas lançadas em lote são uma compra só.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comprada {
    /// Da compra do cartão ou da conta (a parcela que tem o pedido, senão a primeira).
    pub id: Id,
    pub cartao_id: Option<Id>,
    pub banco_id: Option<Id>,
    pub produto: String,
    pub data: NaiveDate,
    pub valor: Centavos,
    pub parcelas: usize,
    /// Com o marketplace preenchido, também na que foi reconhecida pelo nome.
    pub pedido: Pedido,
}

#[must_use]
pub fn pedido(extras: &Extras) -> Option<Pedido> {
    serde_json::from_value(extras.get("pedido")?.clone()).ok()
}

/// O pedido guardado ou, pelos nomes, o reconhecido. `None`: não é de marketplace.
fn do_lancamento(extras: &Extras, nomes: [Option<&str>; 2]) -> Option<Pedido> {
    let mut p = pedido(extras).unwrap_or_default();
    if p.loja.is_empty() {
        nomes.into_iter().flatten().find_map(marketplace)?.clone_into(&mut p.loja);
    }
    (!p.fora).then_some(p)
}

fn produto(p: &Pedido, c: Option<&Conta>, desc: &str) -> String {
    let itens = c.and_then(|c| c.nota.as_ref()?.itens.as_deref()).unwrap_or_default();
    match itens {
        _ if !p.produto.is_empty() => p.produto.clone(),
        [] => desc.to_owned(),
        [um] => um.desc.clone(),
        [um, resto @ ..] => format!("{} e mais {}", um.desc, resto.len()),
    }
}

/// Todas as compras em marketplace, da mais nova para a mais antiga.
#[must_use]
pub fn compradas(d: &Dados) -> Vec<Comprada> {
    let mut l: Vec<Comprada> = Vec::new();
    for c in d.compras.iter().filter(|c| c.valor.0 > 0) {
        let Some(pedido) = do_lancamento(&c.extras, [Some(&c.desc), None]) else { continue };
        l.push(Comprada {
            id: c.id.clone(),
            cartao_id: Some(c.cartao_id.clone()),
            banco_id: None,
            produto: produto(&pedido, None, &c.desc),
            data: c.data,
            valor: c.valor,
            parcelas: c.parcelas as usize,
            pedido,
        });
    }
    // as faturas são a soma das compras do cartão, que já entraram
    let mut contas: Vec<&Conta> = d
        .contas
        .iter()
        .filter(|c| c.cartao_id.is_none() && c.valor.0 > 0 && !c.extras.contains_key("divida"))
        .collect();
    contas.sort_by_key(|c| c.venc);
    let mut lotes: Vec<(String, Vec<&Conta>)> = Vec::new();
    for c in contas {
        let sem = c.desc.rsplit_once('(').filter(|_| tem_sufixo_parcela(&c.desc)).map(|x| sem_acento(x.0.trim()));
        match lotes.iter_mut().find(|x| Some(&x.0) == sem.as_ref()) {
            Some(x) => x.1.push(c),
            None => lotes.push((sem.unwrap_or_default(), vec![c])),
        }
    }
    for (nome, v) in lotes {
        let c = v.iter().find(|c| c.extras.contains_key("pedido")).copied().unwrap_or(v[0]);
        let nota = c.nota.as_ref();
        let Some(pedido) = do_lancamento(&c.extras, [Some(&c.desc), nota.and_then(|n| n.loja.as_deref())]) else {
            continue;
        };
        let desc = if nome.is_empty() { &c.desc } else { c.desc.rsplit_once('(').map_or("", |x| x.0.trim()) };
        l.push(Comprada {
            id: c.id.clone(),
            cartao_id: None,
            banco_id: c.banco_id.clone(),
            produto: produto(&pedido, Some(c), desc),
            data: nota.and_then(|n| n.emissao).unwrap_or(v[0].venc),
            valor: v.iter().map(|c| c.valor).sum(),
            parcelas: v.len(),
            pedido,
        });
    }
    l.sort_by_key(|c| std::cmp::Reverse(c.data));
    l
}

/// Guarda o pedido na conta ou na compra. `false`: ela não existe mais.
pub fn guardar(d: &mut Dados, id: &Id, p: &Pedido) -> bool {
    let extras = d.compras.iter_mut().find(|c| c.id == *id).map(|c| &mut c.extras);
    let Some(extras) = extras.or_else(|| d.contas.iter_mut().find(|c| c.id == *id).map(|c| &mut c.extras)) else {
        return false;
    };
    extras.insert("pedido".into(), serde_json::to_value(p).unwrap_or_default());
    true
}

/// As que passaram do dia de chegar, com há quantos dias.
#[must_use]
pub fn atrasadas(d: &Dados, hoje: NaiveDate) -> Vec<(Comprada, i64)> {
    let l = compradas(d).into_iter().filter(|c| c.pedido.situacao(hoje) == Situacao::Atrasada);
    l.map(|c| (dias(c.pedido.chega.unwrap_or(hoje), hoje), c)).map(|(n, c)| (c, n)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconhece_pelo_nome_e_junta_as_parcelas() {
        for (t, m) in [
            ("SHOPEE*LojaDaAna", Some("Shopee")),
            ("PIX ENVIADO SHPP BRASIL", Some("Shopee")),
            ("MERCADOLIVRE*3PRODUTOS", Some("Mercado Livre")),
            ("Amazon.com.br", Some("Amazon")),
            ("AMAZON PRIME BR", None),
            ("Energia Amazonas", None),
            ("Lojas Americanas", None),
            ("Mercado do Bairro", None),
        ] {
            assert_eq!(marketplace(t), m, "{t}");
        }
        assert!(MARKETPLACES[..13].is_sorted_by_key(|m| m.0.to_lowercase()));
        let mut d: Dados = serde_json::from_value(serde_json::json!({
            "contas": [
                { "id": "1", "desc": "Shopee fone (1/2)", "valor": 5_000, "venc": "2026-12-01", "paga": true },
                { "id": "2", "desc": "Shopee fone (2/2)", "valor": 5_000, "venc": "2027-01-01" },
                { "id": "3", "desc": "💳 Fatura Shopee", "valor": 9_000, "venc": "2026-12-10", "cartaoId": "k" },
                { "id": "4", "desc": "Padaria", "valor": 900, "venc": "2026-12-10" },
                { "id": "5", "desc": "Compra", "valor": 700, "venc": "2026-12-09", "nota": { "loja": "SHEIN", "itens": [{ "desc": "Blusa", "valor": 500 }, { "desc": "Meia", "valor": 200 }] } }
            ],
            "compras": [
                { "id": "6", "cartaoId": "k", "desc": "MERCADOLIVRE*LOJA", "valor": 30_000, "data": "2026-12-12", "parcelas": 3 },
                { "id": "7", "cartaoId": "k", "desc": "Estorno · Shopee", "valor": -2_000, "data": "2026-12-12", "parcelas": 1 }
            ]
        }))
        .unwrap();
        let ver = |d: &Dados| -> Vec<(String, i64, usize, String)> {
            compradas(d).into_iter().map(|c| (c.id.0, c.valor.0, c.parcelas, c.produto)).collect()
        };
        assert_eq!(
            ver(&d),
            [
                ("6".into(), 30_000, 3, "MERCADOLIVRE*LOJA".into()),
                ("5".into(), 700, 1, "Blusa e mais 1".into()),
                ("1".into(), 10_000, 2, "Shopee fone".into())
            ],
            "a fatura e o estorno não entram"
        );
        // o que a pessoa escreve vale mais, e a que não é de marketplace sai sem mexer no gasto
        assert!(guardar(&mut d, &Id("6".into()), &Pedido { fora: true, ..Pedido::default() }));
        let p = Pedido { loja: "Elo7".into(), produto: "Caneca".into(), ..Pedido::default() };
        assert!(guardar(&mut d, &Id("4".into()), &p) && !guardar(&mut d, &Id("9".into()), &p));
        assert_eq!(ver(&d)[0], ("4".into(), 900, 1, "Caneca".into()));
        assert_eq!((ver(&d).len(), d.compras.len()), (3, 2));
    }

    #[test]
    fn situacao_da_entrega_a_devolucao() {
        let dia = |t: &str| t.parse::<NaiveDate>().ok();
        let hoje = dia("2026-12-20").unwrap();
        let mut p = Pedido::default();
        assert_eq!(p.situacao(hoje), Situacao::Comprada);
        p.rastreio = "BR1".into();
        assert_eq!(p.situacao(hoje), Situacao::ACaminho);
        p.chega = dia("2026-12-20");
        assert_eq!(p.situacao(hoje), Situacao::ACaminho, "no dia ainda não atrasou");
        p.chega = dia("2026-12-18");
        assert_eq!(p.situacao(hoje), Situacao::Atrasada);
        let mut d: Dados = serde_json::from_value(
            serde_json::json!({ "contas": [{ "id": "1", "desc": "Shopee", "valor": 1, "venc": "2026-12-01" }] }),
        )
        .unwrap();
        guardar(&mut d, &Id("1".into()), &p);
        assert_eq!(atrasadas(&d, hoje)[0].1, 2);
        p.recebido = dia("2026-12-19");
        assert_eq!(p.situacao(hoje), Situacao::Recebida);
        p.devolvido = dia("2026-12-19");
        assert_eq!(p.situacao(hoje), Situacao::Devolvida);
        p.reembolso = dia("2026-12-20");
        assert_eq!(p.situacao(hoje), Situacao::Reembolsada);
        assert_eq!(serde_json::from_value::<Pedido>(serde_json::to_value(&p).unwrap()).unwrap(), p);
    }
}
