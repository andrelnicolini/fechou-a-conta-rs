//! A aba "Marketplace" (Notas Fiscais): as compras na Shopee, no Mercado Livre… com a entrega, a devolução e os códigos.
//! O gasto é a conta ou a compra do cartão de sempre: nada conta duas vezes.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::{mes_de, no_mes};
use fc_core::regras::pedidos::{Comprada, MARKETPLACES, Pedido, Situacao, compradas, guardar};
use slint::{ComponentHandle, SharedString};

use super::assinaturas::{Onde, cats, ondes};
use super::cartoes::{self, NovaCompra};
use super::compras::card;
use super::comum::{com_desfazer, com_id, gravar, indice, mes_maiusculo, modelo, nome_banco, opcoes, pegar, quantas};
use super::contas::{self, ler_data};
use super::detalhe;
use crate::acesso::novo_id;
use crate::estado::{AppEstado, Estado};
use crate::{LinhaPed, LojaPed, Pd, Principal, Resumo, servicos};

fn lojas() -> [&'static str; MARKETPLACES.len()] {
    MARKETPLACES.map(|m| m.0)
}

/// O que ainda pede atenção, de qualquer mês.
fn pendente(s: Situacao) -> bool {
    matches!(s, Situacao::ACaminho | Situacao::Atrasada | Situacao::Devolvida)
}

/// "SHOPEE · Fone": a descrição do gasto novo.
fn descricao(p: &Pedido) -> String {
    if p.loja == "Outro" { p.produto.clone() } else { format!("{} · {}", p.loja, p.produto) }
}

fn linha(d: &Dados, c: &Comprada, hoje: NaiveDate) -> LinhaPed {
    let p = &c.pedido;
    let s = p.situacao(hoje);
    let em = |x: Option<NaiveDate>, antes: &str| x.map_or_else(String::new, |x| format!("{antes} {}", data_br(x)));
    let (sit, texto, prazo) = match s {
        Situacao::Comprada => (-1, "", String::new()),
        Situacao::ACaminho => (0, "A caminho", em(p.chega, "até")),
        Situacao::Atrasada => (2, "Atrasada", em(p.chega, "era até")),
        Situacao::Recebida => (1, "Recebida", em(p.recebido, "em")),
        Situacao::Devolvida => (3, "Devolvida", "falta o reembolso".into()),
        Situacao::Reembolsada => (1, "Reembolso", em(p.reembolso, "em")),
    };
    let cartao = d.cartoes.iter().find(|x| Some(&x.id) == c.cartao_id.as_ref());
    LinhaPed {
        id: c.id.as_str().into(),
        loja: p.loja.as_str().into(),
        produto: c.produto.as_str().into(),
        data: data_br(c.data).into(),
        onde: cartao.map_or_else(|| nome_banco(d, c.banco_id.as_ref()), |x| format!("💳{}", x.nome)).into(),
        vezes: if c.parcelas > 1 { format!("em {} vezes", c.parcelas).into() } else { SharedString::new() },
        sit,
        sit_texto: texto.into(),
        prazo: prazo.into(),
        valor: c.valor.to_string().into(),
        codigo: if p.rastreio.is_empty() { &p.numero } else { &p.rastreio }.into(),
        rastreio: !p.rastreio.is_empty(),
        botao: match s {
            Situacao::ACaminho | Situacao::Atrasada => 1,
            Situacao::Devolvida => 2,
            _ => 0,
        },
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, hoje, ano) = (&e.dados, e.hoje, e.mes.ano);
    let pd = ui.global::<Pd>();
    let l = compradas(d);
    // a que devolveu o dinheiro não foi gasto
    let gasto = |c: &&Comprada| c.pedido.reembolso.is_none();
    let do_mes = |c: &&Comprada| no_mes(&d.cfg, c.data, e.mes);
    let soma = |v: Vec<&Comprada>| v.iter().map(|c| c.valor).sum::<Centavos>();
    let quais = |s: Situacao| l.iter().filter(|c| c.pedido.situacao(hoje) == s).collect::<Vec<_>>();
    let deste_ano: Vec<&Comprada> = l.iter().filter(gasto).filter(|c| c.data.year() == ano).collect();
    let deste_mes: Vec<&Comprada> = l.iter().filter(gasto).filter(do_mes).collect();
    let (atrasadas, devolvidas) = (quais(Situacao::Atrasada), quais(Situacao::Devolvida));
    let contar = |v: &[&Comprada]| quantas(v.len(), "compra", "compras");
    let abre = |c: Resumo, periodo: String| Resumo { abre: detalhe::chave("marketplace", periodo, ""), ..c };
    let (qtd_mes, qtd_ano, qtd_dev) = (contar(&deste_mes), contar(&deste_ano), contar(&devolvidas));
    let mes = format!("{} de {ano}", mes_maiusculo(e.mes.mes));
    pd.set_cards(modelo(vec![
        abre(
            Resumo { tom: 2, ..card(&format!("🛍️ {mes}"), soma(deste_mes).to_string(), qtd_mes, true) },
            e.mes.to_string(),
        ),
        abre(
            Resumo { tom: 2, ..card(&format!("📆 Em {ano}"), soma(deste_ano.clone()).to_string(), qtd_ano, true) },
            ano.to_string(),
        ),
        Resumo {
            tom: if atrasadas.is_empty() { 0 } else { 2 },
            ..card(
                "🚚 Para chegar",
                (quais(Situacao::ACaminho).len() + atrasadas.len()).to_string(),
                quantas(atrasadas.len(), "atrasada", "atrasadas"),
                false,
            )
        },
        Resumo { tom: 1, ..card("↩️ Falta o reembolso", soma(devolvidas).to_string(), qtd_dev, true) },
    ]));
    let linhas = |f: &dyn Fn(&&Comprada) -> bool| modelo(l.iter().filter(f).map(|c| linha(d, c, hoje)).collect());
    let espera = |c: &&Comprada| pendente(c.pedido.situacao(hoje));
    pd.set_acompanhar(linhas(&espera));
    pd.set_compras(linhas(&|c| do_mes(c) && !espera(c)));
    pd.set_mes(mes.into());
    let mut por_loja: BTreeMap<String, (usize, Centavos, Centavos)> = BTreeMap::new();
    for c in &deste_ano {
        let x = por_loja.entry(c.pedido.loja.clone()).or_default();
        x.0 += 1;
        x.1 += if do_mes(c) { c.valor } else { Centavos::ZERO };
        x.2 += c.valor;
    }
    pd.set_ano(ano.to_string().into());
    pd.set_lojas(modelo(
        por_loja
            .into_iter()
            .map(|(loja, (n, mes, total))| LojaPed {
                chave: detalhe::chave("marketplace", ano, &loja),
                loja: loja.into(),
                n: n.to_string().into(),
                mes: mes.to_string().into(),
                ano: total.to_string().into(),
            })
            .collect(),
    ));
    let nomes = |l: Vec<String>| opcoes(l.into_iter().map(SharedString::from).collect());
    pd.set_marketplaces(nomes(lojas().map(str::to_owned).to_vec()));
    pd.set_cats(nomes(cats(d).into_iter().map(|c| c.1).collect()));
    let escolha = std::iter::once("— escolha —".to_owned());
    pd.set_ondes(nomes(escolha.chain(ondes(d).into_iter().skip(1).map(|o| o.1)).collect()));
    if pd.get_p_id().is_empty() && pd.get_p_data().is_empty() {
        pd.set_p_data(data_br(hoje).into());
    }
}

/// Cancelou a janela ou saiu do perfil: apaga o que ficou digitado.
pub fn limpar(pd: &Pd) {
    for f in [
        Pd::set_p_id,
        Pd::set_p_produto,
        Pd::set_p_valor,
        Pd::set_p_data,
        Pd::set_p_chega,
        Pd::set_p_numero,
        Pd::set_p_rastreio,
        Pd::set_p_recebido,
        Pd::set_p_devolvido,
        Pd::set_p_reembolso,
        Pd::set_p_resumo,
    ] {
        f(pd, SharedString::new());
    }
    pd.set_p_parcelas("1".into());
    pd.set_p_loja(indice(&lojas(), &"Shopee"));
    pd.set_p_cat(0);
    pd.set_p_onde(0);
}

/// Os campos do pedido, conferidos.
///
/// # Errors
/// O campo que falta ou que não dá para ler, para mostrar embaixo dele.
fn ler_pedido(loja: &str, textos: [&str; 7]) -> Result<Pedido, String> {
    let [produto, numero, rastreio, chega, recebido, devolvido, reembolso] = textos.map(|t| t.trim().to_owned());
    if produto.is_empty() {
        return Err("Escreva o produto.".into());
    }
    let dia = |t: &str, qual: &str| match t {
        "" => Ok(None),
        t => ler_data(t).map(Some).ok_or(format!("{qual}: escreva em dd/mm/aaaa, ou deixe em branco.")),
    };
    Ok(Pedido {
        loja: loja.into(),
        produto,
        numero,
        rastreio,
        chega: dia(&chega, "Chega até")?,
        recebido: dia(&recebido, "Recebi em")?,
        devolvido: dia(&devolvido, "Devolvi em")?,
        reembolso: dia(&reembolso, "Dinheiro voltou em")?,
        fora: false,
    })
}

fn ao_editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(c) = compradas(&e.dados).into_iter().find(|c| c.id == id) else { return };
    let (pd, p) = (ui.global::<Pd>(), &c.pedido);
    let dia = |x: Option<NaiveDate>| SharedString::from(x.map_or_else(String::new, data_br));
    limpar(&pd);
    pd.set_p_loja(lojas().iter().position(|l| *l == p.loja).and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
    pd.set_p_produto(c.produto.as_str().into());
    pd.set_p_numero(p.numero.as_str().into());
    pd.set_p_rastreio(p.rastreio.as_str().into());
    pd.set_p_chega(dia(p.chega));
    pd.set_p_recebido(dia(p.recebido));
    pd.set_p_devolvido(dia(p.devolvido));
    pd.set_p_reembolso(dia(p.reembolso));
    let l = linha(&e.dados, &c, e.hoje);
    let partes = [l.data, l.onde, l.vezes].map(|t| t.to_string());
    pd.set_p_resumo(partes.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ").into());
    pd.set_p_valor(l.valor);
    pd.set_p_id(id.0.into());
    ui.global::<crate::Form>().set_aberto("pedido".into());
}

fn ao_salvar(ui: &Principal, estado: &Estado) {
    let pd = ui.global::<Pd>();
    let textos = [
        pd.get_p_produto(),
        pd.get_p_numero(),
        pd.get_p_rastreio(),
        pd.get_p_chega(),
        pd.get_p_recebido(),
        pd.get_p_devolvido(),
        pd.get_p_reembolso(),
    ];
    let p = match ler_pedido(pegar(&lojas(), pd.get_p_loja()), textos.each_ref().map(SharedString::as_str)) {
        Ok(p) => p,
        Err(erro) => return servicos::erro_form(ui, &erro),
    };
    let id = pd.get_p_id();
    if id.is_empty() {
        if let Err(erro) = lancar(ui, estado, &pd, &p) {
            servicos::erro_form(ui, &erro);
        }
        return;
    }
    let mut e = estado.borrow_mut();
    let feito = guardar(&mut e.dados, &Id(id.into()), &p);
    limpar(&pd);
    servicos::fechar_form(ui);
    gravar(ui, &mut e);
    servicos::avisar(ui, if feito { "🛍️ Compra atualizada" } else { "Esta compra não existe mais." });
}

/// A compra nova: no cartão, entra na fatura; numa conta, sai paga no dia.
fn lancar(ui: &Principal, estado: &Estado, pd: &Pd, p: &Pedido) -> Result<(), String> {
    let mut e = estado.borrow_mut();
    let valor = pd.get_p_valor().to_string();
    if Centavos::ler(&valor).is_none_or(|v| v.0 <= 0) {
        return Err("Informe o valor da compra.".into());
    }
    let data = ler_data(&pd.get_p_data()).filter(|x| *x <= e.hoje);
    let data = data.ok_or("Escreva a data da compra em dd/mm/aaaa, até hoje.")?;
    let locais: Vec<Onde> = ondes(&e.dados).into_iter().map(|o| o.0).collect();
    let (banco, cartao) = pegar(&locais, pd.get_p_onde());
    let cat = pegar(&cats(&e.dados).into_iter().map(|c| c.0).collect::<Vec<_>>(), pd.get_p_cat());
    let (desc, id) = (descricao(p), novo_id());
    if cartao.is_some() {
        let f = NovaCompra {
            cartao_id: cartao,
            desc,
            cat_id: cat,
            valor,
            data: data_br(data),
            parcelas: pd.get_p_parcelas().into(),
            ..NovaCompra::default()
        };
        let mut cp = cartoes::ler_compra(&e.dados, &f, None, id)?;
        cp.extras.insert("pedido".into(), serde_json::to_value(p).unwrap_or_default());
        drop(e);
        limpar(pd);
        cartoes::limpar_compra(&ui.global::<crate::Cc>());
        cartoes::lancar(ui, estado, cp, None);
        return Ok(());
    }
    if banco.is_none() {
        return Err("Escolha com que conta ou cartão pagou.".into());
    }
    let f = contas::Formulario { desc, valor, venc: data_br(data), cat, banco, ..contas::Formulario::default() };
    contas::salvar(&mut e.dados, &f, None, || id.clone())?;
    contas::pagar_no_dia(&mut e.dados, &id);
    guardar(&mut e.dados, &id, p);
    e.mes = mes_de(&e.dados.cfg, data);
    limpar(pd);
    servicos::fechar_form(ui);
    gravar(ui, &mut e);
    servicos::avisar(ui, "🛍️ Compra lançada e paga");
    Ok(())
}

/// Um botão da linha: muda o pedido, com "Desfazer".
fn mudar(ui: &Principal, estado: &Estado, id: &str, aviso: &str, f: impl FnOnce(&mut Pedido, NaiveDate)) {
    com_desfazer(ui, estado, |d, hoje| {
        let mut c = compradas(d).into_iter().find(|c| c.id.as_str() == id)?;
        f(&mut c.pedido, hoje);
        guardar(d, &c.id, &c.pedido).then(|| aviso.to_owned())
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pd = ui.global::<Pd>();
    limpar(&pd);
    pd.on_editar(com_id(ui, estado, ao_editar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pd.on_salvar(move || {
        if let Some(ui) = fraca.upgrade() {
            ao_salvar(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pd.on_recebi(move |id| {
        if let Some(ui) = fraca.upgrade() {
            mudar(&ui, &est, &id, "📦 Compra recebida", |p, hoje| p.recebido = Some(hoje));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pd.on_voltou(move |id| {
        if let Some(ui) = fraca.upgrade() {
            mudar(&ui, &est, &id, "↩️ Reembolso marcado", |p, hoje| p.reembolso = Some(hoje));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pd.on_tirar(move |id| {
        if let Some(ui) = fraca.upgrade() {
            servicos::fechar_form(&ui);
            limpar(&ui.global::<Pd>());
            mudar(&ui, &est, &id, "Saiu desta aba. O gasto continua em Meu Movimento.", |p, _| p.fora = true);
        }
    });
    // o valor, a data e onde pagou são do gasto: muda na janela dele
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pd.on_abrir_gasto(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::fechar_form(&ui);
        limpar(&ui.global::<Pd>());
        let tipo =
            if est.borrow().dados.compras.iter().any(|c| c.id.as_str() == id.as_str()) { "compra" } else { "conta" };
        detalhe::ao_clicar(&ui, &est, &format!("{tipo}:{id}"));
    });
    let fraca = ui.as_weak();
    pd.on_copiar(move |t| {
        if let Some(ui) = fraca.upgrade() {
            super::protegido::copiar(&ui, &t);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_o_pedido_e_escreve_a_linha() {
        let p = ler_pedido("Shopee", [" Fone ", "123", "", "18/12/2026", "", "", ""]).unwrap();
        assert_eq!((descricao(&p).as_str(), p.numero.as_str()), ("Shopee · Fone", "123"));
        assert_eq!(descricao(&Pedido { loja: "Outro".into(), ..p.clone() }), "Fone");
        assert!(ler_pedido("Shopee", ["", "", "", "", "", "", ""]).unwrap_err().starts_with("Escreva o produto"));
        assert!(ler_pedido("Shopee", ["Fone", "", "", "", "", "x", ""]).unwrap_err().starts_with("Devolvi em"));
        let mut d: Dados = serde_json::from_value(serde_json::json!({ "contas": [
            { "id": "1", "desc": "Shopee · Fone", "valor": 9_990, "venc": "2026-12-10", "paga": true }
        ]}))
        .unwrap();
        guardar(&mut d, &Id("1".into()), &p);
        let hoje = "2026-12-20".parse().unwrap();
        let l = linha(&d, &compradas(&d)[0], hoje);
        assert_eq!((l.sit, l.prazo.as_str(), l.botao, l.codigo.as_str()), (2, "era até 18/12/2026", 1, "123"));
    }
}
