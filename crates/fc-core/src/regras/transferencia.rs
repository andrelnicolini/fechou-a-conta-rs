//! Dinheiro que só mudou de uma conta da pessoa para outra: não é gasto nem entrada. Aqui se reconhece o que entrou no
//! app como gasto de um lado e entrada do outro, para não contar duas vezes no mês.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use serde_json::Value;

use super::conciliacao::{dia_pago, em_comum, em_dinheiro, feita_a_mao, palavras};
use crate::data::dias;
use crate::dinheiro::Centavos;
use crate::entidades::{Conciliacao, Dados, Extras, LinhaExtrato};
use crate::id::Id;
use crate::regras::categorizacao::{chave_desc, sem_acento};

/// Uma ponta demora no máximo isto para aparecer na outra conta (TED de sexta cai na segunda).
const DIAS: i64 = 3;
/// A pessoa já disse que este par não é transferência.
const RECUSADA: &str = "naoTransf";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Certeza {
    Certa,
    /// Parece, mas o banco não escreveu de quem é.
    Talvez,
}

fn fala_de_transferencia(desc: &str) -> bool {
    sem_acento(desc)
        .split(|c: char| !c.is_alphanumeric())
        .any(|p| matches!(p, "pix" | "ted" | "doc" | "tef") || p.starts_with("transf"))
}

/// O que o banco já escreveu em transferências entre as contas da pessoa.
pub(super) fn conhecidas(d: &Dados) -> HashSet<String> {
    let ligadas = d.extrato.iter().filter(|l| eh_transferencia(l) && !feita_a_mao(l));
    ligadas.filter(|l| !palavras(&l.desc).is_empty()).map(|l| chave_desc(&l.desc)).collect()
}

fn eh_transferencia(l: &LinhaExtrato) -> bool {
    l.conc.as_ref().is_some_and(|c| c.tipo == "transf")
}

/// O valor é o mesmo e as contas são outras: os textos dizem que é da pessoa para ela mesma? Certa quando o mesmo nome
/// está nas duas pontas (quem mandou é quem recebeu), quando uma cita o banco da outra ou quando já foi assim antes.
pub(super) fn certeza(
    d: &Dados,
    (sai, de): (&str, Option<&Id>),
    (entra, para): (&str, Option<&Id>),
    conhecidas: &HashSet<String>,
) -> Option<Certeza> {
    let unicas = |t: &str| {
        let mut p = palavras(t);
        p.sort();
        p.dedup();
        p
    };
    let (a, b) = (unicas(sai), unicas(entra));
    let (fala_a, fala_b) = (fala_de_transferencia(sai), fala_de_transferencia(entra));
    let cita = |texto: &[String], banco: Option<&Id>| {
        let nome = d.bancos.iter().find(|x| Some(&x.id) == banco).map_or_default(|x| palavras(&x.nome));
        !nome.is_empty() && nome.iter().all(|p| texto.contains(p))
    };
    let (cita_a, cita_b) = (cita(&a, para), cita(&b, de));
    let iguais = a.iter().filter(|x| em_comum(std::slice::from_ref(x), &b)).count();
    let sabida = [sai, entra]
        .iter()
        .any(|t| conhecidas.contains(&chave_desc(t)) || sem_acento(t).contains("mesma titularidade"));
    // uma palavra igual só não basta: "PIX SHOPEE" pode ser uma compra de um lado e uma comissão do outro
    if sabida || (fala_a && cita_a) || (fala_b && cita_b) || (fala_a && fala_b && iguais >= 2) {
        Some(Certeza::Certa)
    } else if cita_a || cita_b || (fala_a && fala_b && (a.is_empty() || b.is_empty() || iguais == 1)) {
        Some(Certeza::Talvez)
    } else {
        None
    }
}

/// Um lado da transferência: o gasto ou a entrada, a linha do extrato ou os dois.
#[derive(Clone, Debug, PartialEq)]
pub struct Ponta {
    pub lancamento: Option<Id>,
    pub linha: Option<Id>,
    pub banco: Id,
    pub dia: NaiveDate,
    pub texto: String,
}

/// Saiu de uma conta e entrou em outra, mas está no app como gasto, entrada ou os dois.
#[derive(Clone, Debug, PartialEq)]
pub struct Repetida {
    pub sai: Ponta,
    pub entra: Ponta,
    pub valor: Centavos,
    pub certeza: Certeza,
}

/// Os gastos e entradas que parecem transferência entre as contas da pessoa. O que só está no extrato, esperando a
/// pessoa confirmar, não conta no mês e fica de fora; comissão nunca é transferência.
#[must_use]
pub fn repetidas(d: &Dados) -> Vec<Repetida> {
    let linhas: HashMap<&Id, &LinhaExtrato> =
        d.extrato.iter().filter_map(|l| Some((&l.conc.as_ref()?.id, l))).collect();
    let ponta = |id: &Id, banco: &Id, dia: NaiveDate, desc: &str| {
        let linha = linhas.get(id);
        let texto = match linha {
            Some(l) if l.desc != desc => format!("{desc} {}", l.desc),
            _ => desc.to_owned(),
        };
        Ponta { lancamento: Some(id.clone()), linha: linha.map(|l| l.id.clone()), banco: banco.clone(), dia, texto }
    };
    let soltas = |sinal: i64| {
        d.extrato
            .iter()
            .filter(move |l| l.conc.is_none() && l.valor.0 * sinal > 0 && !l.extras.contains_key(RECUSADA))
            .filter_map(|l| {
                let texto = l.desc.clone();
                let p = Ponta {
                    lancamento: None,
                    linha: Some(l.id.clone()),
                    banco: l.banco_id.clone()?,
                    dia: l.data,
                    texto,
                };
                Some((l.valor.abs(), p))
            })
    };
    let mut saidas: HashMap<Centavos, Vec<Ponta>> = HashMap::new();
    let gastos = d
        .contas
        .iter()
        .filter(|c| c.paga && c.cartao_id.is_none() && !em_dinheiro(&c.extras))
        // o comprovante guardado iria embora junto
        .filter(|c| c.anexos.as_ref().is_none_or(Vec::is_empty))
        .filter_map(|c| Some((c.valor, ponta(&c.id, c.banco_id.as_ref()?, dia_pago(c), &c.desc))));
    for (v, p) in gastos.chain(soltas(-1)) {
        saidas.entry(v).or_default().push(p);
    }
    let entradas = d
        .receb
        .iter()
        .filter(|r| r.recebido && r.comissao != Some(true) && !em_dinheiro(&r.extras))
        .filter(|r| !r.extras.contains_key(RECUSADA))
        .filter_map(|r| {
            let dia = r.recebido_em().unwrap_or(r.data);
            Some((r.valor, ponta(&r.id, r.banco_id.as_ref()?, dia, r.desc.as_deref().unwrap_or(""))))
        });
    let conhecidas = conhecidas(d);
    let mut achadas = Vec::new();
    for (valor, entra) in entradas.chain(soltas(1)) {
        let Some(possiveis) = saidas.get_mut(&valor) else { continue };
        let melhor = possiveis
            .iter()
            .enumerate()
            .filter(|(_, s)| s.banco != entra.banco && dias(s.dia, entra.dia).abs() <= DIAS)
            .filter(|(_, s)| s.lancamento.is_some() || entra.lancamento.is_some())
            .filter_map(|(i, s)| {
                let c = certeza(d, (&s.texto, Some(&s.banco)), (&entra.texto, Some(&entra.banco)), &conhecidas)?;
                Some((c, dias(s.dia, entra.dia).abs(), i))
            })
            .min();
        if let Some((certeza, _, i)) = melhor {
            achadas.push(Repetida { sai: possiveis.remove(i), entra, valor, certeza });
        }
    }
    achadas
}

/// O gasto e a entrada somem e ficam as duas linhas de extrato, ligadas uma à outra: os saldos não mudam, o mês sim.
pub fn virar_transferencia(d: &mut Dados, r: &Repetida, novo_id: &mut dyn FnMut() -> Id) {
    let mut ids = Vec::new();
    for (p, valor) in [(&r.sai, -r.valor), (&r.entra, r.valor)] {
        if let Some(l) = &p.lancamento {
            d.contas.retain(|c| c.id != *l);
            d.receb.retain(|x| x.id != *l);
        }
        ids.push(p.linha.clone().unwrap_or_else(|| {
            let id = novo_id();
            d.extrato.push(feita_no_app(id.clone(), &p.banco, p.dia, &p.texto, valor));
            id
        }));
    }
    unir(d, &ids[0], &ids[1]);
}

/// Não era transferência: não pergunta de novo.
pub fn recusar(d: &mut Dados, r: &Repetida) {
    let sim = Value::Bool(true);
    if let Some(x) = d.receb.iter_mut().find(|x| Some(&x.id) == r.entra.lancamento.as_ref()) {
        x.extras.insert(RECUSADA.into(), sim);
    } else if let Some(l) = d.extrato.iter_mut().find(|l| Some(&l.id) == r.entra.linha.as_ref()) {
        l.extras.insert(RECUSADA.into(), sim);
    }
}

/// O banco escreveu nesta linha o mesmo que numa transferência já confirmada: a conta da outra ponta.
#[must_use]
pub fn outra_conta(d: &Dados, linha: &LinhaExtrato) -> Option<Id> {
    if palavras(&linha.desc).is_empty() {
        return None;
    }
    let chave = chave_desc(&linha.desc);
    let igual = |l: &&LinhaExtrato| {
        eh_transferencia(l)
            && !feita_a_mao(l)
            && l.banco_id == linha.banco_id
            && (l.valor.0 < 0) == (linha.valor.0 < 0)
            && chave_desc(&l.desc) == chave
    };
    let ultima = d.extrato.iter().filter(igual).max_by_key(|l| l.data)?;
    let par = &ultima.conc.as_ref()?.id;
    d.extrato.iter().find(|l| l.id == *par)?.banco_id.clone()
}

/// Cria em `banco` a outra ponta desta linha. Quando o extrato de lá chegar, a linha do banco toma o lugar dela.
pub fn completar(d: &mut Dados, linha: &Id, banco: &Id, novo: &Id) {
    let Some(l) = d.extrato.iter().find(|l| l.id == *linha) else { return };
    let outra = feita_no_app(novo.clone(), banco, l.data, &l.desc, -l.valor);
    d.extrato.push(outra);
    unir(d, linha, novo);
}

/// Uma linha de extrato escrita no app, sem arquivo do banco.
pub(super) fn feita_no_app(id: Id, banco: &Id, data: NaiveDate, desc: &str, valor: Centavos) -> LinhaExtrato {
    LinhaExtrato {
        id,
        banco_id: Some(banco.clone()),
        data,
        desc: desc.to_owned(),
        valor,
        fitid: None,
        conc: None,
        extras: Extras::from_iter([("manual".to_owned(), Value::Bool(true))]),
    }
}

/// Liga as duas pontas uma à outra.
pub fn unir(d: &mut Dados, a: &Id, b: &Id) {
    for (eu, outra) in [(a, b), (b, a)] {
        if let Some(l) = d.extrato.iter_mut().find(|l| l.id == *eu) {
            l.conc = Some(Conciliacao { tipo: "transf".into(), id: outra.clone(), antes: None, extras: Extras::new() });
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::regras::conciliacao::{auto_conciliar, desligar, saldo_real};
    use serde_json::{from_value, json};

    fn dados(linhas: Value) -> Dados {
        Dados {
            bancos: from_value(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 0 },
                { "id": "n", "nome": "Nubank", "saldoInicial": 0 }]))
            .unwrap(),
            extrato: from_value(linhas).unwrap(),
            ..Dados::default()
        }
    }

    fn com_gasto_e_entrada(gasto: &str, entrada: &str) -> Dados {
        let mut d = dados(json!([]));
        d.contas = from_value(json!([{ "id": "c", "desc": gasto, "valor": 50_000, "venc": "2026-12-10",
            "paga": true, "pagaEm": "2026-12-10", "bancoId": "b" }]))
        .unwrap();
        d.receb = from_value(json!([{ "id": "r", "desc": entrada, "valor": 50_000, "data": "2026-12-11",
            "recebido": true, "bancoId": "n" }]))
        .unwrap();
        d
    }

    #[test]
    fn so_e_certa_quando_o_banco_diz_que_e_a_mesma_pessoa() {
        let c = |sai: &str, entra: &str| repetidas(&com_gasto_e_entrada(sai, entra)).first().map(|r| r.certeza);
        let (certa, talvez) = (Some(Certeza::Certa), Some(Certeza::Talvez));
        assert_eq!(c("PIX ENVIADO JOSE DA SILVA", "Transferência recebida pelo Pix JOSE DA SILVA"), certa);
        assert_eq!(c("Transferência para o Nubank", "PIX RECEBIDO"), certa);
        assert_eq!(c("PIX ENVIADO", "PIX RECEBIDO"), talvez);
        assert_eq!(c("PIX ENVIADO SHOPEE", "PIX RECEBIDO SHOPEE"), talvez);
        assert_eq!(c("PIX ENVIADO MARIA", "PIX RECEBIDO SHOPEE"), None);
        assert_eq!(c("Mercado", "Salário"), None);
    }

    #[test]
    fn a_que_ja_esta_em_dobro_sai_do_mes_e_o_saldo_fica() {
        let mut d = com_gasto_e_entrada("PIX JOSE DA SILVA", "PIX JOSE DA SILVA");
        let hoje: NaiveDate = "2026-12-20".parse().unwrap();
        let saldos = |d: &Dados| [0, 1].map(|i| saldo_real(d, &d.bancos[i], hoje, hoje).0);
        assert_eq!(saldos(&d), [-50_000, 50_000]);
        let r = repetidas(&d);
        let mut n = 0;
        virar_transferencia(&mut d, &r[0], &mut || {
            n += 1;
            Id(format!("t{n}"))
        });
        assert_eq!((d.contas.len(), d.receb.len(), saldos(&d)), (0, 0, [-50_000, 50_000]));
        assert_eq!(repetidas(&d), []);
        // recusada não volta; comissão nunca entra
        let mut d = com_gasto_e_entrada("PIX JOSE DA SILVA", "PIX JOSE DA SILVA");
        recusar(&mut d, &r[0]);
        assert_eq!(repetidas(&d), []);
        let mut d = com_gasto_e_entrada("PIX JOSE DA SILVA", "PIX JOSE DA SILVA");
        d.receb[0].comissao = Some(true);
        assert_eq!(repetidas(&d), []);
    }

    #[test]
    fn a_segunda_ponta_desfaz_o_gasto_da_primeira_e_desligar_devolve() {
        let mut d = dados(json!([
            { "id": "sai", "bancoId": "b", "data": "2026-12-10", "desc": "PIX ENVIADO JOSE DA SILVA", "valor": -50_000,
              "conc": { "tipo": "conta", "id": "c", "criado": true } },
            { "id": "entra", "bancoId": "n", "data": "2026-12-10", "desc": "PIX RECEBIDO JOSE DA SILVA", "valor": 50_000 }
        ]));
        d.contas = com_gasto_e_entrada("PIX ENVIADO JOSE DA SILVA", "").contas;
        let antes = d.clone();
        assert_eq!((auto_conciliar(&mut d), d.contas.len()), (1, 0));
        assert!(d.extrato.iter().all(eh_transferencia));
        // mês que vem, só com o extrato de um lado, a outra conta já é conhecida
        let mut nova = d.extrato[1].clone();
        (nova.id, nova.conc) = (Id("jan".into()), None);
        assert_eq!(outra_conta(&d, &nova), Some(Id("b".into())));
        nova.desc = "PIX RECEBIDO MARIA".into();
        assert_eq!(outra_conta(&d, &nova), None);
        desligar(&mut d, &Id("entra".into()));
        assert_eq!(d, antes, "o gasto volta como estava");
    }
}
