//! Regras de `conciliacao`: extrato × contas e entradas.

use crate::data::{data_br, dias};
use crate::dinheiro::Centavos;
use crate::entidades::{Banco, Conciliacao, Dados, EstadoAnterior};
use crate::id::Id;
use chrono::NaiveDate;
use serde::Serialize;

/// `ehSaldo`: linha de saldo do extrato ("SALDO DO DIA", "S A L D O"), que não é lançamento.
#[must_use]
pub fn eh_saldo(desc: &str) -> bool {
    let t = desc.trim_start();
    ["saldo", "s a l d o"].iter().any(|p| {
        t.get(..p.len()).is_some_and(|ini| ini.eq_ignore_ascii_case(p))
            && t[p.len()..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    })
}

/// Lado do lançamento: conta a pagar (saída) ou entrada.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lado {
    Conta,
    Receb,
}

impl Lado {
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::Conta => "conta",
            Self::Receb => "receb",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Candidato {
    pub tipo: Lado,
    pub id: Id,
    /// "10/12/2026 · Aluguel".
    pub rot: String,
}

fn fmt_data(d: &Dados) -> &str {
    d.cfg.extras.get("fmtData").and_then(serde_json::Value::as_str).unwrap_or("num")
}

fn usados(d: &Dados) -> Vec<&Id> {
    d.extrato.iter().filter_map(|x| x.conc.as_ref().map(|c| &c.id)).collect()
}

/// `candidatos`: contas (saída) ou entradas (entrada) ainda não ligadas, com o mesmo valor e a até `cfg.janela`
/// dias; a mais perto primeiro.
#[must_use]
pub fn candidatos(d: &Dados, linha: usize) -> Vec<Candidato> {
    let l = &d.extrato[linha];
    let usados = usados(d);
    let janela = i64::from(d.cfg.janela);
    let alvo = l.valor.abs();
    let mut lista: Vec<(i64, Candidato)> = if l.valor < Centavos::ZERO {
        d.contas
            .iter()
            .filter(|i| !usados.contains(&&i.id) && i.valor == alvo)
            .map(|i| (dias(i.venc, l.data).abs(), i.venc, i.id.clone(), i.desc.clone(), Lado::Conta))
            .filter(|x| x.0 <= janela)
            .map(|(dd, data, id, desc, tipo)| {
                (dd, Candidato { tipo, id, rot: format!("{} · {desc}", data_br(data, fmt_data(d))) })
            })
            .collect()
    } else {
        d.receb
            .iter()
            .filter(|i| !usados.contains(&&i.id) && i.valor == alvo)
            .filter(|i| dias(i.data, l.data).abs() <= janela)
            .map(|i| {
                let desc = i.desc.clone().filter(|s| !s.is_empty()).or_else(|| i.origem.clone()).unwrap_or_default();
                (
                    dias(i.data, l.data).abs(),
                    Candidato {
                        tipo: Lado::Receb,
                        id: i.id.clone(),
                        rot: format!("{} · {desc}", data_br(i.data, fmt_data(d))),
                    },
                )
            })
            .collect()
    };
    lista.sort_by_key(|x| x.0);
    lista.into_iter().map(|x| x.1).collect()
}

/// `ligar`: liga a linha do extrato à conta/entrada, guardando como ela estava para poder desfazer.
pub fn ligar(d: &mut Dados, linha: usize, tipo: Lado, alvo: &Id) {
    let (banco, data) = (d.extrato[linha].banco_id.clone(), d.extrato[linha].data);
    let marcar = d.cfg.pagar_ao_conciliar;
    let antes = match tipo {
        Lado::Conta => d.contas.iter_mut().find(|i| i.id == *alvo).map(|i| {
            let antes =
                EstadoAnterior { ok: i.paga, banco_id: i.banco_id.clone(), extras: crate::entidades::Extras::new() };
            if marcar && !i.paga {
                i.paga = true;
                i.paga_em = Some(data);
            }
            i.banco_id.clone_from(&banco);
            antes
        }),
        Lado::Receb => d.receb.iter_mut().find(|i| i.id == *alvo).map(|i| {
            let antes = EstadoAnterior {
                ok: i.recebido,
                banco_id: i.banco_id.clone(),
                extras: crate::entidades::Extras::new(),
            };
            if marcar {
                i.recebido = true;
            }
            i.banco_id.clone_from(&banco);
            antes
        }),
    };
    d.extrato[linha].conc = Some(Conciliacao {
        tipo: tipo.nome().to_owned(),
        id: alvo.clone(),
        antes,
        extras: crate::entidades::Extras::new(),
    });
}

/// `autoConciliar`: liga sozinho só quando não há dúvida (um único par, que não serve a outra linha pendente).
pub fn auto_conciliar(d: &mut Dados) -> usize {
    let pend: Vec<usize> = (0..d.extrato.len()).filter(|i| d.extrato[*i].conc.is_none()).collect();
    let cands: Vec<Vec<Candidato>> = pend.iter().map(|i| candidatos(d, *i)).collect();
    let mut n = 0;
    for (k, &l) in pend.iter().enumerate() {
        let c = &cands[k];
        if c.len() != 1 || d.extrato[l].conc.is_some() {
            continue;
        }
        let alvo = &c[0];
        let disputado = pend
            .iter()
            .enumerate()
            .any(|(j, &o)| o != l && d.extrato[o].conc.is_none() && cands[j].iter().any(|x| x.id == alvo.id));
        if disputado || d.extrato.iter().any(|o| o.conc.as_ref().is_some_and(|x| x.id == alvo.id)) {
            continue;
        }
        let (tipo, id) = (alvo.tipo, alvo.id.clone());
        ligar(d, l, tipo, &id);
        n += 1;
    }
    n
}

/// `saldoBanco`: saldo inicial + recebidos − pagas − aplicações até `ate`, sem o que é anterior a `data_saldo`
/// (já está dentro do saldo inicial).
#[must_use]
pub fn saldo_banco(d: &Dados, b: &Banco, ate: Option<NaiveDate>) -> Centavos {
    let ok = |x: NaiveDate| ate.is_none_or(|a| x <= a) && b.data_saldo.is_none_or(|ds| x >= ds);
    let meu = |id: &Option<Id>| id.as_ref() == Some(&b.id);
    let recebidos: Centavos =
        d.receb.iter().filter(|r| r.recebido && meu(&r.banco_id) && ok(r.data)).map(|r| r.valor).sum();
    let pagas: Centavos = d.contas.iter().filter(|c| c.paga && meu(&c.banco_id) && ok(c.venc)).map(|c| c.valor).sum();
    let aplicado: Centavos = d
        .aplic
        .iter()
        .filter(|a| meu(&a.banco_id))
        .flat_map(|a| a.movs.iter())
        .filter(|m| ok(m.data))
        .map(|m| m.valor)
        .sum();
    b.saldo_inicial + recebidos - pagas - aplicado
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn saldo_igual_ao_original() {
        let g: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../fixtures/golden/funcoes/ehSaldo/soltos.json")).unwrap();
        for (d, v) in g {
            assert_eq!(eh_saldo(&d), v.as_bool().unwrap(), "{d:?}");
        }
        assert!(!eh_saldo("Saldos e rendimentos"));
        assert!(eh_saldo("saldo"));
        assert!(!eh_saldo("sál"));
    }
}
