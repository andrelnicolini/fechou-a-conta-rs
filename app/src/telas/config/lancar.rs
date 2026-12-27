//! Configurações › Lançamentos: o banco padrão por categoria (`cfg.bancoCat`, usado na conta nova) e os
//! ⚡ favoritos do Dashboard (`cfg.favLanc`: `{desc, valor (reais ou null), catId, bancoId}`, como no original).

use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::id::Id;
use fc_core::regras::analises as an;
use serde_json::{Map, Value, json};
use slint::{ComponentHandle, SharedString};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, indice, modelo, nome_banco, opcoes};
use crate::telas::contas::cats_em_ordem;
use crate::{CfLancar, LinhaBancoCat, LinhaFavLanc, Principal, servicos};

/// Um ⚡ favorito: com valor lança paga hoje com 1 clique; sem valor abre a conta nova preenchida.
#[derive(Debug, PartialEq)]
pub struct Fav {
    pub desc: String,
    pub valor: Option<Centavos>,
    pub cat: Option<Id>,
    pub banco: Option<Id>,
}

fn id(v: Option<&Value>) -> Option<Id> {
    v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| Id(s.to_owned()))
}

pub fn favoritos(d: &Dados) -> Vec<Fav> {
    let lista = d.cfg.extras.get("favLanc").and_then(Value::as_array);
    lista
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(Fav {
                desc: f.get("desc")?.as_str()?.to_owned(),
                valor: f.get("valor").and_then(Value::as_f64).filter(|v| *v > 0.0).map(Centavos::de_reais),
                cat: id(f.get("catId")),
                banco: id(f.get("bancoId")),
            })
        })
        .collect()
}

fn favs_mut(d: &mut Dados) -> &mut Vec<Value> {
    let v = d.cfg.extras.entry("favLanc".to_owned()).or_insert_with(|| Value::Array(Vec::new()));
    if !v.is_array() {
        *v = Value::Array(Vec::new());
    }
    v.as_array_mut().expect("acabou de virar lista")
}

/// A conta de um favorito, que vence hoje e ainda não está paga (`None`: o favorito não tem valor).
pub fn conta_do_fav(f: &Fav, novo: Id, hoje: chrono::NaiveDate) -> Option<Conta> {
    let mut c = Conta::nova(novo, f.desc.clone(), f.valor?, hoje);
    c.cat_id.clone_from(&f.cat);
    c.banco_id.clone_from(&f.banco);
    Some(c)
}

/// `bancoCat`: vazio tira a escolha (a categoria volta a usar o banco padrão).
fn banco_da_cat(d: &mut Dados, cat: &Id, banco: Option<&Id>) {
    let v = d.cfg.extras.entry("bancoCat".to_owned()).or_insert_with(|| Value::Object(Map::new()));
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    let m = v.as_object_mut().expect("acabou de virar objeto");
    match banco {
        Some(b) => m.insert(cat.0.clone(), b.0.clone().into()),
        None => m.remove(&cat.0),
    };
}

fn bancos(d: &Dados) -> Vec<(Id, String)> {
    an::bancos_ativos(d).map(|b| (b.id.clone(), b.nome.clone())).collect()
}

fn nomes(primeiro: &str, l: &[(Id, String)]) -> slint::ModelRc<SharedString> {
    opcoes(std::iter::once(primeiro.into()).chain(l.iter().map(|(_, n)| n.as_str().into())).collect())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfLancar>();
    let (cats, bs) = (cats_em_ordem(d), bancos(d));
    let ids_b: Vec<Option<Id>> = std::iter::once(None).chain(bs.iter().map(|(i, _)| Some(i.clone()))).collect();
    let escolhido = |cat: &Id| {
        let b = d.cfg.extras.get("bancoCat").and_then(|m| m.get(cat.as_str())).and_then(Value::as_str);
        indice(&ids_b, &b.map(|b| Id(b.to_owned()))).max(0)
    };
    c.set_cats(nomes("— sem categoria —", &cats));
    c.set_bancos(nomes("— nenhum —", &bs));
    c.set_bancos_cat(nomes("— o banco padrão —", &bs));
    c.set_por_cat(modelo(
        cats.iter().map(|(id, nome)| LinhaBancoCat { cat: nome.as_str().into(), banco: escolhido(id) }).collect(),
    ));
    c.set_favs(modelo(
        favoritos(d)
            .iter()
            .map(|f| LinhaFavLanc {
                desc: format!("⚡ {}", f.desc).into(),
                cat: f.cat.as_ref().map_or_else(|| "—".to_owned(), |c| an::nome_cat(d, Some(c))).into(),
                banco: f.banco.as_ref().map_or_else(|| "—".to_owned(), |b| nome_banco(d, Some(b))).into(),
                valor: f.valor.map_or_else(|| "digitar na hora".to_owned(), |v| v.to_string()).into(),
            })
            .collect(),
    ));
}

fn adicionar(ui: &Principal, e: &mut AppEstado) {
    let c = ui.global::<CfLancar>();
    let desc: String = c.get_desc().trim().chars().take(40).collect();
    if desc.is_empty() {
        servicos::avisar(ui, "⚠️ Escreva a descrição do favorito.");
        return;
    }
    let txt = c.get_valor();
    let valor = Centavos::ler(&txt).filter(|v| v.0 > 0);
    if valor.is_none() && !txt.trim().is_empty() {
        servicos::avisar(ui, "⚠️ Valor inválido. Deixe vazio para digitar na hora.");
        return;
    }
    let d = &e.dados;
    let (cats, bs) = (cats_em_ordem(d), bancos(d));
    let pega =
        |l: &[(Id, String)], i: i32| usize::try_from(i - 1).ok().and_then(|i| l.get(i)).map(|(id, _)| id.0.clone());
    let item = json!({
        "desc": desc,
        "valor": valor.map(Centavos::reais),
        "catId": pega(&cats, c.get_cat()),
        "bancoId": pega(&bs, c.get_banco()),
    });
    favs_mut(&mut e.dados).push(item);
    c.set_desc(SharedString::new());
    c.set_valor(SharedString::new());
    c.set_cat(0);
    c.set_banco(0);
    gravar(ui, e);
    servicos::avisar(ui, "⚡ Favorito adicionado ao Dashboard");
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfLancar>();
    let com = |f: fn(&Principal, &mut AppEstado, i32, i32)| {
        let (fraca, est) = (ui.as_weak(), estado.clone());
        move |a: i32, b: i32| {
            if let Some(ui) = fraca.upgrade() {
                f(&ui, &mut est.borrow_mut(), a, b);
            }
        }
    };
    c.on_banco_cat(com(|ui, e, i, b| {
        let cats = cats_em_ordem(&e.dados);
        let Some((cat, _)) = usize::try_from(i).ok().and_then(|i| cats.get(i)) else { return };
        let bs = bancos(&e.dados);
        let banco = usize::try_from(b - 1).ok().and_then(|b| bs.get(b)).map(|(id, _)| id);
        banco_da_cat(&mut e.dados, cat, banco);
        gravar(ui, e);
        servicos::avisar(ui, "✅ Salvo");
    }));
    let f = com(|ui, e, _, _| adicionar(ui, e));
    c.on_adicionar(move || f(0, 0));
    let f = com(|ui, e, i, _| {
        let l = favs_mut(&mut e.dados);
        if let Ok(i @ 1..) = usize::try_from(i)
            && i < l.len()
        {
            l.swap(i - 1, i);
            gravar(ui, e);
        }
    });
    c.on_subir(move |i| f(i, 0));
    let f = com(|ui, e, i, _| {
        let l = favs_mut(&mut e.dados);
        if let Ok(i) = usize::try_from(i)
            && i < l.len()
        {
            l.remove(i);
            gravar(ui, e);
        }
    });
    c.on_tirar(move |i| f(i, 0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;
    use crate::telas::pagar::de_onde_sai;
    use fc_core::regras::pagamento::Lugar;

    #[test]
    fn favorito_com_valor_lanca_pago_e_sem_valor_fica_para_digitar() {
        let mut d = dados_novos();
        d.cfg.extras.insert("bancoPadrao".into(), "b1".into());
        favs_mut(&mut d).push(json!({"desc": "Mercado", "valor": 25.5, "catId": "c1", "bancoId": null}));
        favs_mut(&mut d).push(json!({"desc": "Farmácia", "valor": null, "catId": null, "bancoId": "b2"}));
        let f = favoritos(&d);
        assert_eq!(f[0].valor, Some(Centavos(2550)));
        assert_eq!(f[1].banco, Some(Id("b2".into())));
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let c = conta_do_fav(&f[0], Id("x".into()), hoje).unwrap();
        assert_eq!((c.paga, c.venc, c.valor), (false, hoje, Centavos(2550)));
        let novo_banco = |id: &str, encerrado| {
            serde_json::from_value(json!({ "id": id, "nome": id, "encerrado": encerrado })).unwrap()
        };
        d.bancos = vec![novo_banco("b1", false), novo_banco("b2", false)];
        let banco = |id: &str| Some(Lugar::Banco(Id(id.into())));
        assert_eq!(de_onde_sai(&d, &c), banco("b1"), "sem banco no favorito vai o banco padrão");
        d.bancos[0] = novo_banco("b1", true);
        d.bancos.push(novo_banco("b3", false));
        assert_eq!(de_onde_sai(&d, &c), None, "o padrão foi encerrado: pergunta");
        assert!(conta_do_fav(&f[1], Id("y".into()), hoje).is_none());
        banco_da_cat(&mut d, &Id("c1".into()), Some(&Id("b2".into())));
        assert_eq!(d.cfg.extras["bancoCat"]["c1"], "b2");
        banco_da_cat(&mut d, &Id("c1".into()), None);
        assert!(d.cfg.extras["bancoCat"].get("c1").is_none());
    }
}
