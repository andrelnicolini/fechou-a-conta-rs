//! Tela "Saldos do mês" (`renderSaldos`, refeita): nas contas, se o app bate com o banco; nas aplicações, quanto
//! rendeu. Digita-se um saldo só por mês: o começo vem do fim do mês anterior.
//!
//! Com o mês em andamento, o saldo digitado é o de hoje e fica à parte (`extras.parcial` e `extras.em`): `fim`, que o
//! tablet também usa, é só o do último dia.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES_LONGOS, add_dias, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Dados, Extras, SaldoMes};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::conciliacao::{comeca_no_meio, lancamentos_banco, movido, saldo_esperado, saldo_real};
use serde_json::Value;
use slint::{ComponentHandle, Model, SharedString};

use super::aplic;
use super::comum::{atualizar, gravar, maior_palavra, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{Form, LinhaFim, LinhaSaldo, Principal, Resumo, Sd, servicos};

const INVALIDO: &str = "Escreva o saldo como valor (ex.: 1.234,56).";

fn reg<'a>(d: &'a Dados, r: &Id, m: AnoMes) -> Option<&'a SaldoMes> {
    d.saldos.iter().find(|x| x.referencia == *r && x.mes == m)
}

#[must_use]
pub fn ultimo_dia(m: AnoMes) -> NaiveDate {
    add_dias(m.somar(1).primeiro_dia(), -1)
}

/// O mês ainda não terminou: o saldo digitado é o de um dia no meio dele.
fn em_andamento(m: AnoMes, hoje: NaiveDate) -> bool {
    hoje < ultimo_dia(m)
}

/// Guarda (ou, com `None`, apaga) um saldo; o registro que fica vazio sai. `false` = já era assim.
fn guardar(
    d: &mut Dados,
    referencia: &Id,
    mes: AnoMes,
    novo_id: impl FnOnce() -> Id,
    f: impl FnOnce(&mut SaldoMes),
) -> bool {
    let pos = d.saldos.iter().position(|x| x.referencia == *referencia && x.mes == mes);
    let mut s = pos.map_or_else(
        || SaldoMes {
            id: Id(String::new()),
            referencia: referencia.clone(),
            mes,
            inicio: None,
            fim: None,
            extras: Extras::default(),
        },
        |p| d.saldos[p].clone(),
    );
    let antes = s.clone();
    f(&mut s);
    if s == antes {
        return false;
    }
    let vazio = s.inicio.is_none() && s.fim.is_none() && s.extras.is_empty();
    match pos {
        Some(p) if vazio => drop(d.saldos.remove(p)),
        Some(p) => d.saldos[p] = s,
        None if vazio => return false,
        None => {
            s.id = novo_id();
            d.saldos.push(s);
        }
    }
    true
}

/// Um saldo digitado no próprio dia dele: o que o app já tinha lançado na conta nesse dia (`SaldoMes::do_dia`).
fn do_dia(d: &Dados, id: &Id, dia: NaiveDate, hoje: NaiveDate) -> Option<Centavos> {
    let b = d.bancos.iter().find(|b| b.id == *id && dia == hoje)?;
    Some(movido(d, b, dia, dia, hoje))
}

fn por(s: &mut SaldoMes, chave: &str, v: Option<Value>) {
    match v {
        Some(v) => s.extras.insert(chave.into(), v),
        None => s.extras.remove(chave),
    };
}

fn json(v: Centavos) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}

/// O saldo do último dia do mês.
pub fn guardar_fim(
    d: &mut Dados,
    id: &Id,
    mes: AnoMes,
    v: Option<Centavos>,
    hoje: NaiveDate,
    novo_id: impl FnOnce() -> Id,
) -> bool {
    let do_dia = v.and_then(|_| do_dia(d, id, ultimo_dia(mes), hoje));
    guardar(d, id, mes, novo_id, |s| {
        s.fim = v;
        por(s, "parcial", None);
        por(s, "em", None);
        por(s, "doDia", do_dia.map(json));
    })
}

/// O saldo de um dia no meio do mês. O do último dia, se já houver, fica.
pub fn guardar_parcial(
    d: &mut Dados,
    id: &Id,
    v: Option<Centavos>,
    em: NaiveDate,
    hoje: NaiveDate,
    novo_id: impl FnOnce() -> Id,
) -> bool {
    let (mes, do_dia) = (AnoMes::de(em), v.and_then(|_| do_dia(d, id, em, hoje)));
    guardar(d, id, mes, novo_id, |s| {
        // o último dia do mês em andamento ainda não chegou: esse `fim` veio do tablet
        if em_andamento(mes, hoje) {
            s.fim = None;
        }
        por(s, "parcial", v.map(json));
        por(s, "em", v.map(|_| em.to_string().into()));
        por(s, "doDia", do_dia.map(json));
    })
}

/// Ao abrir o perfil: o "último dia" digitado antes de o mês acabar era o saldo daquele momento. Passa a valer como o
/// de hoje, e o do último dia é pedido quando o mês virar.
pub fn separar_parciais(d: &mut Dados, hoje: NaiveDate) {
    let mes = AnoMes::de(hoje);
    if !em_andamento(mes, hoje) {
        return;
    }
    let digitados: Vec<_> =
        d.saldos.iter().filter(|s| s.mes == mes).filter_map(|s| Some((s.referencia.clone(), s.fim?))).collect();
    for (id, v) in digitados {
        if let Some(a) = d.aplic.iter_mut().find(|a| a.id == id) {
            let _ = aplic::mudar_saldo(a, &v.numero(), hoje);
            guardar_fim(d, &id, mes, None, hoje, crate::acesso::novo_id);
        } else {
            guardar_fim(d, &id, mes, None, hoje, crate::acesso::novo_id);
            guardar_parcial(d, &id, Some(v), hoje, hoje, crate::acesso::novo_id);
        }
    }
}

/// Uma conta ou aplicação no mês, já calculada.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub id: Id,
    pub nome: String,
    pub tipo: String,
    pub inicio: Centavos,
    /// O começo pode ser digitado: não há saldo do fim do mês anterior.
    pub livre: bool,
    /// O começo foi digitado (senão vem do mês anterior ou da conta do app).
    pub digitado: bool,
    pub entrou: Centavos,
    pub saiu: Centavos,
    /// O saldo digitado e o dia dele.
    pub saldo: Option<Centavos>,
    pub em: NaiveDate,
    /// O saldo pelas contas do app no mesmo dia.
    pub no_app: Centavos,
}

impl Item {
    /// Quanto deveria haver, pelo começo e pelos lançamentos.
    #[must_use]
    pub fn deveria(&self) -> Centavos {
        self.inicio + self.entrou - self.saiu
    }

    /// Conta: banco − app. Negativo = faltam saídas no app; positivo = faltam entradas.
    #[must_use]
    pub fn diferenca(&self) -> Option<Centavos> {
        self.saldo.map(|s| s - self.deveria())
    }
}

/// O que é igual em conta e aplicação: como começou, o que mexeu até o dia e o saldo digitado. `movs`: todos os
/// lançamentos; `inicio`: o saldo pelas contas do app antes do dia 1º, para quando não há um digitado.
fn item(
    d: &Dados,
    m: AnoMes,
    hoje: NaiveDate,
    (id, nome, tipo): (&Id, &str, String),
    inicio: Centavos,
    movs: &[(NaiveDate, Centavos)],
) -> Item {
    let guardado = reg(d, id, m);
    let meio = guardado.and_then(SaldoMes::parcial);
    let (saldo, em) = if em_andamento(m, hoje) {
        (meio.map(|p| p.0), meio.map_or(hoje, |p| p.1))
    } else {
        (guardado.and_then(|x| x.fim), ultimo_dia(m))
    };
    let d1 = m.primeiro_dia();
    let soma =
        |f: &dyn Fn(NaiveDate, Centavos) -> bool| movs.iter().filter(|x| f(x.0, x.1)).map(|x| x.1).sum::<Centavos>();
    let anterior = reg(d, id, m.somar(-1)).and_then(|x| x.fim);
    let digitado = guardado.and_then(|x| x.inicio).filter(|_| anterior.is_none());
    Item {
        id: id.clone(),
        nome: nome.to_owned(),
        tipo,
        inicio: anterior.or(digitado).unwrap_or(inicio),
        livre: anterior.is_none(),
        digitado: digitado.is_some(),
        entrou: soma(&|x, v| x >= d1 && x <= em && v.0 > 0),
        saiu: -soma(&|x, v| x >= d1 && x <= em && v.0 < 0),
        saldo,
        em,
        no_app: Centavos::ZERO,
    }
}

fn item_banco(d: &Dados, b: &Banco, m: AnoMes, hoje: NaiveDate) -> Item {
    let tipo = format!("Conta {}", b.tipo.as_deref().unwrap_or("corrente").to_lowercase());
    // já pago ou recebido com data para a frente: o dinheiro já se moveu
    let movs: Vec<_> = lancamentos_banco(d, b).map(|(x, v)| (x.min(hoje), v)).collect();
    let mut i = item(d, m, hoje, (&b.id, &b.nome, tipo), Centavos::ZERO, &movs);
    i.inicio = saldo_esperado(d, b, i.em, hoje) - i.entrou + i.saiu;
    // com o saldo inicial de um dia no meio do mês, é dele que a conta parte
    i.livre = i.livre && !comeca_no_meio(b, m);
    i.no_app = saldo_real(d, b, i.em, hoje);
    // o digitado, já com o que foi pago ou recebido depois dele no mesmo dia
    i.saldo = i.saldo.map(|_| i.no_app);
    i
}

/// As contas do mês (abertas, ou encerradas com saldo digitado nele).
#[must_use]
pub fn contas(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<Item> {
    let bancos = d.bancos.iter().filter(|b| b.encerrado != Some(true) || reg(d, &b.id, m).is_some());
    bancos.map(|b| item_banco(d, b, m, hoje)).collect()
}

/// As aplicações abertas até o dia do saldo. No mês em andamento, o saldo é o do app: mudar aqui é o mesmo que mudar
/// em Cadastros.
#[must_use]
pub fn aplicacoes(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<Item> {
    d.aplic
        .iter()
        .filter(|a| a.abertura().is_none_or(|x| x <= ultimo_dia(m)))
        .map(|a| {
            let movs: Vec<_> = a.movs.iter().filter(|x| !x.rendimento()).map(|x| (x.data, x.valor)).collect();
            let tipo = aplic::rotulo(a.tipo.as_deref().unwrap_or("")).to_owned();
            let inicio = aplic::saldo_em(a, add_dias(m.primeiro_dia(), -1));
            let mut i = item(d, m, hoje, (&a.id, &a.nome, tipo), inicio, &movs);
            i.no_app = aplic::saldo_em(a, i.em);
            if em_andamento(m, hoje) {
                i.saldo = Some(i.no_app);
            }
            i
        })
        .collect()
}

/// O saldo digitado de uma aplicação no último dia do mês: a diferença para o app vira rendimento desse dia. O que já
/// se digitou depois dele não muda: o próximo rendimento desconta.
fn fechar_aplic(d: &mut Dados, id: &Id, mes: AnoMes, v: Centavos) {
    let dia = ultimo_dia(mes);
    let digitados: Vec<NaiveDate> = d
        .saldos
        .iter()
        .filter(|s| s.referencia == *id && s.mes > mes && s.fim.is_some())
        .map(|s| ultimo_dia(s.mes))
        .collect();
    let Some(a) = d.aplic.iter_mut().find(|a| a.id == *id) else { return };
    let dif = v - aplic::saldo_em(a, dia);
    if dif.0 == 0 {
        return;
    }
    let depois = a.movs.iter().filter(|m| m.rendimento()).map(|m| m.data).chain(digitados).filter(|x| *x > dia).min();
    aplic::render(a, dif, dia);
    if let Some(x) = depois {
        aplic::render(a, -dif, x);
    }
}

/// O `change` de um campo: `campo` "inicio" ou "saldo"; vazio apaga. `Ok(false)` = nada mudou.
///
/// # Errors
/// Texto que não é valor, ou saldo negativo numa aplicação.
pub fn mudar(
    d: &mut Dados,
    id: &Id,
    (mes, hoje): (AnoMes, NaiveDate),
    campo: &str,
    texto: &str,
    novo_id: impl FnOnce() -> Id,
) -> Result<bool, String> {
    let texto = texto.trim();
    let valor = if texto.is_empty() { None } else { Some(Centavos::ler(texto).ok_or(INVALIDO)?) };
    if campo == "inicio" {
        return Ok(guardar(d, id, mes, novo_id, |s| s.inicio = valor));
    }
    // já é o que está na tela: o dia em que foi digitado não muda
    if d.bancos.iter().any(|b| b.id == *id && item_banco(d, b, mes, hoje).saldo == valor) {
        return Ok(false);
    }
    let aplicacao = d.aplic.iter_mut().find(|a| a.id == *id);
    if em_andamento(mes, hoje) {
        return match aplicacao {
            Some(a) => aplic::mudar_saldo(a, texto, hoje),
            None => Ok(guardar_parcial(d, id, valor, hoje, hoje, novo_id)),
        };
    }
    if let Some(a) = aplicacao {
        if valor.is_some_and(|v| v.0 < 0) {
            return Err(INVALIDO.into());
        }
        // apagar tira também o rendimento que o saldo apagado tinha criado
        let v = valor.unwrap_or_else(|| {
            let dia = ultimo_dia(mes);
            aplic::saldo_em(a, dia) - aplic::rendeu_em(a, dia)
        });
        fechar_aplic(d, id, mes, v);
    }
    Ok(guardar_fim(d, id, mes, valor, hoje, novo_id))
}

pub fn situacao(i: &Item) -> (String, i32) {
    match i.diferenca() {
        None => ("Digite o saldo do banco".into(), 0),
        Some(Centavos(0)) => ("✅ Bate".into(), 1),
        Some(v @ Centavos(..0)) => (format!("Faltam {} de saídas", -v), -1),
        Some(v) if i.tipo.contains("poupança") => (format!("Faltam {v} de entradas ou rendimento"), -1),
        Some(v) => (format!("Faltam {v} de entradas"), -1),
    }
}

fn linha(i: &Item, conta: bool, fechado: bool) -> LinhaSaldo {
    let (sit, tom) = if conta {
        situacao(i)
    } else {
        let v = i.saldo.unwrap_or(i.no_app) - i.deveria();
        (v.to_string(), i32::from(v.0 > 0) - i32::from(v.0 < 0))
    };
    LinhaSaldo {
        id: i.id.as_str().into(),
        nome: i.nome.as_str().into(),
        tipo: i.tipo.as_str().into(),
        inicio: if i.livre && !i.digitado { SharedString::new() } else { i.inicio.numero().into() },
        inicio_app: i.inicio.numero().into(),
        livre: i.livre && !fechado,
        entrou: i.entrou.to_string().into(),
        saiu: i.saiu.to_string().into(),
        deveria: i.deveria().to_string().into(),
        saldo: i.saldo.map_or_default(Centavos::numero).into(),
        em: i.em.format("%d/%m").to_string().into(),
        fechado,
        sit: if fechado { "—".into() } else { sit.into() },
        tom: if fechado { 0 } else { tom },
    }
}

/// "dezembro de 2026"
fn mes_longo(m: AnoMes) -> String {
    format!("{} de {}", MESES_LONGOS[m.mes as usize - 1], m.ano)
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, m, hoje) = (&e.dados, e.mes, e.hoje);
    let sd = ui.global::<Sd>();
    let (bancos, aplics) = (contas(d, m, hoje), aplicacoes(d, m, hoje));
    let fechado = hoje < m.primeiro_dia();
    let card = |rotulo: &str, valor: String, detalhe: String, dinheiro: bool, tom: i32| Resumo {
        rotulo: rotulo.into(),
        valor: valor.into(),
        detalhe: detalhe.into(),
        dinheiro,
        tom,
    };
    let mut cards = Vec::new();
    if !bancos.is_empty() {
        let batem = bancos.iter().filter(|i| i.diferenca() == Some(Centavos(0))).count();
        let faltam = bancos.iter().filter(|i| i.saldo.is_none()).count();
        let errados = bancos.len() - batem - faltam;
        let detalhe = format!("{errados} não bate(m) · {faltam} sem saldo digitado");
        let tom = if errados > 0 { 2 } else { 0 };
        cards.push(card("Contas que batem", format!("{batem} de {}", bancos.len()), detalhe, false, tom));
    }
    if !aplics.is_empty() {
        let total: Centavos = aplics.iter().map(|i| i.saldo.unwrap_or(i.no_app)).sum();
        let rend: Centavos = aplics.iter().map(|i| i.saldo.unwrap_or(i.no_app) - i.deveria()).sum();
        let detalhe = format!("rendeu {rend} em {}", MESES_LONGOS[m.mes as usize - 1]);
        cards.push(card("Total em aplicações", total.to_string(), detalhe, true, 0));
    }
    sd.set_cards(modelo(cards));
    sd.set_largo(maior_palavra(bancos.iter().chain(&aplics).map(|i| i.nome.as_str())));
    sd.set_titulo_saldo(
        if em_andamento(m, hoje) {
            "No banco hoje".into()
        } else {
            format!("No banco em {}", ultimo_dia(m).format("%d/%m"))
        }
        .into(),
    );
    sd.set_hoje((if em_andamento(m, hoje) { hoje } else { ultimo_dia(m) }).format("%d/%m").to_string().into());
    let linhas = |v: &[Item], conta| v.iter().map(|i| linha(i, conta, fechado)).collect();
    sd.set_contas(atualizar(&sd.get_contas(), linhas(&bancos, true), |l| &l.id));
    sd.set_aplics(atualizar(&sd.get_aplics(), linhas(&aplics, false), |l| &l.id));
}

/// O que falta digitar do fim do mês `m`, para a janela do dia 1º.
fn a_digitar(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<LinhaFim> {
    let ativo = |i: &Item| bancos_ativos(d).any(|b| b.id == i.id);
    contas(d, m, hoje)
        .into_iter()
        .filter(ativo)
        .chain(aplicacoes(d, m, hoje))
        .filter(|i| i.saldo.is_none())
        .map(|i| LinhaFim {
            id: i.id.as_str().into(),
            nome: i.nome.as_str().into(),
            tipo: i.tipo.as_str().into(),
            app: i.no_app.to_string().into(),
            texto: SharedString::new(),
            aplic: d.aplic.iter().any(|a| a.id == i.id),
        })
        .collect()
}

/// Do dia 1º ao dia 5, a janela para digitar os saldos do fim do mês que passou, com o que ainda falta.
pub fn perguntar(ui: &Principal, estado: &Estado) {
    let e = estado.borrow();
    let ligado = e.dados.cfg.extras.get("avSaldos").and_then(Value::as_bool) != Some(false);
    let form = ui.global::<Form>();
    if e.hoje.day() > 5 || !ligado || !form.get_aberto().is_empty() {
        return;
    }
    let m = AnoMes::de(e.hoje).somar(-1);
    let faltam = a_digitar(&e.dados, m, e.hoje);
    if faltam.is_empty() {
        return;
    }
    let sd = ui.global::<Sd>();
    sd.set_fins_mes(mes_longo(m).into());
    sd.set_fins_dia(data_br(ultimo_dia(m), "%d/%m/%Y").into());
    sd.set_fins(modelo(faltam));
    form.set_aberto("saldos".into());
}

/// "Rendeu R$ 12,34 (0,8%)": o saldo que está sendo digitado contra o que o app tinha.
fn rendeu(app: &str, texto: &str) -> String {
    let (Some(app), Some(novo)) = (Centavos::ler(app), Centavos::ler(texto)) else { return String::new() };
    let dif = novo - app;
    #[allow(clippy::cast_precision_loss, reason = "só para mostrar a porcentagem")]
    let pct = if app.0 > 0 {
        format!(" ({:.2}%)", dif.0 as f64 * 100.0 / app.0 as f64).replace('.', ",")
    } else {
        String::new()
    };
    match dif.0 {
        0 => "Não rendeu".into(),
        1.. => format!("📈 Rendeu {dif}{pct}"),
        _ => format!("📉 Perdeu {}{pct}", -dif),
    }
}

/// "Salvar" da janela do dia 1º: grava o que foi digitado; em branco fica para depois. Devolve quantos gravou.
///
/// # Errors
/// Um texto que não é valor (e nada é gravado).
fn guardar_fins(d: &mut Dados, m: AnoMes, hoje: NaiveDate, l: &[LinhaFim]) -> Result<usize, String> {
    let mut copia = d.clone();
    let mut n = 0;
    for x in l.iter().filter(|x| !x.texto.trim().is_empty()) {
        mudar(&mut copia, &Id(x.id.to_string()), (m, hoje), "saldo", &x.texto, crate::acesso::novo_id)
            .map_err(|erro| format!("{}: {erro}", x.nome))?;
        n += 1;
    }
    *d = copia;
    Ok(n)
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let sd = ui.global::<Sd>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    sd.on_mudar(move |id, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let quando = (e.mes, e.hoje);
        match mudar(&mut e.dados, &Id(id.to_string()), quando, &campo, &texto, crate::acesso::novo_id) {
            Ok(true) => gravar(&ui, &mut e),
            Ok(false) => {}
            Err(msg) => servicos::avisar(&ui, &format!("⚠️ {msg}")),
        }
    });
    let fraca = ui.as_weak();
    sd.on_extrato(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        super::extratos::abrir(&ui, &id);
    });
    sd.on_rendeu(|app, texto| rendeu(&app, &texto).into());
    let (fraca, est) = (ui.as_weak(), estado.clone());
    sd.on_salvar_fins(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let linhas: Vec<LinhaFim> = ui.global::<Sd>().get_fins().iter().collect();
        let mut e = est.borrow_mut();
        let hoje = e.hoje;
        let m = AnoMes::de(hoje).somar(-1);
        let rendimentos = |d: &Dados| -> Centavos { d.aplic.iter().map(|a| aplic::rendeu_em(a, ultimo_dia(m))).sum() };
        let antes = rendimentos(&e.dados);
        match guardar_fins(&mut e.dados, m, hoje, &linhas) {
            Ok(n) => {
                let ganho = rendimentos(&e.dados) - antes;
                servicos::fechar_form(&ui);
                if n > 0 {
                    gravar(&ui, &mut e);
                    let faltam = linhas.len() - n;
                    let resto = if faltam > 0 { format!(" · falta(m) {faltam}") } else { String::new() };
                    let render =
                        if ganho.0 == 0 { String::new() } else { format!(" · as aplicações renderam {ganho}") };
                    servicos::avisar(&ui, &format!("📒 {n} saldo(s) guardado(s){render}{resto}"));
                }
            }
            Err(erro) => servicos::erro_form(&ui, &erro),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::{Conta, Recebimento};

    fn dia(s: &str) -> NaiveDate {
        s.parse().expect("data")
    }

    fn banco() -> Banco {
        Banco {
            id: Id("b".into()),
            nome: "Inter".into(),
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
        }
    }

    fn recebido(valor: i64, data: &str) -> Recebimento {
        Recebimento {
            id: Id("r".into()),
            desc: None,
            valor: Centavos(valor),
            data: dia(data),
            recebido: true,
            origem: None,
            banco_id: Some(Id("b".into())),
            cat_id: None,
            obs: None,
            comissao: None,
            produto: None,
            venda: None,
            pct: None,
            extras: Extras::default(),
        }
    }

    fn novo() -> Id {
        crate::acesso::novo_id()
    }

    /// Começou com 652,00, o app tem +369,48 e o banco mostra 682,84.
    #[test]
    fn rendimento_aparece_ao_digitar() {
        assert_eq!(rendeu("R$\u{a0}1.000,00", "1.008,50"), "📈 Rendeu R$\u{a0}8,50 (0,85%)");
        assert_eq!(rendeu("R$\u{a0}1.000,00", "990,00"), "📉 Perdeu R$\u{a0}10,00 (-1,00%)");
        assert_eq!((rendeu("R$ 0,00", "5"), rendeu("R$ 5,00", "")), ("📈 Rendeu R$\u{a0}5,00".into(), String::new()));
    }

    #[test]
    fn conta_que_nao_bate_diz_o_que_falta() {
        let (b, dez, hoje) = (Id("b".into()), AnoMes::new(2026, 12), dia("2026-12-24"));
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        d.receb.push(recebido(50_000, "2026-12-04"));
        let mut luz = Conta::nova(Id("c".into()), "Luz".into(), Centavos(13_052), dia("2026-12-30"));
        (luz.paga, luz.paga_em, luz.banco_id) = (true, Some(dia("2026-12-20")), Some(b.clone()));
        d.contas.push(luz);
        mudar(&mut d, &b, (dez, hoje), "inicio", "652,00", novo).unwrap();
        assert_eq!(situacao(&contas(&d, dez, hoje)[0]).0, "Digite o saldo do banco");
        assert_eq!(mudar(&mut d, &b, (dez, hoje), "saldo", "682,84", novo), Ok(true));
        assert_eq!(mudar(&mut d, &b, (dez, hoje), "saldo", "682,84", novo), Ok(false));
        assert!(mudar(&mut d, &b, (dez, hoje), "saldo", "abc", novo).is_err());
        let i = &contas(&d, dez, hoje)[0];
        assert_eq!(
            (i.entrou, i.saiu),
            (Centavos(50_000), Centavos(13_052)),
            "vale o dia do pagamento, não o vencimento"
        );
        assert_eq!((i.deveria(), situacao(i)), (Centavos(102_148), ("Faltam R$\u{a0}338,64 de saídas".into(), -1)));
        // o do meio do mês não é o do último dia: quando o mês vira, falta digitar
        assert_eq!(d.saldos[0].fim, None);
        let jan = dia("2027-01-01");
        assert_eq!(contas(&d, dez, jan)[0].saldo, None);
        assert_eq!(a_digitar(&d, dez, jan).len(), 1);
        mudar(&mut d, &b, (dez, jan), "saldo", "1.021,48", novo).unwrap();
        assert_eq!(situacao(&contas(&d, dez, jan)[0]).0, "✅ Bate");
        assert_eq!(a_digitar(&d, dez, jan).len(), 0);
        // e janeiro começa com ele
        let i = &contas(&d, AnoMes::new(2027, 1), jan)[0];
        assert_eq!((i.inicio, i.livre), (Centavos(102_148), false));
    }

    /// Digitou o saldo de manhã e pagou uma conta à tarde: a tela, o Dashboard e o Cadastro mostram o mesmo, e bate.
    #[test]
    fn pago_depois_de_digitar_o_saldo_desconta_no_mesmo_dia() {
        for (mes, hoje) in [(AnoMes::new(2026, 12), dia("2026-12-24")), (AnoMes::new(2026, 12), dia("2026-12-31"))] {
            let b = Id("b".into());
            let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
            d.bancos[0].saldo_inicial = Centavos(100_000);
            mudar(&mut d, &b, (mes, hoje), "saldo", "1.000,00", novo).unwrap();
            let mut luz = Conta::nova(Id("c".into()), "Luz".into(), Centavos(20_000), hoje);
            (luz.paga, luz.paga_em, luz.banco_id) = (true, Some(hoje), Some(b.clone()));
            d.contas.push(luz);
            let i = &contas(&d, mes, hoje)[0];
            assert_eq!((i.saldo, situacao(i).0.as_str()), (Some(Centavos(80_000)), "✅ Bate"), "{hoje}");
            assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(80_000));
            // digitar o que já está na tela não muda nada; o do banco de novo, sim
            assert_eq!(mudar(&mut d, &b, (mes, hoje), "saldo", "800,00", novo), Ok(false));
            assert_eq!(mudar(&mut d, &b, (mes, hoje), "saldo", "750,00", novo), Ok(true));
            assert_eq!(situacao(&contas(&d, mes, hoje)[0]).0, "Faltam R$\u{a0}50,00 de saídas");
        }
    }

    #[test]
    fn controle_que_comeca_no_meio_do_mes_parte_do_saldo_inicial() {
        let (dez, hoje) = (AnoMes::new(2026, 12), dia("2026-12-24"));
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        (d.bancos[0].saldo_inicial, d.bancos[0].data_saldo) = (Centavos(50_000), Some(dia("2026-12-10")));
        d.receb.push(recebido(9_999, "2026-12-04"));
        d.receb.push(recebido(1_000, "2026-12-12"));
        let i = &contas(&d, dez, hoje)[0];
        assert_eq!(
            (i.inicio, i.entrou, i.no_app, i.livre),
            (Centavos(50_000), Centavos(1_000), Centavos(51_000), false)
        );
    }

    #[test]
    fn ultimo_dia_digitado_no_meio_do_mes_vira_saldo_de_hoje() {
        let (b, dez) = (Id("b".into()), AnoMes::new(2026, 12));
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        let hoje = dia("2026-12-24");
        guardar_fim(&mut d, &b, AnoMes::new(2026, 11), Some(Centavos(100)), hoje, novo);
        guardar_fim(&mut d, &b, dez, Some(Centavos(68_284)), hoje, novo);
        let final_do_mes = d.clone();
        separar_parciais(&mut d, dia("2026-12-31"));
        assert_eq!(d, final_do_mes, "no último dia já é o final");
        separar_parciais(&mut d, hoje);
        assert_eq!((d.saldos[0].fim, d.saldos[1].fim), (Some(Centavos(100)), None));
        assert_eq!(d.saldos[1].parcial(), Some((Centavos(68_284), dia("2026-12-24"))));
        guardar_parcial(&mut d, &b, None, hoje, hoje, novo);
        assert_eq!(d.saldos.len(), 1, "apagar o campo tira o registro do mês");
    }

    #[test]
    fn saldo_de_aplicacao_vira_rendimento_e_nao_mexe_no_banco() {
        let (a, dez) = (Id("a".into()), AnoMes::new(2026, 12));
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        d.bancos[0].saldo_inicial = Centavos(500_000);
        let f = aplic::NovaAplic {
            nome: "Reserva".into(),
            tipo: "CDB".into(),
            banco_id: Some(Id("b".into())),
            abertura: "10/11/2026".into(),
            inicial: "1.000,00".into(),
            ..Default::default()
        };
        aplic::adicionar(&mut d, &f, dia("2026-12-24"), a.clone()).unwrap();
        aplic::mover(&mut d, &a, "200", "05/12/2026", 1, dia("2026-12-24")).unwrap();
        let jan = dia("2027-01-02");
        let fins =
            |t: &str| [LinhaFim { id: "a".into(), nome: "Reserva".into(), texto: t.into(), ..Default::default() }];
        assert!(guardar_fins(&mut d, dez, jan, &fins("x")).is_err());
        assert_eq!(guardar_fins(&mut d, dez, jan, &fins(" ")), Ok(0), "em branco fica para depois");
        assert_eq!(guardar_fins(&mut d, dez, jan, &fins("1.230,00")), Ok(1));
        let i = &aplicacoes(&d, dez, jan)[0];
        assert_eq!((i.inicio, i.entrou, i.deveria()), (Centavos(100_000), Centavos(20_000), Centavos(120_000)));
        assert_eq!((i.saldo, linha(i, false, false).sit.as_str()), (Some(Centavos(123_000)), "R$\u{a0}30,00"));
        assert_eq!(aplic::saldo(&d.aplic[0]), Centavos(123_000));
        assert_eq!(contas(&d, dez, jan)[0].no_app, Centavos(380_000), "o rendimento não sai da conta");
        // corrigir novembro depois não muda o que foi digitado em dezembro
        mudar(&mut d, &a, (AnoMes::new(2026, 11), jan), "saldo", "1.010,00", novo).unwrap();
        assert_eq!(aplic::saldo_em(&d.aplic[0], dia("2026-11-30")), Centavos(101_000));
        assert_eq!(aplic::saldo(&d.aplic[0]), Centavos(123_000));
        // antes da abertura ela não aparece
        assert_eq!(aplicacoes(&d, AnoMes::new(2026, 10), jan).len(), 0);
    }
}
