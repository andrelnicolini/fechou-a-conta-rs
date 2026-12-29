//! O painel ao lado da lista de Cadastros: os últimos lançamentos do item, quanto ele somou no mês e no ano e, nas
//! aplicações, quanto rendeu e quanto falta para a meta.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES_LONGOS, add_dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Aplicacao, Dados, Movimento};
use fc_core::id::Id;
use fc_core::regras::analises::{gasto_cat, partes};
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::compras::chave;
use fc_core::regras::conciliacao::{Origem, movimentos};

use super::Cad;
use crate::telas::comissoes::fmt_pct;
use crate::telas::{aplic, comum, lojas};
use crate::{Resumo, UltCad};

/// Quantos lançamentos o painel mostra.
const ULTIMOS: usize = 5;

/// Dia, texto e valor (negativo = saiu).
type Lanc = (NaiveDate, String, Centavos);

#[derive(Default)]
pub struct Ficha {
    pub numeros: Vec<Resumo>,
    pub ultimos: Vec<UltCad>,
    /// Quanto da meta já foi (0 a 1), "R$ x de R$ y" e o que falta, com o nível de `aplic::plano`.
    pub meta: Option<(f32, String, String, i32)>,
}

/// Se o cadastro tem lançamentos para mostrar.
pub fn tem_lancamentos(c: Cad) -> bool {
    c != Cad::Pix
}

fn lancamentos(c: Cad, d: &Dados, id: &Id, nome: &str) -> Vec<Lanc> {
    let contas = || d.contas.iter().filter(|c| c.cartao_id.is_none());
    let nome_compra = |k: &fc_core::entidades::Compra| (k.data, k.desc.clone(), Centavos(-k.valor.0));
    match c {
        Cad::Pix => Vec::new(),
        Cad::Aplicacoes => {
            let a = d.aplic.iter().find(|a| a.id == *id);
            let tipo = |m: &Movimento| match m.valor.0 {
                _ if m.rendimento() => "Rendimento",
                ..0 => "Resgate",
                _ => "Aporte",
            };
            a.into_iter().flat_map(|a| &a.movs).map(|m| (m.data, tipo(m).to_owned(), m.valor)).collect()
        }
        Cad::Categorias => {
            let e_dela = |k: &Id| {
                let filha = || d.cats.iter().any(|c| c.id == *k && c.pai_id.as_ref() == Some(id));
                k == id || (d.cfg.agrupar_sub && filha())
            };
            let compras = d.compras.iter().filter(|k| k.cat_id.as_ref().is_some_and(e_dela)).map(nome_compra);
            contas()
                .flat_map(|c| partes(c).into_iter().map(move |p| (c, p)))
                .filter(|(_, p)| p.0.as_ref().is_some_and(e_dela))
                .map(|(c, p)| (c.venc, c.desc.clone(), Centavos(-p.1.0)))
                .chain(compras)
                .collect()
        }
        Cad::Bancos => {
            let b = d.bancos.iter().find(|b| b.id == *id);
            b.into_iter()
                .flat_map(|b| movimentos(d, b))
                .map(|(dia, valor, de)| {
                    let texto = match de {
                        Origem::Conta(c) => c.desc.clone(),
                        Origem::Receb(r) => r.desc.clone().or_else(|| r.origem.clone()).unwrap_or_default(),
                        Origem::Aplic(a, _) => a.nome.clone(),
                        Origem::Linha(l) => l.desc.clone(),
                    };
                    (dia, texto, valor)
                })
                .collect()
        }
        Cad::Cartoes => d.compras.iter().filter(|k| k.cartao_id == *id).map(nome_compra).collect(),
        Cad::Lojas => {
            let l = d.lojas.iter().find(|l| l.id == *id);
            let contas = l.into_iter().flat_map(|l| lojas::contas_da_loja(d, l));
            contas.map(|c| (c.venc, c.desc.clone(), Centavos(-c.valor.0))).collect()
        }
        // o fornecedor não fica ligado à conta: vale o nome dele na descrição
        Cad::Fornecedores => {
            let nome = sem_acento(nome.trim());
            contas()
                .filter(|c| nome.chars().count() > 2 && sem_acento(&c.desc).contains(&nome))
                .map(|c| (c.venc, c.desc.clone(), Centavos(-c.valor.0)))
                .collect()
        }
        Cad::Fontes => d
            .receb
            .iter()
            .filter(|r| r.origem.as_deref() == Some(nome))
            .map(|r| (r.recebido_em().unwrap_or(r.data), r.desc.clone().unwrap_or_else(|| nome.to_owned()), r.valor))
            .collect(),
        // aqui o valor é o desconto
        Cad::Motivos => contas()
            .filter(|c| c.motivo_desc.as_deref() == Some(nome))
            .map(|c| (c.paga_em.unwrap_or(c.venc), c.desc.clone(), c.valor_original.unwrap_or(c.valor) - c.valor))
            .collect(),
        Cad::Assinaturas => {
            let minha = |t: &str| chave(t) == chave(nome);
            let compras = d.compras.iter().filter(|k| minha(&k.desc)).map(nome_compra);
            contas()
                .filter(|c| minha(&c.desc))
                .map(|c| (c.venc, c.desc.clone(), Centavos(-c.valor.0)))
                .chain(compras)
                .collect()
        }
    }
}

fn numero(rotulo: String, v: Centavos, detalhe: String, tom: i32) -> Resumo {
    Resumo {
        rotulo: rotulo.into(),
        valor: v.to_string().into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        tom,
        ..Resumo::default()
    }
}

#[allow(clippy::cast_precision_loss, reason = "centavos de uma pessoa cabem num f64")]
fn pct(parte: Centavos, de: Centavos) -> String {
    if de.0 > 0 { format!("{}%", fmt_pct(parte.0 as f64 * 100.0 / de.0 as f64, 2)) } else { String::new() }
}

/// Quanto a aplicação rendeu no mês e desde a abertura. O do mês é sobre o saldo com que ele começou; o outro, sobre
/// tudo o que foi guardado.
fn rendeu(a: &Aplicacao, hoje: NaiveDate) -> [Resumo; 2] {
    let mes = AnoMes::de(hoje);
    let soma =
        |quais: &dyn Fn(&Movimento) -> bool| -> Centavos { a.movs.iter().filter(|m| quais(m)).map(|m| m.valor).sum() };
    let guardado = soma(&|m| !m.rendimento() && m.valor.0 > 0);
    let no_mes = soma(&|m| m.rendimento() && AnoMes::de(m.data) == mes);
    let tudo = soma(&Movimento::rendimento);
    let antes = Some(aplic::saldo_em(a, add_dias(mes.primeiro_dia(), -1))).filter(|s| s.0 > 0).unwrap_or(guardado);
    let tom = |v: Centavos| if v.0 < 0 { 2 } else { i32::from(v.0 > 0) };
    [
        numero("Rendeu no mês".into(), no_mes, pct(no_mes, antes), tom(no_mes)),
        numero("Rendeu desde a abertura".into(), tudo, pct(tudo, guardado), tom(tudo)),
    ]
}

/// O painel do item `id`.
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "fração para a barra")]
pub fn ficha(c: Cad, d: &Dados, id: &Id, nome: &str, hoje: NaiveDate) -> Ficha {
    let mut l = lancamentos(c, d, id, nome);
    let mes = AnoMes::de(hoje);
    let soma = |quais: &dyn Fn(&Lanc) -> bool| -> Centavos { l.iter().filter(|x| quais(x)).map(|x| x.2).sum() };
    let (rot_mes, rot_ano) =
        (format!("Em {}/{}", MESES_LONGOS[mes.mes as usize - 1], mes.ano), format!("Em {}", mes.ano));
    let no_mes = |x: &Lanc| AnoMes::de(x.0) == mes;
    let no_ano = |x: &Lanc| x.0.year() == mes.ano;
    let mut meta = None;
    let numeros = match c {
        Cad::Pix => Vec::new(),
        Cad::Aplicacoes => {
            let Some(a) = d.aplic.iter().find(|a| a.id == *id) else { return Ficha::default() };
            meta = a.meta.filter(|m| m.0 > 0).map(|m| {
                let (s, (falta, nivel)) = (aplic::saldo(a), aplic::plano(a, hoje));
                ((s.0 as f64 / m.0 as f64).clamp(0.0, 1.0) as f32, format!("{s} de {m}"), falta, nivel)
            });
            rendeu(a, hoje).into()
        }
        Cad::Bancos => vec![
            numero(format!("Entrou {}", rot_mes.to_lowercase()), soma(&|x| no_mes(x) && x.2.0 > 0), String::new(), 1),
            numero(
                format!("Saiu {}", rot_mes.to_lowercase()),
                soma(&|x| no_mes(x) && x.2.0 < 0).abs(),
                String::new(),
                2,
            ),
            numero(format!("Entrou {}", rot_ano.to_lowercase()), soma(&|x| no_ano(x) && x.2.0 > 0), String::new(), 1),
            numero(
                format!("Saiu {}", rot_ano.to_lowercase()),
                soma(&|x| no_ano(x) && x.2.0 < 0).abs(),
                String::new(),
                2,
            ),
        ],
        // a mesma conta do orçamento: a compra parcelada pesa em cada fatura
        Cad::Categorias => {
            let gasto = |m| d.cats.iter().find(|k| k.id == *id).map_or(Centavos(0), |k| gasto_cat(d, k, m));
            let ano = (1..=12).map(|m| gasto(AnoMes { ano: mes.ano, mes: m })).sum();
            vec![numero(rot_mes, gasto(mes), String::new(), 0), numero(rot_ano, ano, String::new(), 0)]
        }
        _ => vec![
            numero(rot_mes, soma(&no_mes).abs(), String::new(), 0),
            numero(rot_ano, soma(&no_ano).abs(), String::new(), 0),
        ],
    };
    l.retain(|x| x.0 <= hoje);
    l.sort_by_key(|x| std::cmp::Reverse(x.0));
    let ultimos = l
        .into_iter()
        .take(ULTIMOS)
        .map(|(dia, texto, v)| UltCad {
            data: comum::dia(dia).into(),
            texto: texto.into(),
            valor: v.abs().to_string().into(),
            neg: v.0 < 0,
        })
        .collect();
    Ficha { numeros, ultimos, meta }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn rendimento_meta_e_totais_do_mes_e_do_ano() {
        let hoje: NaiveDate = "2026-12-20".parse().unwrap();
        let d = Dados {
            aplic: from_value(json!([{ "id": "a", "nome": "Reserva", "meta": 200_000, "prazo": "2027-02", "movs": [
                { "data": "2026-10-01", "valor": 100_000 },
                { "data": "2026-11-30", "valor": 1_000, "rend": true },
                { "data": "2026-12-15", "valor": 2_020, "rend": true }
            ] }]))
            .unwrap(),
            cats: from_value(json!([{ "id": "c", "nome": "Lazer" }, { "id": "x", "nome": "Outra" }])).unwrap(),
            contas: from_value(json!([
                { "id": "1", "desc": "Cinema", "valor": 5_000, "venc": "2026-12-10", "catId": "c" },
                { "id": "2", "desc": "Parque", "valor": 7_000, "venc": "2026-03-10", "catId": "c" },
                { "id": "3", "desc": "Show", "valor": 9_000, "venc": "2026-12-30", "catId": "c" },
                { "id": "4", "desc": "Pintor José", "valor": 1_000, "venc": "2025-12-10", "catId": "x" }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        let f = |c, id: &str, nome| ficha(c, &d, &Id(id.into()), nome, hoje);
        let a = f(Cad::Aplicacoes, "a", "Reserva");
        let textos = |l: &[Resumo]| {
            l.iter().map(|r| format!("{} {}", r.valor, r.detalhe).replace('\u{a0}', " ")).collect::<Vec<_>>()
        };
        assert_eq!(textos(&a.numeros), ["R$ 20,20 2%", "R$ 30,20 3,02%"]);
        let (fracao, de, falta, _) = a.meta.unwrap();
        assert!((fracao - 0.5151).abs() < 0.001, "{fracao}");
        assert_eq!(de.replace('\u{a0}', " "), "R$ 1.030,20 de R$ 2.000,00");
        assert!(falta.contains("guarde"), "{falta}");
        assert_eq!(a.ultimos[0].texto, "Rendimento");

        let c = f(Cad::Categorias, "c", "Lazer");
        assert_eq!(textos(&c.numeros), ["R$ 140,00 ", "R$ 210,00 "]);
        let nomes: Vec<_> = c.ultimos.iter().map(|u| u.texto.as_str()).collect();
        assert_eq!(nomes, ["Cinema", "Parque"], "o que ainda vai vencer não é um último lançamento");
        assert_eq!(f(Cad::Fornecedores, "p", "pintor jose").ultimos.len(), 1, "pelo nome, sem acento");
    }
}
