//! Tela "Saldos do mês (1º e último dia)" (`renderSaldos`): o saldo que o banco mostra no dia 1 e no último dia de
//! cada conta, cofrinho e investimento; o rendimento é o que sobra depois do que entrou e saiu pelo app.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, add_dias, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Aplicacao, Dados, Extras, SaldoMes};
use fc_core::id::Id;
use fc_core::regras::conciliacao::saldo_banco;
use slint::{ComponentHandle, SharedString};

use super::comum::{gravar, maior_palavra, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{LinhaSaldo, Principal, Resumo, Sd, servicos};

fn reg<'a>(d: &'a Dados, r: &Id, m: AnoMes) -> Option<&'a SaldoMes> {
    d.saldos.iter().find(|x| x.referencia == *r && x.mes == m)
}

/// `iniSaldo`: o saldo do dia 1 digitado; se vazio, o do último dia do mês anterior (`true` = herdado).
fn inicio(d: &Dados, r: &Id, m: AnoMes) -> Option<(Centavos, bool)> {
    if let Some(v) = reg(d, r, m).and_then(|x| x.inicio) {
        return Some((v, false));
    }
    reg(d, r, m.somar(-1)).and_then(|x| x.fim).map(|v| (v, true))
}

fn ultimo_dia(m: AnoMes) -> NaiveDate {
    add_dias(m.somar(1).primeiro_dia(), -1)
}

/// Totais dos cartões.
#[derive(Debug, Default, PartialEq)]
pub struct Totais {
    pub ini: Centavos,
    pub fim: Centavos,
    pub rend: Centavos,
    pub faltam: usize,
}

/// Uma linha da tabela, já calculada.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    pub nome: String,
    pub tipo: String,
    /// 0 banco, 1 cofrinho ou investimento, 2 título de grupo ("Sem banco").
    pub nivel: u8,
    pub inicio: Option<Centavos>,
    pub herdado: Option<Centavos>,
    pub fim: Option<Centavos>,
    pub variacao: Option<Centavos>,
    pub mov: Centavos,
    pub rend: Option<Centavos>,
}

fn item(
    d: &Dados,
    mes: AnoMes,
    tot: &mut Totais,
    (id, nome, tipo, nivel): (&Id, &str, String, u8),
    mov: Centavos,
) -> Item {
    let guardado = reg(d, id, mes);
    let ini = inicio(d, id, mes);
    let fim = guardado.and_then(|x| x.fim);
    if let Some((v, _)) = ini {
        tot.ini += v;
    }
    match fim {
        Some(valor) => tot.fim += valor,
        None => tot.faltam += 1,
    }
    let variacao = ini.zip(fim).map(|((i, _), f)| f - i);
    let rend = variacao.map(|v| v - mov);
    if let Some(x) = rend {
        tot.rend += x;
    }
    Item {
        id: id.clone(),
        nome: nome.to_owned(),
        tipo,
        nivel,
        inicio: guardado.and_then(|x| x.inicio),
        herdado: ini.filter(|(_, h)| *h).map(|(v, _)| v),
        fim,
        variacao,
        mov,
        rend,
    }
}

fn tipo_aplic(a: &Aplicacao) -> String {
    match a.tipo.as_deref() {
        Some("Caixinha") => "Cofrinho".into(),
        Some(t) => t.to_owned(),
        None => String::new(),
    }
}

/// As linhas do mês: cada banco (aberto, ou encerrado com saldo digitado no mês) seguido das suas aplicações; as
/// aplicações sem banco no fim.
#[must_use]
pub fn linhas(d: &Dados, m: AnoMes) -> (Vec<Item>, Totais) {
    let (d1, dn) = (m.primeiro_dia(), ultimo_dia(m));
    let no_mes =
        |a: &Aplicacao| a.movs.iter().filter(|x| x.data >= d1 && x.data <= dn).map(|x| x.valor).sum::<Centavos>();
    let mut t = Totais::default();
    let mut v = Vec::new();
    for b in d.bancos.iter().filter(|b| b.encerrado != Some(true) || reg(d, &b.id, m).is_some()) {
        let mov = saldo_banco(d, b, Some(dn)) - saldo_banco(d, b, Some(add_dias(d1, -1)));
        let tipo = format!("Conta {}", b.tipo.as_deref().unwrap_or("corrente").to_lowercase());
        v.push(item(d, m, &mut t, (&b.id, &b.nome, tipo, 0), mov));
        for a in d.aplic.iter().filter(|a| a.banco_id.as_ref() == Some(&b.id)) {
            v.push(item(d, m, &mut t, (&a.id, &a.nome, tipo_aplic(a), 1), no_mes(a)));
        }
    }
    let soltas: Vec<&Aplicacao> =
        d.aplic.iter().filter(|a| !d.bancos.iter().any(|b| a.banco_id.as_ref() == Some(&b.id))).collect();
    if !soltas.is_empty() {
        v.push(Item {
            id: Id(String::new()),
            nome: "Sem banco".into(),
            tipo: String::new(),
            nivel: 2,
            inicio: None,
            herdado: None,
            fim: None,
            variacao: None,
            mov: Centavos(0),
            rend: None,
        });
        for a in soltas {
            v.push(item(d, m, &mut t, (&a.id, &a.nome, a.tipo.clone().unwrap_or_default(), 1), no_mes(a)));
        }
    }
    (v, t)
}

/// O `change` de um campo de saldo: grava, apaga (campo vazio) ou recusa um texto que não é valor.
/// `Ok(false)` = nada mudou.
///
/// # Errors
/// "Valor inválido." quando o texto não é um valor.
pub fn mudar(
    d: &mut Dados,
    referencia: &Id,
    mes: AnoMes,
    campo: &str,
    texto: &str,
    novo_id: impl FnOnce() -> Id,
) -> Result<bool, String> {
    let texto = texto.trim();
    let valor = if texto.is_empty() { None } else { Some(Centavos::ler(texto).ok_or("Valor inválido.")?) };
    let pos = d.saldos.iter().position(|x| x.referencia == *referencia && x.mes == mes);
    let antes = pos.and_then(|p| if campo == "inicio" { d.saldos[p].inicio } else { d.saldos[p].fim });
    if antes == valor {
        return Ok(false);
    }
    let p = pos.unwrap_or_else(|| {
        d.saldos.push(SaldoMes {
            id: novo_id(),
            referencia: referencia.clone(),
            mes,
            inicio: None,
            fim: None,
            extras: Extras::default(),
        });
        d.saldos.len() - 1
    });
    let reg = &mut d.saldos[p];
    if campo == "inicio" {
        reg.inicio = valor;
    } else {
        reg.fim = valor;
    }
    if reg.inicio.is_none() && reg.fim.is_none() {
        d.saldos.remove(p);
    }
    Ok(true)
}

fn linha(i: &Item) -> LinhaSaldo {
    let numero = |v: Option<Centavos>| v.map_or_else(SharedString::new, |v| v.numero().into());
    let reais = |v: Option<Centavos>| v.map_or_else(|| "—".into(), |v| SharedString::from(v.to_string()));
    LinhaSaldo {
        id: i.id.as_str().into(),
        nome: i.nome.as_str().into(),
        tipo: i.tipo.as_str().into(),
        nivel: i32::from(i.nivel),
        inicio: numero(i.inicio),
        dica: i.herdado.map_or_else(|| "R$".into(), |v| format!("{} (mês anterior)", v.numero()).into()),
        fim: numero(i.fim),
        variacao: reais(i.variacao),
        mov: i.mov.to_string().into(),
        rend: if i.rend == Some(Centavos(0)) { "✅ bate".into() } else { reais(i.rend) },
        sinal: i.rend.map_or(0, |v| i32::from(v.0 > 0) - i32::from(v.0 < 0)),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, m) = (&e.dados, e.mes);
    let sd = ui.global::<Sd>();
    let (itens, t) = linhas(d, m);
    let mut cards = Vec::new();
    if !d.bancos.is_empty() {
        let card = |rotulo: &str, valor: String, detalhe: String, dinheiro: bool| Resumo {
            rotulo: rotulo.into(),
            valor: valor.into(),
            detalhe: detalhe.into(),
            dinheiro,
            ..Resumo::default()
        };
        cards.push(card("Saldo no dia 1", t.ini.to_string(), data_br(m.primeiro_dia(), "%d/%m/%Y"), true));
        cards.push(card("Saldo no último dia", t.fim.to_string(), data_br(ultimo_dia(m), "%d/%m/%Y"), true));
        cards.push(card("Rendimento no mês", t.rend.to_string(), "bancos + cofrinhos + investimentos".into(), true));
        if t.faltam > 0 {
            let falta = format!("{} item(ns)", t.faltam);
            cards.push(card("⚠️ Falta o saldo final", falta, "digite na coluna “Saldo no último dia”".into(), false));
        }
    }
    sd.set_cards(modelo(cards));
    sd.set_largo(maior_palavra(itens.iter().map(|i| i.nome.as_str())));
    sd.set_linhas(modelo(itens.iter().map(linha).collect()));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Sd>().on_mudar(move |id, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let m = e.mes;
        match mudar(&mut e.dados, &Id(id.to_string()), m, &campo, &texto, crate::acesso::novo_id) {
            Ok(true) => gravar(&ui, &mut e),
            Ok(false) => mostrar(&ui, &e),
            Err(msg) => {
                servicos::avisar(&ui, &format!("⚠️ {msg}"));
                ui.global::<Sd>().set_linhas(modelo(Vec::new())); // volta o texto digitado ao valor guardado
                mostrar(&ui, &e);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::{Banco, Movimento};

    fn aplic(id: &str, nome: &str, tipo: &str, banco: Option<&str>, movs: Vec<Movimento>) -> Aplicacao {
        Aplicacao {
            id: Id(id.into()),
            nome: nome.into(),
            tipo: Some(tipo.into()),
            banco_id: banco.map(|b| Id(b.into())),
            meta: None,
            prazo: None,
            movs,
            extras: Extras::default(),
        }
    }

    #[test]
    fn rendimento_herda_o_mes_anterior_e_desconta_o_movimento() {
        let mut d = Dados::default();
        d.bancos.push(Banco {
            id: Id("b".into()),
            nome: "Nubank".into(),
            tipo: Some("Corrente".into()),
            agencia: None,
            conta: None,
            saldo_inicial: Centavos(0),
            data_saldo: None,
            encerrado: None,
            cor: None,
            saldo_extrato: None,
            saldo_real: None,
            extras: Extras::default(),
        });
        let deposito = Movimento {
            data: NaiveDate::from_ymd_opt(2026, 12, 5).expect("data"),
            valor: Centavos(10_000),
            extras: Extras::default(),
        };
        d.aplic.push(aplic("cx", "Caixinha viagem", "Caixinha", Some("b"), vec![deposito]));
        d.aplic.push(aplic("td", "Tesouro", "Tesouro Direto", None, vec![]));
        let (nov, dez, cx) = (AnoMes::new(2026, 11), AnoMes::new(2026, 12), Id("cx".into()));
        let mut seq = 0;
        let mut id = || {
            seq += 1;
            Id(format!("s{seq}"))
        };
        assert_eq!(mudar(&mut d, &cx, dez, "fim", "abc", &mut id), Err("Valor inválido.".into()));
        assert_eq!(mudar(&mut d, &cx, nov, "fim", "1.000,00", &mut id), Ok(true));
        assert_eq!(mudar(&mut d, &cx, dez, "fim", "1.105,50", &mut id), Ok(true));
        let (v, t) = linhas(&d, dez);
        let nomes: Vec<(&str, u8)> = v.iter().map(|i| (i.nome.as_str(), i.nivel)).collect();
        assert_eq!(nomes, [("Nubank", 0), ("Caixinha viagem", 1), ("Sem banco", 2), ("Tesouro", 1)]);
        let c = &v[1];
        assert_eq!((c.tipo.as_str(), c.inicio, c.herdado), ("Cofrinho", None, Some(Centavos(100_000))));
        assert_eq!((c.variacao, c.mov, c.rend), (Some(Centavos(10_550)), Centavos(10_000), Some(Centavos(550))));
        assert_eq!(t, Totais { ini: Centavos(100_000), fim: Centavos(110_550), rend: Centavos(550), faltam: 2 });
        assert_eq!(linha(c).rend, "R$\u{a0}5,50");
        // apagar o campo tira o registro do mês
        assert_eq!(mudar(&mut d, &cx, dez, "fim", " ", &mut id), Ok(true));
        assert_eq!(d.saldos.len(), 1);
        assert_eq!(mudar(&mut d, &cx, dez, "fim", "", &mut id), Ok(false), "nada mudou");
    }
}
