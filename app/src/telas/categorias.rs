//! Tela "Categorias e orçamentos" (`#boxCats`): criar, renomear, cor, ícone, orçamento por mês e excluir (as
//! contas da categoria ficam "Sem categoria").

use fc_core::data::MESES;
use fc_core::entidades::{Categoria, Conta, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::gasto_cat;
use fc_core::regras::categorizacao::{eh_aporte, sem_acento, sugerir_cat};
use serde_json::{Map, Value};
use slint::ComponentHandle;

use super::comum::gravar;
use super::entradas::cores;
use crate::Principal;
use crate::estado::{AppEstado, Estado};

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

/// Categoria que o app cria para o dinheiro que sai do banco para uma aplicação.
const APORTE: &str = "Aporte de aplicação";

/// Conta paga sem categoria que é aporte, pela descrição dela ou pela do extrato ligado a ela, ganha a que a pessoa já
/// usa para isso ou "Aporte de aplicação". Vale também para as que entraram antes de o app fazer isso.
pub fn categorizar_aportes(d: &mut Dados) {
    let do_extrato: Vec<Id> = d
        .extrato
        .iter()
        .filter(|l| eh_aporte(&l.desc))
        .filter_map(|l| l.conc.as_ref().filter(|c| c.tipo == "conta").map(|c| c.id.clone()))
        .collect();
    let e_aporte = |c: &Conta| c.paga && c.cat_id.is_none() && (eh_aporte(&c.desc) || do_extrato.contains(&c.id));
    let achadas: Vec<usize> = (0..d.contas.len()).filter(|i| e_aporte(&d.contas[*i])).collect();
    for i in achadas {
        let cat = sugerir_cat(d, &d.contas[i].desc).unwrap_or_else(|| cat_aporte(d));
        d.contas[i].cat_id = Some(cat);
    }
}

/// "Aporte de aplicação", criada na primeira vez.
fn cat_aporte(d: &mut Dados) -> Id {
    if let Some(c) = d.cats.iter().find(|c| sem_acento(&c.nome) == sem_acento(APORTE)) {
        return c.id.clone();
    }
    let id = crate::acesso::novo_id();
    if adicionar(d, APORTE, id.clone()).is_ok()
        && let Some(c) = d.cats.last_mut()
    {
        c.icone = Some("📈".into());
    }
    id
}

/// Põe a categoria dentro do grupo `pai` (nenhum = sozinha).
///
/// # Errors
/// Dentro dela mesma, ou quando ela já é um grupo.
pub fn mudar_grupo(d: &mut Dados, id: &Id, pai: Option<Id>) -> Result<bool, String> {
    if pai.as_ref() == Some(id) {
        return Err("Uma categoria não pode ficar dentro dela mesma.".into());
    }
    if pai.is_some() && d.cats.iter().any(|f| f.pai_id.as_ref() == Some(id)) {
        return Err("Esta categoria já tem outras dentro dela.".into());
    }
    let c = d.cats.iter_mut().find(|c| c.id == *id).ok_or("Esta categoria não existe mais.")?;
    let mudou = c.pai_id != pai;
    c.pai_id = pai;
    Ok(mudou)
}

/// O banco que a conta nova desta categoria já traz (`cfg.bancoCat`).
pub fn banco_padrao(d: &Dados, cat: &Id) -> Option<Id> {
    let b = d.cfg.extras.get("bancoCat").and_then(|m| m.get(cat.as_str())).and_then(Value::as_str);
    b.map(|b| Id(b.to_owned())).filter(|b| d.bancos.iter().any(|x| x.id == *b))
}

/// Muda o `banco_padrao`; nenhum = a categoria volta a usar o banco padrão do app.
pub fn mudar_banco(d: &mut Dados, cat: &Id, banco: Option<&Id>) -> bool {
    if banco_padrao(d, cat).as_ref() == banco {
        return false;
    }
    let v = d.cfg.extras.entry("bancoCat".to_owned()).or_insert_with(|| Value::Object(Map::new()));
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    let m = v.as_object_mut().expect("acabou de virar objeto");
    match banco {
        Some(b) => m.insert(cat.0.clone(), b.0.clone().into()),
        None => m.remove(&cat.0),
    };
    true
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
    super::comum::confirmar_exclusao(ui, &pergunta, move || {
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
    fn aporte_sem_categoria_ganha_a_dele() {
        let mut d = Dados::default();
        let venc = "2026-12-10".parse().unwrap();
        for (i, desc) in ["APLICACAO CDB", "Transferência", "Padaria", "Aplicação futura"].iter().enumerate() {
            let mut c = Conta::nova(Id(i.to_string()), (*desc).into(), fc_core::dinheiro::Centavos(100), venc);
            c.paga = i != 3;
            d.contas.push(c);
        }
        // a transferência é aporte pelo que o banco escreveu no extrato
        d.extrato.push(
            serde_json::from_value(serde_json::json!({ "id": "l", "data": "2026-12-10", "desc": "APLIC PORQUINHO",
                "valor": -1, "conc": { "tipo": "conta", "id": "1" } }))
            .unwrap(),
        );
        categorizar_aportes(&mut d);
        categorizar_aportes(&mut d);
        assert_eq!((d.cats.len(), d.cats[0].nome.as_str()), (1, APORTE), "cria uma vez só");
        let com: Vec<_> = d.contas.iter().map(|c| c.cat_id.is_some()).collect();
        assert_eq!(com, [true, true, false, false]);
    }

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
