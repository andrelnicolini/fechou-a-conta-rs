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
use fc_report::csv::{Cel, Secao};
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use super::comum::modelo;
use super::detalhe::com_chave;
use super::planejar::{dividas, patrimonio};
use crate::estado::{AppEstado, Estado};
use crate::{Im, LinhaRl, Principal, Resumo, servicos};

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

/// O ano pronto para a tela, o PDF e a planilha.
struct Ano {
    cards: [(&'static str, Centavos); 3],
    /// Fontes, saúde, educação, saldos e bens, nesta ordem.
    secoes: [Secao; 5],
    antes: NaiveDate,
    agora: NaiveDate,
}

fn txt(s: impl Into<String>) -> Cel {
    Cel::Txt(s.into())
}

fn montar(d: &Dados, ano: i32, hoje: NaiveDate) -> Ano {
    let fim = |a: i32| NaiveDate::from_ymd_opt(a, 12, 31).unwrap_or(hoje);
    // o ano ainda não acabou: o saldo é o de hoje
    let (antes, agora) = (fim(ano - 1).min(hoje), fim(ano).min(hoje));
    let cab = |l: &[&str]| l.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    let r = rendimentos(d, ano);
    let recebido: Centavos = r.iter().map(|x| x.2).sum();
    let mut fontes: Vec<Vec<Cel>> =
        r.into_iter().map(|x| vec![txt(x.0), txt(x.1.to_string()), Cel::Num(x.2)]).collect();
    if !fontes.is_empty() {
        fontes.push(vec![txt("Total"), txt(""), Cel::Num(recebido)]);
    }
    let gasto = |titulo, vazio, assunto: &[&str]| {
        let g = gastos(d, ano, assunto);
        let soma: Centavos = g.iter().map(|g| g.valor).sum();
        let mut linhas: Vec<Vec<Cel>> = g
            .into_iter()
            .map(|g| {
                let cnpj = if g.cnpj.is_empty() { "—".into() } else { super::bancos::fmt_doc(&g.cnpj) };
                vec![txt(data_br(g.data)), txt(g.quem), txt(cnpj), Cel::Num(g.valor)]
            })
            .collect();
        if !linhas.is_empty() {
            linhas.push(vec![txt("Total"), txt(""), txt(""), Cel::Num(soma)]);
        }
        (Secao { titulo, cab: cab(&["Dia", "Para quem", "CNPJ", "Valor"]), linhas, larga: 1, vazio }, soma)
    };
    let (saude, soma_saude) = gasto("Gastos com saúde", "Nenhuma conta paga em categorias de saúde neste ano.", &SAUDE);
    let (educacao, soma_educacao) =
        gasto("Gastos com educação", "Nenhuma conta paga em categorias de educação neste ano.", &EDUCACAO);
    let saldo = |nome: &str, tipo: &str, f: &dyn Fn(NaiveDate) -> Centavos| {
        vec![txt(nome), txt(tipo), Cel::Num(f(antes)), Cel::Num(f(agora))]
    };
    let mut saldos: Vec<Vec<Cel>> =
        bancos_ativos(d).map(|b| saldo(&b.nome, "Conta", &|x| saldo_real(d, b, x, hoje))).collect();
    saldos.extend(d.aplic.iter().map(|ap| saldo(&ap.nome, "Aplicação", &|x| super::aplic::saldo_em(ap, x))));
    saldos.extend(dividas::lista(d).iter().map(|x| {
        let tipo = if x.devo { "Dívida" } else { "Me devem" };
        saldo(&x.marca.nome, tipo, &|t| dividas::aberto_em(d, &x.marca.id, t))
    }));
    let bens = patrimonio::bens(d)
        .into_iter()
        .filter(|b| b.desde.is_none_or(|t| t <= agora))
        .map(|b| {
            let custo = b.custo.map_or_else(|| txt("falta informar"), Cel::Num);
            vec![txt(b.nome), txt(b.tipo), txt(b.desde.map_or_else(|| "—".into(), data_br)), custo]
        })
        .collect();
    Ano {
        cards: [("Recebi no ano", recebido), ("Gastos com saúde", soma_saude), ("Gastos com educação", soma_educacao)],
        secoes: [
            Secao {
                titulo: "Quanto recebi de cada fonte",
                cab: cab(&["Fonte", "Lançamentos", "Recebido"]),
                linhas: fontes,
                larga: 0,
                vazio: "Nada recebido neste ano.",
            },
            saude,
            educacao,
            Secao {
                titulo: "Saldos e dívidas",
                cab: vec![
                    "Nome".into(),
                    "Tipo".into(),
                    format!("Em {}", data_br(antes)),
                    format!("Em {}", data_br(agora)),
                ],
                linhas: saldos,
                larga: 0,
                vazio: "Nenhuma conta, aplicação ou dívida cadastrada.",
            },
            Secao {
                titulo: "Bens",
                cab: cab(&["Bem", "Tipo", "Comprado em", "Paguei"]),
                linhas: bens,
                larga: 0,
                vazio: "Nenhum bem cadastrado.",
            },
        ],
        antes,
        agora,
    }
}

/// As linhas de uma tabela para a tela; `total`: a última é a soma.
fn linhas(s: &Secao, total: bool) -> ModelRc<LinhaRl> {
    let n = s.linhas.len();
    let uma = |(i, l): (usize, &Vec<Cel>)| LinhaRl {
        c: modelo(l.iter().map(|c| c.to_string().into()).collect()),
        neg: false,
        total: total && i + 1 == n,
        tom: 0,
        ..LinhaRl::default()
    };
    modelo(s.linhas.iter().enumerate().map(uma).collect())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let ano = ano(e);
    let a = montar(&e.dados, ano, e.hoje);
    let im = ui.global::<Im>();
    im.set_ano(ano.to_string().into());
    im.set_antes(data_br(a.antes).into());
    im.set_agora(data_br(a.agora).into());
    let [fontes, saude, educacao, saldos, bens] = &a.secoes;
    // as linhas têm a mesma ordem das fontes; a última é a soma
    let nomes = rendimentos(&e.dados, ano);
    let abre = |(i, l): (usize, LinhaRl)| match nomes.get(i) {
        Some(f) => com_chave(l, "rendimento", ano, &f.0),
        None => l,
    };
    im.set_rendimentos(modelo(linhas(fontes, true).iter().enumerate().map(abre).collect()));
    im.set_saude(linhas(saude, true));
    im.set_educacao(linhas(educacao, true));
    im.set_saldos(linhas(saldos, false));
    im.set_bens(linhas(bens, false));
    let card = |((rot, v), (icone, tom)): (&(&str, Centavos), (&str, i32))| Resumo {
        rotulo: format!("{icone} {rot}").into(),
        valor: v.to_string().into(),
        detalhe: SharedString::new(),
        dinheiro: true,
        tom,
        ..Resumo::default()
    };
    im.set_cards(modelo(a.cards.iter().zip([("💵", 1), ("🏥", 2), ("🎓", 2)]).map(card).collect()));
}

fn pdf(ui: &Principal, est: &Estado) {
    let (res, ano) = {
        let e = est.borrow();
        let ano = ano(&e);
        let a = montar(&e.dados, ano, e.hoje);
        (fc_report::pdf::imposto(&e.dados, ano, chrono::Local::now().date_naive(), &a.cards, &a.secoes), ano)
    };
    super::relatorio::salvar_pdf(ui, &format!("imposto-de-renda-{ano}.pdf"), res);
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let im = ui.global::<Im>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    im.on_passo(move |p| {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        ANO.with(|c| c.set(Some(ano(&e) + p)));
        mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    im.on_pdf(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.clone();
        super::protegido::para_pdf(&ui, &est, move |ui| pdf(ui, &e));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    im.on_csv(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (planilha, ano) = {
            let e = est.borrow();
            let ano = ano(&e);
            (fc_report::csv::secoes(&e.dados, &montar(&e.dados, ano, e.hoje).secoes), ano)
        };
        let nome = format!("imposto-de-renda-{ano}.csv");
        if super::relatorio::salvar_como(&ui, &nome, "Planilha (CSV)", "csv", planilha.as_bytes()).is_some() {
            servicos::avisar(&ui, "💾 Planilha salva");
        }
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
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let a = montar(&d, 2026, hoje);
        assert_eq!(a.cards.map(|c| c.1.0), [1_200, 50_000, 5_000]);
        let planilha = fc_report::csv::secoes(&d, &a.secoes);
        assert!(planilha.contains("Quanto recebi de cada fonte\r\nFonte;Lançamentos;Recebido\r\nLoja;1;\"9,00\"\r\n"));
        assert!(planilha.contains("05/02/2026;Plano;—;\"200,00\""));
        assert!(fc_report::pdf::imposto(&d, 2026, hoje, &a.cards, &a.secoes).unwrap().starts_with(b"%PDF"));
    }
}
