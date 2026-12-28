//! As abas "Assinaturas" e "Etiquetas" (Meu Movimento), "Preços" e "Garantias" (Minhas Notas Fiscais).

use fc_core::data::{data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::no_mes;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::compras::{assinaturas, garantias, por_etiqueta};
use slint::{ComponentHandle, SharedString};

use super::comum::{com, confirmar_exclusao, gravar, modelo};
use super::gastos::{Produto, dividir, nome_prod, produtos};
use crate::estado::{AppEstado, Estado};
use crate::{Cx, LinhaEtq, LinhaGar, LinhaRl, Principal, Resumo, servicos};

/// O preço por unidade de um produto numa loja, na compra mais recente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preco {
    pub loja: String,
    pub valor: Centavos,
    pub em: chrono::NaiveDate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparado {
    pub nome: String,
    /// Uma por loja, da mais barata para a mais cara.
    pub precos: Vec<Preco>,
    /// O preço da compra de antes, se mudou: (antes, agora, dia).
    pub mudou: Option<(Centavos, Centavos, chrono::NaiveDate)>,
}

fn comparado(p: &Produto) -> Option<Comparado> {
    // as compras vêm da mais recente para a mais antiga
    let mut precos: Vec<Preco> = Vec::new();
    for c in &p.compras {
        let loja = nome_prod(&c.loja);
        if !precos.iter().any(|x| x.loja == loja) {
            precos.push(Preco { loja, valor: dividir(c.valor, c.qtd), em: c.data });
        }
    }
    precos.sort_by_key(|x| x.valor);
    let [agora, antes, ..] = p.compras.as_slice() else { return None };
    let (antes, novo) = (dividir(antes.valor, antes.qtd), dividir(agora.valor, agora.qtd));
    let mudou = (antes != novo && antes.0 > 0).then_some((antes, novo, agora.data));
    Some(Comparado { nome: nome_prod(&p.desc), precos, mudou })
}

/// Os produtos comprados mais de uma vez: primeiro os de maior diferença entre as lojas.
#[must_use]
pub fn precos(d: &Dados, busca: &str) -> Vec<Comparado> {
    let busca = sem_acento(busca.trim());
    let todos = produtos(d, |_| true);
    let mut l: Vec<Comparado> = todos.iter().filter(|p| p.k.contains(&busca)).filter_map(comparado).collect();
    l.sort_by_cached_key(|c| (-economia(c), sem_acento(&c.nome)));
    l
}

/// Quantos % a loja mais barata custa a menos que a mais cara.
fn economia(c: &Comparado) -> i64 {
    match (c.precos.first(), c.precos.last()) {
        (Some(a), Some(z)) if z.valor.0 > 0 => (z.valor.0 - a.valor.0) * 100 / z.valor.0,
        _ => 0,
    }
}

fn linha(c: Vec<String>) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg: false, total: false, tom: 0 }
}

fn card(rot: &str, valor: String, det: String, dinheiro: bool) -> Resumo {
    Resumo { rotulo: rot.into(), valor: valor.into(), detalhe: det.into(), dinheiro, tom: 0 }
}

/// "▲ 12%" ou "▼ 8%".
fn variacao(antes: Centavos, agora: Centavos) -> String {
    let p = (agora.0 - antes.0) * 100 / antes.0.max(1);
    format!("{} {}%", if agora > antes { "▲" } else { "▼" }, p.abs())
}

fn mostrar_assinaturas(cx: &Cx, e: &AppEstado) {
    let l = assinaturas(&e.dados, e.hoje);
    let ano: Centavos = l.iter().map(fc_core::regras::compras::Assinatura::por_ano).sum();
    cx.set_cards(modelo(vec![
        card("🔄 Cobranças que se repetem", l.len().to_string(), String::new(), false),
        card("📅 Por mês, em média", Centavos(ano.0 / 12).to_string(), String::new(), true),
        card("📆 Por ano", ano.to_string(), String::new(), true),
    ]));
    cx.set_assinaturas(modelo(
        l.iter()
            .map(|a| {
                let mudou = a.mudou.map_or_else(
                    || "—".into(),
                    |(antes, em)| format!("{} em {} (era {antes})", variacao(antes, a.valor), data_br(em)),
                );
                linha(vec![
                    a.nome.clone(),
                    if a.mensal { "Todo mês" } else { "Todo ano" }.into(),
                    data_br(a.ultima),
                    mudou,
                    a.valor.to_string(),
                    a.por_ano().to_string(),
                ])
            })
            .collect(),
    ));
}

fn mostrar_etiquetas(cx: &Cx, e: &AppEstado) {
    let d = &e.dados;
    let mes = por_etiqueta(d, |x| no_mes(&d.cfg, x, e.mes));
    let tudo = por_etiqueta(d, |_| true);
    cx.set_etiquetas(modelo(
        tudo.into_iter()
            .zip(mes)
            .map(|(t, m)| LinhaEtq {
                nome: t.0.into(),
                n: format!("{} lançamento(s)", t.1).into(),
                mes: m.2.to_string().into(),
                total: t.2.to_string().into(),
            })
            .collect(),
    ));
}

fn mostrar_precos(cx: &Cx, e: &AppEstado) {
    let l = precos(&e.dados, &cx.get_busca());
    // em quantos produtos cada loja é a mais barata, entre os que há em mais de uma
    let mut lojas: Vec<(&str, usize)> = Vec::new();
    for c in l.iter().filter(|c| c.precos.len() > 1 && economia(c) > 0) {
        match lojas.iter_mut().find(|x| x.0 == c.precos[0].loja) {
            Some(x) => x.1 += 1,
            None => lojas.push((&c.precos[0].loja, 1)),
        }
    }
    let subiram = l.iter().filter(|c| c.mudou.is_some_and(|m| m.1 > m.0)).count();
    let mut cards = vec![
        card("🛒 Produtos comprados mais de uma vez", l.len().to_string(), String::new(), false),
        card("📈 Subiram de preço", subiram.to_string(), "na última compra".into(), false),
    ];
    if let Some((loja, n)) = lojas.iter().max_by_key(|x| x.1) {
        cards.push(card("🏆 A que mais ganha", (*loja).to_owned(), format!("mais barata em {n} produto(s)"), false));
    }
    cx.set_cards(modelo(cards));
    cx.set_precos(modelo(
        l.iter()
            .map(|c| {
                let um = |p: &Preco| format!("{} · {} · {}", p.valor, p.loja, data_br(p.em));
                let (a, z) = (&c.precos[0], &c.precos[c.precos.len() - 1]);
                let duas = c.precos.len() > 1;
                let mudou = c.mudou.map_or_else(
                    || "—".into(),
                    |(antes, agora, em)| format!("{} em {}", variacao(antes, agora), data_br(em)),
                );
                linha(vec![
                    c.nome.clone(),
                    um(a),
                    if duas { um(z) } else { "só nesta loja".into() },
                    if duas { format!("{}%", economia(c)) } else { "—".into() },
                    mudou,
                ])
            })
            .collect(),
    ));
}

fn mostrar_garantias(cx: &Cx, e: &AppEstado) {
    let l = garantias(&e.dados);
    cx.set_garantias(modelo(
        l.into_iter()
            .map(|g| {
                let falta = dias(e.hoje, g.ate);
                LinhaGar {
                    id: format!("{}:{}", g.conta.as_str(), g.item).into(),
                    produto: nome_prod(&g.produto).into(),
                    loja: nome_prod(&g.loja).into(),
                    comprado: data_br(g.comprado).into(),
                    ate: data_br(g.ate).into(),
                    sit: match falta {
                        ..0 => "Acabou".into(),
                        0 => "Acaba hoje".into(),
                        1 => "Falta 1 dia".into(),
                        n => format!("Faltam {n} dias").into(),
                    },
                    urgente: (0..=30).contains(&falta),
                }
            })
            .collect(),
    ));
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let cx = ui.global::<Cx>();
    match e.vis.as_str() {
        "assinaturas" => mostrar_assinaturas(&cx, e),
        "etiquetas" => mostrar_etiquetas(&cx, e),
        "precos" => mostrar_precos(&cx, e),
        "garantias" => mostrar_garantias(&cx, e),
        _ => {}
    }
}

fn tirar_garantia(d: &mut Dados, id: &str) -> bool {
    let Some((conta, item)) = id.rsplit_once(':') else { return false };
    let Ok(item) = item.parse::<usize>() else { return false };
    d.contas
        .iter_mut()
        .find(|c| c.id == Id(conta.to_owned()))
        .and_then(|c| c.nota.as_mut()?.itens.as_mut()?.get_mut(item))
        .is_some_and(|i| i.extras.remove("garantia").is_some())
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cx = ui.global::<Cx>();
    cx.on_filtrar(com(ui, estado, |ui, e| mostrar(ui, e)));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cx.on_tirar_garantia(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        confirmar_exclusao(&ui, "Tirar a garantia deste produto? A nota fica como está.", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            if tirar_garantia(&mut e.dados, &id) {
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "🗑️ Garantia tirada");
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mais_barato_por_loja_e_quanto_subiu() {
        let nota = |id: &str, loja: &str, venc: &str, itens: serde_json::Value| serde_json::json!({ "id": id, "desc": loja, "valor": 1, "venc": venc, "nota": { "loja": loja, "itens": itens } });
        let mut d: Dados = serde_json::from_value(serde_json::json!({ "contas": [
            nota("1", "Mercado A", "2026-10-01", serde_json::json!([{ "desc": "Arroz", "qtd": 2, "valor": 4_000 }, { "desc": "Sal", "valor": 300 }])),
            nota("2", "Mercado B", "2026-11-01", serde_json::json!([{ "desc": "ARROZ", "valor": 2_500 }])),
            nota("3", "Mercado A", "2026-12-01", serde_json::json!([{ "desc": "Arroz", "valor": 2_200, "garantia": "2027-01-01" }]))
        ]}))
        .unwrap();
        let l = precos(&d, "");
        assert_eq!(l.len(), 1, "o sal só foi comprado uma vez");
        let v: Vec<_> = l[0].precos.iter().map(|p| (p.loja.as_str(), p.valor.0)).collect();
        assert_eq!(v, [("Mercado A", 2_200), ("Mercado B", 2_500)], "vale o último preço de cada loja");
        assert_eq!((economia(&l[0]), l[0].mudou.map(|m| (m.0.0, m.1.0))), (12, Some((2_500, 2_200))));
        assert_eq!(variacao(Centavos(2_500), Centavos(2_200)), "▼ 12%");
        assert_eq!(precos(&d, "feijao"), []);
        assert!(tirar_garantia(&mut d, "3:0") && !tirar_garantia(&mut d, "3:0") && !tirar_garantia(&mut d, "3:9"));
    }
}
