//! A aba "Assinaturas" (Meu Movimento): as que a pessoa cadastrou e as que o app descobriu. Lançar abre a conta ou a
//! compra já preenchida; nada entra sozinho.

use chrono::NaiveDate;
use fc_core::data::{add_meses, data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Compra, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::compras::{
    Assinatura, Cadastrada, assinaturas, cadastradas, chave, guardar_cadastradas, proximas,
};
use slint::{ComponentHandle, SharedString};

use super::compras::{card, variacao};
use super::comum::{
    bancos_para, com, com_id, confirmar_exclusao, gravar, indice, modelo, nome_banco, opcoes, pegar, rotulo_cat,
};
use super::contas::{cats_em_ordem, ler_data};
use crate::acesso::novo_id;
use crate::estado::{AppEstado, Estado};
use crate::{Cx, LinhaAss, LinhaDesc, Principal, Resumo, servicos};

/// De quantos em quantos meses, na ordem da lista do formulário.
const CADA: [(u32, &str); 6] = [
    (1, "Todo mês"),
    (2, "A cada 2 meses"),
    (3, "A cada 3 meses"),
    (6, "A cada 6 meses"),
    (12, "Todo ano"),
    (24, "A cada 2 anos"),
];

pub(super) fn cada(meses: u32) -> SharedString {
    CADA.iter().find(|c| c.0 == meses).map_or_else(|| format!("A cada {meses} meses").into(), |c| c.1.into())
}

/// Onde é cobrada: (conta, cartão); a primeira opção é nenhum dos dois.
pub(super) type Onde = (Option<Id>, Option<Id>);

/// O nome de onde a assinatura é cobrada.
pub(super) fn onde(d: &Dados, a: &Cadastrada) -> String {
    let cartao = d.cartoes.iter().find(|c| Some(&c.id) == a.cartao_id.as_ref());
    cartao.map_or_else(|| nome_banco(d, a.banco_id.as_ref()), |c| format!("💳{}", c.nome))
}

pub(super) fn ondes(d: &Dados) -> Vec<(Onde, String)> {
    let contas = bancos_para(d, None).into_iter().map(|(id, nome)| ((Some(id), None), nome));
    let cartoes = d.cartoes.iter().map(|c| ((None, Some(c.id.clone())), format!("💳{}", c.nome)));
    std::iter::once(((None, None), "— escolher ao lançar —".to_owned())).chain(contas).chain(cartoes).collect()
}

pub(super) fn cats(d: &Dados) -> Vec<(Option<Id>, String)> {
    let l = cats_em_ordem(d).into_iter().map(|(id, nome)| (Some(id), nome));
    std::iter::once((None, "— sem categoria —".to_owned())).chain(l).collect()
}

/// As descobertas que ainda não foram cadastradas.
fn descobertas(d: &Dados, hoje: NaiveDate) -> Vec<Assinatura> {
    let minhas: Vec<String> = cadastradas(d).iter().map(|a| chave(&a.nome)).collect();
    assinaturas(d, hoje).into_iter().filter(|a| !minhas.contains(&chave(&a.nome))).collect()
}

/// Confere o que foi digitado e guarda (a de mesmo id é trocada).
///
/// # Errors
/// O campo que falta, para mostrar embaixo dele.
fn salvar(d: &mut Dados, mut a: Cadastrada, valor: &str, quando: &str) -> Result<(), String> {
    a.nome = a.nome.trim().into();
    if chave(&a.nome).is_empty() {
        return Err("Escreva o nome da assinatura, com letras.".into());
    }
    a.valor = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    a.desde = ler_data(quando).ok_or("Escreva a próxima cobrança em dd/mm/aaaa.")?;
    let mut l = cadastradas(d);
    if l.iter().any(|x| x.id != a.id && chave(&x.nome) == chave(&a.nome)) {
        return Err("Escreva o nome de outro jeito: já existe uma assinatura com este.".into());
    }
    match l.iter_mut().find(|x| x.id == a.id) {
        // sem mexer na data, o dia do mês de antes continua (31 volta a ser 31 depois de fevereiro)
        Some(x) => {
            if proxima(d, &a.id) == Some(a.desde) && x.meses == a.meses {
                a.desde = x.desde;
            }
            *x = a;
        }
        None => l.push(a),
    }
    guardar_cadastradas(d, &l);
    Ok(())
}

fn proxima(d: &Dados, id: &str) -> Option<NaiveDate> {
    proximas(d).into_iter().find(|x| x.0.id == id).map(|x| x.1)
}

pub fn mostrar(cx: &Cx, e: &AppEstado) {
    let d = &e.dados;
    let (minhas, novas) = (proximas(d), descobertas(d, e.hoje));
    let ano = minhas.iter().map(|x| x.0.por_ano()).chain(novas.iter().map(Assinatura::por_ano)).sum::<Centavos>();
    let quantas = format!("{} cadastrada(s) · {} descoberta(s)", minhas.len(), novas.len());
    cx.set_cards(modelo(vec![
        card("🔄 Assinaturas", (minhas.len() + novas.len()).to_string(), quantas, false),
        Resumo { tom: 2, ..card("📅 Por mês, em média", Centavos(ano.0 / 12).to_string(), String::new(), true) },
        Resumo { tom: 2, ..card("📆 Por ano", ano.to_string(), String::new(), true) },
    ]));
    let linhas: Vec<LinhaAss> = minhas
        .into_iter()
        .map(|(a, quando)| {
            let (cat, cat_cor) = rotulo_cat(d, a.cat_id.as_ref());
            let falta = dias(e.hoje, quando);
            LinhaAss {
                onde: onde(d, &a).into(),
                cada: cada(a.meses),
                quando: data_br(quando).into(),
                sit: if falta < 0 { 2 } else { i32::from(falta <= i64::from(d.cfg.alerta)) * 3 },
                valor: a.valor.to_string().into(),
                por_ano: a.por_ano().to_string().into(),
                id: a.id.into(),
                nome: a.nome.into(),
                cat: cat.into(),
                cat_cor,
            }
        })
        .collect();
    cx.set_largo_cat(linhas.iter().map(|l| &l.cat).max_by_key(|c| c.chars().count()).cloned().unwrap_or_default());
    cx.set_assinaturas(modelo(linhas));
    let mudou = |a: &Assinatura| {
        a.mudou.map_or_else(
            || "—".into(),
            |(antes, em)| format!("{} em {} (era {antes})", variacao(antes, a.valor), data_br(em)),
        )
    };
    cx.set_descobertas(modelo(
        novas
            .into_iter()
            .map(|a| LinhaDesc {
                cada: cada(if a.mensal { 1 } else { 12 }),
                ultima: data_br(a.ultima).into(),
                mudou: mudou(&a).into(),
                valor: a.valor.to_string().into(),
                por_ano: a.por_ano().to_string().into(),
                nome: a.nome.into(),
            })
            .collect(),
    ));
    let nomes = |l: Vec<String>| opcoes(l.into_iter().map(SharedString::from).collect());
    cx.set_cadas(nomes(CADA.iter().map(|c| c.1.to_owned()).collect()));
    cx.set_cats(nomes(cats(d).into_iter().map(|c| c.1).collect()));
    cx.set_ondes(nomes(ondes(d).into_iter().map(|o| o.1).collect()));
}

/// Cancelou a janela ou saiu do perfil: apaga o que ficou digitado.
pub fn limpar(cx: &Cx) {
    for f in [Cx::set_a_id, Cx::set_a_nome, Cx::set_a_valor, Cx::set_a_quando] {
        f(cx, SharedString::new());
    }
    for f in [Cx::set_a_cada, Cx::set_a_cat, Cx::set_a_onde] {
        f(cx, 0);
    }
}

fn abrir(ui: &Principal, d: &Dados, a: &Cadastrada, quando: NaiveDate) {
    let cx = ui.global::<Cx>();
    let lista = |l: Vec<Option<Id>>, x: &Option<Id>| indice(&l, x);
    cx.set_a_id(a.id.as_str().into());
    cx.set_a_nome(a.nome.as_str().into());
    cx.set_a_valor(a.valor.numero().into());
    cx.set_a_quando(data_br(quando).into());
    cx.set_a_cada(indice(&CADA.map(|c| c.0), &a.meses));
    cx.set_a_cat(lista(cats(d).into_iter().map(|c| c.0).collect(), &a.cat_id));
    let onde = (a.banco_id.clone().filter(|_| a.cartao_id.is_none()), a.cartao_id.clone());
    cx.set_a_onde(indice(&ondes(d).into_iter().map(|o| o.0).collect::<Vec<_>>(), &onde));
    ui.global::<crate::Form>().set_aberto("assinatura".into());
}

pub(super) fn editar(ui: &Principal, e: &AppEstado, id: &Id) {
    if let Some((a, quando)) = proximas(&e.dados).into_iter().find(|x| x.0.id == id.0) {
        abrir(ui, &e.dados, &a, quando);
    }
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let cx = ui.global::<Cx>();
    let d = &e.dados;
    let (banco_id, cartao_id) = pegar(&ondes(d).into_iter().map(|o| o.0).collect::<Vec<_>>(), cx.get_a_onde());
    let id = cx.get_a_id().to_string();
    let a = Cadastrada {
        id: if id.is_empty() { novo_id().0 } else { id },
        nome: cx.get_a_nome().into(),
        meses: pegar(&CADA.map(|c| c.0), cx.get_a_cada()).max(1),
        cat_id: pegar(&cats(d).into_iter().map(|c| c.0).collect::<Vec<_>>(), cx.get_a_cat()),
        banco_id,
        cartao_id,
        ..Cadastrada::default()
    };
    match salvar(&mut e.dados, a, &cx.get_a_valor(), &cx.get_a_quando()) {
        Ok(()) => {
            limpar(&cx);
            servicos::fechar_form(ui);
            gravar(ui, e);
            servicos::avisar(ui, "🔄 Assinatura salva");
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// A conta ou a compra do cartão já preenchida, para conferir e salvar.
#[allow(clippy::needless_pass_by_value, reason = "o formato que `com_id` pede")]
fn lancar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some((a, quando)) = proximas(&e.dados).into_iter().find(|x| x.0.id == id.0) else { return };
    match a.cartao_id.clone().filter(|c| e.dados.cartoes.iter().any(|x| x.id == *c)) {
        Some(cartao_id) => {
            let compra = Compra {
                id: Id(String::new()),
                cartao_id,
                desc: a.nome,
                cat_id: a.cat_id,
                valor: a.valor,
                data: quando,
                parcelas: 1,
                extras: Extras::new(),
            };
            super::cartoes::abrir_nova(ui, e, &compra);
        }
        None => super::contas::abrir_nova(ui, e, &a, quando),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cx = ui.global::<Cx>();
    cx.on_salvar_assinatura(com(ui, estado, ao_salvar));
    cx.on_editar_assinatura(com_id(ui, estado, |ui, e, id| editar(ui, e, &id)));
    cx.on_lancar_assinatura(com_id(ui, estado, lancar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cx.on_cadastrar_descoberta(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        let Some(x) = usize::try_from(i).ok().and_then(|i| descobertas(&e.dados, e.hoje).into_iter().nth(i)) else {
            return;
        };
        abrir(&ui, &e.dados, &da_descoberta(&e.dados, &x), add_meses(x.ultima, if x.mensal { 1 } else { 12 }));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cx.on_excluir_assinatura(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(a) = cadastradas(&est.borrow().dados).into_iter().find(|a| a.id == id.as_str()) else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        let pergunta = format!("Excluir a assinatura “{}”? O que já foi lançado continua.", a.nome);
        confirmar_exclusao(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            let mut l = cadastradas(&e.dados);
            l.retain(|x| x.id != a.id);
            guardar_cadastradas(&mut e.dados, &l);
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "🗑️ Assinatura excluída");
        });
    });
}

/// A descoberta pronta para cadastrar, com a categoria e o lugar do último lançamento dela.
fn da_descoberta(d: &Dados, x: &Assinatura) -> Cadastrada {
    let k = chave(&x.nome);
    let conta = d.contas.iter().find(|c| c.venc == x.ultima && c.cartao_id.is_none() && chave(&c.desc) == k);
    let compra = d.compras.iter().find(|c| c.data == x.ultima && chave(&c.desc) == k);
    let linha = d.extrato.iter().find(|l| l.data == x.ultima && chave(&l.desc) == k);
    Cadastrada {
        nome: x.nome.clone(),
        valor: x.valor,
        meses: if x.mensal { 1 } else { 12 },
        cat_id: conta.and_then(|c| c.cat_id.clone()).or_else(|| compra.and_then(|c| c.cat_id.clone())),
        banco_id: conta.and_then(|c| c.banco_id.clone()).or_else(|| linha.and_then(|l| l.banco_id.clone())),
        cartao_id: compra.filter(|_| conta.is_none()).map(|c| c.cartao_id.clone()),
        ..Cadastrada::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salva_confere_e_nao_repete_com_a_descoberta() {
        let hoje: NaiveDate = "2026-12-20".parse().unwrap();
        let conta = |mes: u32| serde_json::json!({ "id": mes.to_string(), "desc": "Streaming", "valor": 4_490, "venc": format!("2026-{mes}-05"), "catId": "c", "bancoId": "b" });
        let mut d: Dados =
            serde_json::from_value(serde_json::json!({ "contas": [conta(10), conta(11), conta(12)] })).unwrap();
        let x = descobertas(&d, hoje).remove(0);
        let mut a = da_descoberta(&d, &x);
        assert_eq!((a.cat_id.clone(), a.banco_id.clone()), (Some(Id("c".into())), Some(Id("b".into()))));
        a.id = "1".into();
        for (nome, valor, quando) in
            [("12", "44,90", "05/01/2027"), ("Streaming", "0", "05/01/2027"), ("Streaming", "44,90", "x")]
        {
            assert!(salvar(&mut d, Cadastrada { nome: nome.into(), ..a.clone() }, valor, quando).is_err());
        }
        salvar(&mut d, a.clone(), "49,90", "31/01/2027").unwrap();
        assert!(descobertas(&d, hoje).is_empty(), "cadastrada não aparece duas vezes");
        assert!(
            salvar(&mut d, Cadastrada { id: "2".into(), ..a.clone() }, "1,00", "05/01/2027").is_err(),
            "nome repetido"
        );
        // lançou janeiro: a próxima é 28/02; corrigir só o valor não muda o dia 31
        let mut janeiro = d.contas[0].clone();
        (janeiro.id, janeiro.venc) = (Id("j".into()), "2027-01-31".parse().unwrap());
        d.contas.push(janeiro);
        assert_eq!(proxima(&d, "1"), "2027-02-28".parse().ok());
        salvar(&mut d, a, "59,90", "28/02/2027").unwrap();
        assert_eq!(cadastradas(&d)[0].desde, "2027-01-31".parse().unwrap());
    }
}
