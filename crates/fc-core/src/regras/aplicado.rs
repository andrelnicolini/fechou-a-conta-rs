//! A mesma aplicação duas vezes no app: o dinheiro sai (ou volta) uma vez no banco, mas está em Aplicações e também como
//! gasto, como entrada ou num segundo movimento igual. O saldo do banco e o mês contavam em dobro.

use std::collections::HashSet;

use chrono::NaiveDate;
use serde_json::Value;

use super::conciliacao::{Lado, dia_pago, eh_aplicacao, em_dinheiro, ligar, nomes_combinam};
use crate::data::dias;
use crate::dinheiro::Centavos;
use crate::entidades::{Aplicacao, Dados, LinhaExtrato, Movimento};
use crate::id::Id;
use crate::regras::categorizacao::sem_acento;

/// O dia digitado e o do banco podem ser um pouco diferentes.
const DIAS: i64 = 3;
/// A pessoa já disse que são duas de verdade.
const RECUSADA: &str = "naoDobro";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outra {
    Gasto(Id),
    Entrada(Id),
    /// Outro movimento da mesma aplicação, que veio do extrato.
    Movimento,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dobrada {
    pub aplic: Id,
    /// Posição em `movs` do movimento registrado na aplicação.
    pub mov: usize,
    pub outra: Outra,
    pub dia: NaiveDate,
    pub valor: Centavos,
    /// Como está escrito no outro lugar.
    pub texto: String,
}

fn da_linha(m: &Movimento) -> Option<&str> {
    m.extras.get("linha").and_then(Value::as_str)
}

/// Mesmo banco, mesmo valor, até 3 dias de diferença, e o texto ou a categoria fala de aplicação.
#[must_use]
pub fn dobradas(d: &Dados) -> Vec<Dobrada> {
    let linha_de = |id: &Id| d.extrato.iter().find(|l| l.conc.as_ref().is_some_and(|c| c.id == *id));
    let fala = |a: &Aplicacao, desc: &str, linha: Option<&LinhaExtrato>, cat: Option<&Id>| {
        let cat = d.cats.iter().find(|c| Some(&c.id) == cat).map_or_default(|c| sem_acento(&c.nome));
        let serve = |t: &str| eh_aplicacao(t) || nomes_combinam(&a.nome, t);
        serve(desc) || linha.is_some_and(|l| serve(&l.desc)) || cat.contains("aporte") || cat.contains("aplicac")
    };
    let mut usados: HashSet<&Id> = HashSet::new();
    let mut achadas = Vec::new();
    for a in &d.aplic {
        let mut repetidos: HashSet<usize> = HashSet::new();
        for (i, m) in a.movs.iter().enumerate() {
            if m.rendimento() || m.valor.0 == 0 || m.extras.contains_key(RECUSADA) {
                continue;
            }
            let perto = |dia: NaiveDate| dias(dia, m.data).abs() <= DIAS;
            let achada = |outra, texto: &str| Dobrada {
                aplic: a.id.clone(),
                mov: i,
                outra,
                dia: m.data,
                valor: m.valor.abs(),
                texto: texto.to_owned(),
            };
            // este já é o do extrato: o que tem outra linha do extrato é outro dinheiro
            let ligado = da_linha(m).is_some();
            if !ligado {
                let igual = a.movs.iter().enumerate().find(|(j, o)| {
                    let criado = |l: &LinhaExtrato| {
                        da_linha(o) == Some(l.id.as_str())
                            && l.conc.as_ref().is_some_and(|c| c.extras.get("criado") == Some(&Value::Bool(true)))
                    };
                    o.valor == m.valor && perto(o.data) && !repetidos.contains(j) && d.extrato.iter().any(criado)
                });
                if let Some((j, o)) = igual {
                    repetidos.insert(j);
                    let linha = d.extrato.iter().find(|l| da_linha(o) == Some(l.id.as_str()));
                    achadas.push(achada(Outra::Movimento, linha.map_or("", |l| &l.desc)));
                    continue;
                }
            }
            let Some(banco) = &a.banco_id else { continue };
            if m.valor.0 > 0 {
                let gasto = d
                    .contas
                    .iter()
                    .filter(|c| c.paga && c.valor == m.valor && c.banco_id.as_ref() == Some(banco))
                    .filter(|c| c.cartao_id.is_none() && !em_dinheiro(&c.extras) && !usados.contains(&c.id))
                    // o comprovante guardado iria embora junto
                    .filter(|c| c.anexos.as_ref().is_none_or(Vec::is_empty) && perto(dia_pago(c)))
                    .find(|c| {
                        let linha = linha_de(&c.id);
                        !(ligado && linha.is_some()) && fala(a, &c.desc, linha, c.cat_id.as_ref())
                    });
                if let Some(c) = gasto {
                    usados.insert(&c.id);
                    achadas.push(achada(Outra::Gasto(c.id.clone()), &c.desc));
                }
            } else {
                let entrada = d
                    .receb
                    .iter()
                    .filter(|r| r.recebido && r.valor == -m.valor && r.banco_id.as_ref() == Some(banco))
                    .filter(|r| r.comissao != Some(true) && !em_dinheiro(&r.extras) && !usados.contains(&r.id))
                    .filter(|r| perto(r.recebido_em().unwrap_or(r.data)))
                    .find(|r| {
                        let linha = linha_de(&r.id);
                        !(ligado && linha.is_some())
                            && fala(a, r.desc.as_deref().unwrap_or(""), linha, r.cat_id.as_ref())
                    });
                if let Some(r) = entrada {
                    usados.insert(&r.id);
                    achadas.push(achada(Outra::Entrada(r.id.clone()), r.desc.as_deref().unwrap_or("")));
                }
            }
        }
    }
    achadas
}

/// Fica só o movimento da aplicação: o gasto ou a entrada some, e a linha do extrato dele passa para o movimento.
/// `Outra::Movimento` é com a tela, que sabe acertar o rendimento.
pub fn juntar(d: &mut Dados, x: &Dobrada) {
    let (Outra::Gasto(id) | Outra::Entrada(id)) = &x.outra else { return };
    let linha = d.extrato.iter().position(|l| l.conc.as_ref().is_some_and(|c| c.id == *id));
    d.contas.retain(|c| c.id != *id);
    d.receb.retain(|r| r.id != *id);
    if let Some(i) = linha {
        d.extrato[i].conc = None;
        ligar(d, i, Lado::Aplic, &x.aplic);
    }
}

/// São duas de verdade: não pergunta de novo.
pub fn recusar(d: &mut Dados, x: &Dobrada) {
    if let Some(m) = d.aplic.iter_mut().find(|a| a.id == x.aplic).and_then(|a| a.movs.get_mut(x.mov)) {
        m.extras.insert(RECUSADA.into(), Value::Bool(true));
    }
}

/// De qual aplicação a linha fala: `Ok` sem dúvida; `Err` com as que podem ser (vazio se não há nenhuma).
///
/// # Errors
/// Mais de uma aplicação serve, ou nenhuma.
pub fn aplicacao_da_linha(d: &Dados, l: &LinhaExtrato) -> Result<Id, Vec<Id>> {
    if !eh_aplicacao(&l.desc) || l.banco_id.is_none() {
        return Err(Vec::new());
    }
    let minhas: Vec<&Aplicacao> = d.aplic.iter().filter(|a| a.banco_id == l.banco_id).collect();
    if let [a] = minhas[..] {
        return Ok(a.id.clone());
    }
    let mut pelo_nome = minhas.iter().filter(|a| nomes_combinam(&a.nome, &l.desc));
    if let (Some(a), None) = (pelo_nome.next(), pelo_nome.next()) {
        return Ok(a.id.clone());
    }
    // as que ainda não têm conta nem movimento também podem ser desta
    let livre = |a: &&Aplicacao| a.banco_id.is_none() && a.movs.iter().all(Movimento::rendimento);
    Err(minhas.into_iter().chain(d.aplic.iter().filter(livre)).map(|a| a.id.clone()).collect())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::regras::conciliacao::{candidatos, saldo_real};
    use serde_json::{from_value, json};

    fn dados(movs: &Value) -> Dados {
        Dados {
            bancos: from_value(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 100_000 }])).unwrap(),
            aplic: from_value(json!([{ "id": "a", "nome": "Viagem", "bancoId": "b", "movs": movs }])).unwrap(),
            ..Dados::default()
        }
    }

    fn saldo(d: &Dados) -> i64 {
        let dia = "2026-12-20".parse().unwrap();
        saldo_real(d, &d.bancos[0], dia, dia).0
    }

    #[test]
    fn aplicacao_que_tambem_esta_como_gasto_conta_uma_vez() {
        let mut d = dados(&json!([{ "data": "2026-12-11", "valor": 30_000 }]));
        d.contas = from_value(json!([
            { "id": "c", "desc": "APLICACAO RDB", "valor": 30_000, "venc": "2026-12-10", "paga": true,
              "pagaEm": "2026-12-10", "bancoId": "b" },
            { "id": "x", "desc": "ALUGUEL", "valor": 30_000, "venc": "2026-12-10", "paga": true,
              "pagaEm": "2026-12-10", "bancoId": "b" }
        ]))
        .unwrap();
        d.extrato = from_value(json!([{ "id": "1", "bancoId": "b", "data": "2026-12-10", "desc": "APLICACAO RDB",
            "valor": -30_000, "conc": { "tipo": "conta", "id": "c", "criado": true } }]))
        .unwrap();
        assert_eq!(saldo(&d), 10_000, "saiu em dobro");
        let l = dobradas(&d);
        assert_eq!((l.len(), &l[0].outra), (1, &Outra::Gasto(Id("c".into()))), "o aluguel não é aplicação");
        juntar(&mut d, &l[0]);
        assert_eq!((saldo(&d), d.contas.len()), (40_000, 1));
        assert_eq!(d.extrato[0].conc.as_ref().map(|c| c.tipo.as_str()), Some("aplic"));
        assert_eq!(dobradas(&d), []);
    }

    #[test]
    fn movimento_que_o_extrato_ja_trouxe() {
        let mut d = dados(&json!([
            { "data": "2026-12-10", "valor": 30_000, "linha": "1" },
            { "data": "2026-12-11", "valor": 30_000 }
        ]));
        d.extrato = from_value(json!([{ "id": "1", "bancoId": "b", "data": "2026-12-10", "desc": "APLICACAO RDB",
            "valor": -30_000, "conc": { "tipo": "aplic", "id": "a", "criado": true } }]))
        .unwrap();
        let l = dobradas(&d);
        assert_eq!((l.len(), l[0].mov, &l[0].outra), (1, 1, &Outra::Movimento), "sobra o digitado");
        recusar(&mut d, &l[0]);
        assert_eq!(dobradas(&d), [], "não pergunta de novo");
    }

    #[test]
    fn resgate_que_tambem_esta_como_entrada() {
        let mut d = dados(&json!([
            { "data": "2026-12-01", "valor": 50_000 }, { "data": "2026-12-11", "valor": -20_000 }
        ]));
        d.receb = from_value(json!([{ "id": "r", "desc": "RESGATE RDB", "valor": 20_000, "data": "2026-12-11",
            "recebido": true, "bancoId": "b" }]))
        .unwrap();
        let l = dobradas(&d);
        juntar(&mut d, &l[0]);
        assert_eq!((l.len(), saldo(&d), d.receb.len()), (1, 70_000, 0));
    }

    /// Com duas aplicações no banco e um texto que não diz qual, o app pergunta em vez de lançar um gasto.
    #[test]
    fn sem_saber_qual_oferece_as_duas() {
        let mut d = dados(&json!([]));
        d.aplic.extend(from_value::<Vec<Aplicacao>>(json!([{ "id": "z", "nome": "Casa", "bancoId": "b" }])).unwrap());
        d.extrato = from_value(json!([
            { "id": "1", "bancoId": "b", "data": "2026-12-10", "desc": "APLICACAO RDB", "valor": -30_000 },
            { "id": "2", "bancoId": "b", "data": "2026-12-10", "desc": "Dinheiro reservado Viagem", "valor": -500 }
        ]))
        .unwrap();
        let c = candidatos(&d, 0);
        assert_eq!(c.iter().map(|c| (c.id.as_str(), c.certo)).collect::<Vec<_>>(), [("a", false), ("z", false)]);
        assert_eq!(aplicacao_da_linha(&d, &d.extrato[1]), Ok(Id("a".into())));
    }
}
