//! Resumo para o imposto de renda: junta por ano o que a declaração pede (rendimentos, saúde, educação, saldos, dívidas
//! e bens). Só organiza: não calcula imposto.

use std::cell::Cell;

use chrono::{Datelike, NaiveDate};
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::{bancos_ativos, nome_cat, partes};
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::conciliacao::saldo_real;
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use super::planejar::{dividas, patrimonio};
use crate::estado::{AppEstado, Estado};
use crate::{Im, LinhaRl, Principal, Resumo};

thread_local! {
    /// O ano escolhido nas setas; sem escolha, o do mês no topo.
    static ANO: Cell<Option<i32>> = const { Cell::new(None) };
}

fn ano(e: &AppEstado) -> i32 {
    ANO.with(Cell::get).unwrap_or(e.mes.ano)
}

/// Começos de palavra que, no nome da categoria (ou da de cima), dizem o assunto.
const SAUDE: [&str; 9] =
    ["saude", "medic", "dentist", "odonto", "hospita", "farmac", "psicolog", "fisioterap", "exame"];
const EDUCACAO: [&str; 7] = ["educa", "escola", "faculdade", "universidade", "colegio", "creche", "ensino"];

fn e_de(d: &Dados, cat: Option<&Id>, assunto: &[&str]) -> bool {
    cat.is_some()
        && sem_acento(&nome_cat(d, cat))
            .split(|c: char| !c.is_alphanumeric())
            .any(|p| assunto.iter().any(|a| p.starts_with(a)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gasto {
    pub data: NaiveDate,
    pub quem: String,
    pub cnpj: String,
    pub valor: Centavos,
}

/// O que foi pago no ano com um assunto: contas pagas e compras no cartão (pela data da compra).
#[must_use]
pub fn gastos(d: &Dados, ano: i32, assunto: &[&str]) -> Vec<Gasto> {
    let mut l: Vec<Gasto> = Vec::new();
    for c in d.contas.iter().filter(|c| c.paga && c.cartao_id.is_none()) {
        let data = c.paga_em.unwrap_or(c.venc);
        let valor: Centavos = partes(c).iter().filter(|p| e_de(d, p.0.as_ref(), assunto)).map(|p| p.1).sum();
        if data.year() == ano && valor.0 != 0 {
            let nota = c.nota.as_ref();
            let loja = nota.and_then(|n| n.loja.clone()).filter(|l| !l.is_empty());
            let cnpj = nota.and_then(|n| n.cnpj.clone()).unwrap_or_default();
            l.push(Gasto { data, quem: loja.unwrap_or_else(|| c.desc.clone()), cnpj, valor });
        }
    }
    for c in d.compras.iter().filter(|c| c.data.year() == ano && e_de(d, c.cat_id.as_ref(), assunto)) {
        l.push(Gasto { data: c.data, quem: format!("{} (cartão)", c.desc), cnpj: String::new(), valor: c.valor });
    }
    l.sort_by_key(|g| g.data);
    l
}

/// O que caiu no ano, por fonte: (nome, lançamentos, total), do maior para o menor.
#[must_use]
pub fn rendimentos(d: &Dados, ano: i32) -> Vec<(String, usize, Centavos)> {
    let mut l: Vec<(String, usize, Centavos)> = Vec::new();
    for r in d.receb.iter().filter(|r| r.recebido && dividas::da_divida(&r.extras).is_none()) {
        if r.recebido_em().unwrap_or(r.data).year() != ano {
            continue;
        }
        let nome = r.origem.clone().filter(|o| !o.is_empty()).unwrap_or_else(|| "Sem fonte".into());
        match l.iter_mut().find(|x| x.0 == nome) {
            Some(x) => (x.1, x.2) = (x.1 + 1, x.2 + r.valor),
            None => l.push((nome, 1, r.valor)),
        }
    }
    l.sort_by_key(|x| std::cmp::Reverse(x.2));
    l
}

fn linha(c: Vec<String>, total: bool) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg: false, total, tom: 0 }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, ano) = (&e.dados, ano(e));
    let im = ui.global::<Im>();
    let fim = |a: i32| NaiveDate::from_ymd_opt(a, 12, 31).unwrap_or(e.hoje);
    // o ano ainda não acabou: o saldo é o de hoje
    let (antes, agora) = (fim(ano - 1).min(e.hoje), fim(ano).min(e.hoje));
    im.set_ano(ano.to_string().into());
    im.set_antes(data_br(antes).into());
    im.set_agora(data_br(agora).into());
    let r = rendimentos(d, ano);
    let (saude, educacao) = (gastos(d, ano, &SAUDE), gastos(d, ano, &EDUCACAO));
    let soma = |l: &[Gasto]| l.iter().map(|g| g.valor).sum::<Centavos>();
    let recebido: Centavos = r.iter().map(|x| x.2).sum();
    let mut l: Vec<LinhaRl> =
        r.iter().map(|x| linha(vec![x.0.clone(), x.1.to_string(), x.2.to_string()], false)).collect();
    if !l.is_empty() {
        l.push(linha(vec!["Total".into(), String::new(), recebido.to_string()], true));
    }
    im.set_rendimentos(modelo(l));
    let lista = |g: &[Gasto]| {
        let mut l: Vec<LinhaRl> = g
            .iter()
            .map(|g| {
                let cnpj = if g.cnpj.is_empty() { "—".into() } else { super::bancos::fmt_doc(&g.cnpj) };
                linha(vec![data_br(g.data), g.quem.clone(), cnpj, g.valor.to_string()], false)
            })
            .collect();
        if !l.is_empty() {
            l.push(linha(vec!["Total".into(), String::new(), String::new(), soma(g).to_string()], true));
        }
        modelo(l)
    };
    im.set_saude(lista(&saude));
    im.set_educacao(lista(&educacao));
    let dois = |f: &dyn Fn(NaiveDate) -> Centavos| [f(antes).to_string(), f(agora).to_string()];
    let mut l: Vec<LinhaRl> = Vec::new();
    for b in bancos_ativos(d) {
        let [a, z] = dois(&|x| saldo_real(d, b, x, e.hoje));
        l.push(linha(vec![b.nome.clone(), "Conta".into(), a, z], false));
    }
    for ap in &d.aplic {
        let [a, z] = dois(&|x| super::aplic::saldo_em(ap, x));
        l.push(linha(vec![ap.nome.clone(), "Aplicação".into(), a, z], false));
    }
    for x in dividas::lista(d) {
        let [a, z] = dois(&|t| dividas::aberto_em(d, &x.marca.id, t));
        let tipo = if x.devo { "Dívida" } else { "Me devem" };
        l.push(linha(vec![x.marca.nome, tipo.into(), a, z], false));
    }
    im.set_saldos(modelo(l));
    let bens = patrimonio::bens(d);
    im.set_bens(modelo(
        bens.iter()
            .filter(|b| b.desde.is_none_or(|t| t <= agora))
            .map(|b| {
                let custo = b.custo.map_or_else(|| "falta informar".into(), |v| v.to_string());
                linha(vec![b.nome.clone(), b.tipo.clone(), b.desde.map_or_else(|| "—".into(), data_br), custo], false)
            })
            .collect(),
    ));
    let card = |rot: &str, v: Centavos| Resumo {
        rotulo: rot.into(),
        valor: v.to_string().into(),
        detalhe: SharedString::new(),
        dinheiro: true,
        tom: 0,
    };
    im.set_cards(modelo(vec![
        card("💵 Recebi no ano", recebido),
        card("🏥 Gastos com saúde", soma(&saude)),
        card("🎓 Gastos com educação", soma(&educacao)),
    ]));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Im>().on_passo(move |p| {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        ANO.with(|c| c.set(Some(ano(&e) + p)));
        mostrar(&ui, &e);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn junta_o_ano_por_assunto() {
        let d: Dados = serde_json::from_value(serde_json::json!({
            "cats": [{ "id": "s", "nome": "Saúde" }, { "id": "e", "nome": "Educação" }, { "id": "f", "nome": "Inglês", "paiId": "e" },
                     { "id": "x", "nome": "Lazer" }],
            "contas": [
                { "id": "1", "desc": "Dentista", "valor": 10_000, "venc": "2026-01-05", "paga": true, "pagaEm": "2025-12-30", "catId": "s" },
                { "id": "2", "desc": "Plano", "valor": 20_000, "venc": "2026-02-05", "paga": true, "catId": "s" },
                { "id": "3", "desc": "Curso", "valor": 5_000, "venc": "2026-02-05", "paga": true, "catId": "f" },
                { "id": "4", "desc": "Consulta", "valor": 5_000, "venc": "2026-03-05", "catId": "s" }
            ],
            "compras": [{ "id": "5", "cartaoId": "c", "desc": "Óculos", "valor": 30_000, "data": "2026-04-01", "parcelas": 3, "catId": "s" }],
            "receb": [
                { "id": "6", "valor": 100, "data": "2026-01-10", "recebido": true, "origem": "Salário" },
                { "id": "7", "valor": 200, "data": "2026-02-10", "recebido": true, "origem": "Salário" },
                { "id": "8", "valor": 900, "data": "2026-02-10", "recebido": true, "origem": "Loja", "comissao": true },
                { "id": "9", "valor": 900, "data": "2026-02-10", "origem": "Loja" },
                { "id": "10", "valor": 700, "data": "2026-02-10", "recebido": true, "divida": { "id": "d", "nome": "João", "em": "2026-01-01" } }
            ]
        }))
        .unwrap();
        let v = |a| gastos(&d, 2026, a).iter().map(|g| (g.quem.clone(), g.valor.0)).collect::<Vec<_>>();
        assert_eq!(
            v(&SAUDE),
            [("Plano".into(), 20_000), ("Óculos (cartão)".into(), 30_000)],
            "o de 2025 e o não pago ficam fora"
        );
        assert_eq!(v(&EDUCACAO), [("Curso".into(), 5_000)], "a subcategoria conta");
        assert_eq!(rendimentos(&d, 2026), [("Loja".into(), 1, Centavos(900)), ("Salário".into(), 2, Centavos(300))]);
    }
}
