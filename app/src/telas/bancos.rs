//! Tela "Meus bancos" (`renderBancos`): um cartão por conta, com o saldo no mês do topo, o que entrou e saiu e, embaixo,
//! as aplicações, os cartões e as chaves PIX dela. Aqui também ficam as regras do cadastro de contas e fornecedores.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, ChavePix, Dados, Extras, Favorecido, Fonte, Recebimento, SaldoEm};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::cartao::{totais, venc_fatura};
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::conciliacao::saldo_esperado;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::comum::{com, gravar, modelo, selo};
use super::contas::ler_data;
use crate::estado::{AppEstado, Estado};
use crate::{Bc, CardBanco, LinhaDaConta, Principal, Resumo, servicos};

/// Fonte de entrada dos rendimentos lançados por aqui (`ORIGEM_REND`).
pub const ORIGEM_REND: &str = "Rendimentos";
pub const TIPOS: [&str; 5] = ["Corrente", "Poupança", "Pagamento", "Salário", "Vale-refeição"];

/// `rendPendente`: o saldo que o banco mostra menos o que os lançamentos do app explicam no mesmo dia (zero sem o saldo
/// do banco).
#[must_use]
pub fn rend_pendente(d: &Dados, b: &Banco, hoje: NaiveDate) -> Centavos {
    b.saldo_real.as_ref().map_or_default(|s| s.valor - saldo_esperado(d, b, s.data, hoje))
}

fn primeiro_do_mes(hoje: NaiveDate) -> NaiveDate {
    hoje.with_day(1).unwrap_or(hoje)
}

#[derive(Clone, Debug, Default)]
pub struct NovoBanco {
    pub nome: String,
    pub tipo: String,
    pub agencia: String,
    pub conta: String,
    pub inicial: String,
    pub dia: String,
}

/// `aoEnviar("fBanco")`.
///
/// # Errors
/// Nome vazio, saldo ou dia inválidos.
pub fn adicionar(d: &mut Dados, f: &NovoBanco, id: Id) -> Result<(), String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome do banco.".into());
    }
    let inicial = if f.inicial.trim().is_empty() {
        Centavos(0)
    } else {
        Centavos::ler(&f.inicial).ok_or("Escreva o saldo inicial como valor (ex.: 1.234,56).")?
    };
    let dia = ler_data(&f.dia).ok_or("Escreva o dia do saldo no formato dd/mm/aaaa.")?;
    let texto = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    d.bancos.push(Banco {
        id,
        nome: nome.to_owned(),
        tipo: Some(f.tipo.clone()),
        agencia: texto(&f.agencia),
        conta: texto(&f.conta),
        saldo_inicial: inicial,
        data_saldo: Some(dia),
        encerrado: None,
        cor: None,
        saldo_extrato: None,
        saldo_real: None,
        extras: Extras::default(),
    });
    Ok(())
}

/// O `change` da lista: `campo` é "inicial", "dia" ou "real". Devolve se mudou.
///
/// # Errors
/// Valor ou data que não dá para ler.
pub fn mudar(d: &mut Dados, id: &Id, campo: &str, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
    let Some(b) = d.bancos.iter_mut().find(|b| b.id == *id) else { return Ok(false) };
    let t = texto.trim();
    match campo {
        "inicial" => {
            let v = Centavos::ler(t).ok_or("Escreva o saldo inicial como valor (ex.: 1.234,56).")?;
            if v == b.saldo_inicial && b.data_saldo.is_some() {
                return Ok(false);
            }
            b.saldo_inicial = v;
            b.data_saldo.get_or_insert(primeiro_do_mes(hoje));
        }
        "dia" => {
            let dia =
                if t.is_empty() { None } else { Some(ler_data(t).ok_or("Escreva o dia no formato dd/mm/aaaa.")?) };
            if dia == b.data_saldo {
                return Ok(false);
            }
            b.data_saldo = dia;
        }
        _ if t.is_empty() => {
            if b.saldo_real.is_none() {
                return Ok(false);
            }
            b.saldo_real = None;
        }
        _ => {
            let v = Centavos::ler(t).ok_or("Escreva o saldo do banco como valor (ex.: 1.234,56).")?;
            if b.saldo_real.as_ref().is_some_and(|s| s.valor == v && s.data == hoje) {
                return Ok(false);
            }
            b.saldo_real = Some(SaldoEm { data: hoje, valor: v, extras: Extras::default() });
        }
    }
    Ok(true)
}

/// `lancarRend`: a diferença entre o saldo do banco e o calculado vira uma entrada "Rendimentos" recebida.
pub fn lancar_rend(d: &mut Dados, id: &Id, hoje: NaiveDate, mut novo_id: impl FnMut() -> Id) -> Option<String> {
    let b = d.bancos.iter().find(|b| b.id == *id)?;
    let v = rend_pendente(d, b, hoje);
    let data = b.saldo_real.as_ref()?.data;
    if v.0 <= 0 {
        return None;
    }
    let (nome, banco_id) = (b.nome.clone(), b.id.clone());
    if !d.plats.iter().any(|p| p.nome == ORIGEM_REND) {
        d.plats.push(Fonte {
            id: novo_id(),
            nome: ORIGEM_REND.into(),
            cor: Some("#0d9488".into()),
            icone: Some("📈".into()),
            lembrete: None,
            extras: Extras::default(),
        });
    }
    d.receb.push(Recebimento {
        id: novo_id(),
        desc: Some(format!("Rendimento {nome}")),
        valor: v,
        data,
        recebido: true,
        origem: Some(ORIGEM_REND.into()),
        banco_id: Some(banco_id),
        cat_id: None,
        obs: None,
        comissao: None,
        produto: None,
        venda: None,
        pct: None,
        extras: Extras::default(),
    });
    Some(format!("📈 Rendimento de {v} lançado em {nome}"))
}

/// `excluirBanco` antes da confirmação: o motivo para não excluir.
#[must_use]
pub fn impedimento(d: &Dados, id: &Id) -> Option<String> {
    let meu = |b: &Option<Id>| b.as_ref() == Some(id);
    let usos = d.contas.iter().filter(|c| meu(&c.banco_id)).count()
        + d.receb.iter().filter(|r| meu(&r.banco_id)).count()
        + d.aplic.iter().filter(|a| meu(&a.banco_id)).count()
        + d.extrato.iter().filter(|l| meu(&l.banco_id)).count()
        + d.cartoes.iter().filter(|c| meu(&c.banco_id)).count();
    (usos > 0).then(|| {
        format!("Esta conta bancária está ligada a {usos} registro(s): contas, entradas, extrato, aplicações ou cartões. Para não perder o histórico, marque a conta como encerrada em vez de excluir.")
    })
}

/// `excluirBanco` depois do "sim": as chaves PIX ligadas a ela continuam em Chaves PIX, sem o banco.
pub fn excluir(d: &mut Dados, id: &Id) {
    for p in &mut d.pix {
        if p.extras.get("bancoId").and_then(Value::as_str) == Some(id.as_str()) {
            p.extras.remove("bancoId");
        }
    }
    // nada continua apontando para uma conta que não existe
    d.saldos.retain(|s| s.referencia != *id);
    let x = &mut d.cfg.extras;
    if x.get("bancoPadrao").and_then(Value::as_str) == Some(id.as_str()) {
        x.remove("bancoPadrao");
    }
    if let Some(m) = x.get_mut("bancoCat").and_then(Value::as_object_mut) {
        m.retain(|_, b| b.as_str() != Some(id.as_str()));
    }
    for f in x.get_mut("favLanc").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        if f.get("bancoId").and_then(Value::as_str) == Some(id.as_str()) {
            f.remove("bancoId");
        }
    }
    d.bancos.retain(|b| b.id != *id);
}

#[derive(Clone, Debug, Default)]
pub struct NovoFav {
    pub nome: String,
    pub doc: String,
    pub banco: String,
    pub tipo: String,
    pub agencia: String,
    pub conta: String,
}

/// `aoEnviar("fFav")`.
///
/// # Errors
/// Nome vazio ou CPF/CNPJ com a quantidade errada de números.
pub fn adicionar_fav(d: &mut Dados, f: &NovoFav, id: Id) -> Result<String, String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome do favorecido.".into());
    }
    let doc: String = f.doc.chars().filter(char::is_ascii_digit).collect();
    if !doc.is_empty() && doc.len() != 11 && doc.len() != 14 {
        return Err("CPF tem 11 números e CNPJ tem 14.".into());
    }
    let texto = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    d.favs.push(Favorecido {
        id,
        nome: nome.to_owned(),
        doc: Some(doc).filter(|d| !d.is_empty()),
        banco: texto(&f.banco),
        tipo: Some(f.tipo.clone()),
        agencia: texto(&f.agencia),
        conta: texto(&f.conta),
        extras: Extras::default(),
    });
    Ok(format!("👥 {nome} cadastrado"))
}

/// CPF `000.000.000-00` ou CNPJ `00.000.000/0000-00`.
#[must_use]
pub fn fmt_doc(doc: &str) -> String {
    let p = |a: usize, b: usize| &doc[a..b];
    match doc.len() {
        11 => format!("{}.{}.{}-{}", p(0, 3), p(3, 6), p(6, 9), p(9, 11)),
        14 => format!("{}.{}.{}/{}-{}", p(0, 2), p(2, 5), p(5, 8), p(8, 12), p(12, 14)),
        _ => doc.to_owned(),
    }
}

fn agconta(ag: Option<&str>, conta: Option<&str>) -> Option<String> {
    (ag.is_some() || conta.is_some()).then(|| format!("{} / {}", ag.unwrap_or(""), conta.unwrap_or("")))
}

/// O último dia que conta na tela: hoje ou, num mês que já passou, o fim dele.
pub(super) fn ate_quando(m: AnoMes, hoje: NaiveDate) -> NaiveDate {
    super::saldos::ultimo_dia(m).min(hoje)
}

/// Se a chave PIX é desta conta: a chave guarda só o nome do banco, escrito à mão.
fn do_banco(p: &ChavePix, b: &Banco) -> bool {
    let (x, y) = (sem_acento(p.banco.as_deref().unwrap_or("").trim()), sem_acento(&b.nome));
    !x.is_empty() && (x == y || y.starts_with(&format!("{x} ")) || x.starts_with(&format!("{y} ")))
}

/// As linhas de baixo do cartão: aplicações, faturas dos cartões e chaves PIX da conta. `None` = o que não está ligado a
/// conta nenhuma.
fn da_conta(d: &Dados, b: Option<&Banco>, m: AnoMes, hoje: NaiveDate) -> Vec<LinhaDaConta> {
    let e_dela = |id: Option<&Id>| match b {
        Some(b) => id == Some(&b.id),
        None => id.is_none_or(|id| !d.bancos.iter().any(|b| b.id == *id)),
    };
    let ate = ate_quando(m, hoje);
    let aplic = d.aplic.iter().filter(|a| e_dela(a.banco_id.as_ref())).map(|a| LinhaDaConta {
        tela: "aplic".into(),
        texto: format!("📈 {}", a.nome).into(),
        detalhe: SharedString::new(),
        valor: super::aplic::saldo_em(a, ate).to_string().into(),
    });
    let faturas = totais(d);
    let cartoes = d.cartoes.iter().filter(|c| e_dela(c.banco_id.as_ref())).map(|c| LinhaDaConta {
        tela: "cartoes".into(),
        texto: format!("💳 {}", c.nome).into(),
        detalhe: format!("fatura vence {}", data_br(venc_fatura(c, m), "%d/%m/%Y")).into(),
        valor: faturas
            .iter()
            .find(|((id, ym), _)| *id == c.id && *ym == m)
            .map_or(Centavos::ZERO, |x| x.1)
            .to_string()
            .into(),
    });
    let minhas = d.pix.iter().filter(|p| p.dono.as_deref() == Some("minha"));
    let pix =
        minhas.filter(|p| b.map_or_else(|| !d.bancos.iter().any(|b| do_banco(p, b)), |b| do_banco(p, b))).map(|p| {
            LinhaDaConta {
                tela: "pix".into(),
                texto: format!("⚡ {}", p.chave).into(),
                detalhe: p.tipo.as_deref().unwrap_or("").into(),
                valor: SharedString::new(),
            }
        });
    aplic.chain(cartoes).chain(pix).collect()
}

fn cartao(d: &Dados, b: &Banco, m: AnoMes, hoje: NaiveDate) -> CardBanco {
    let (fundo, letra, inicial) = selo(&b.nome, b.cor.as_deref());
    // a mesma conta da tela de extratos: os dois sempre batem
    let (_, linhas, saldo) = super::extratos::do_mes(d, b, m, hoje);
    let soma = |sinal: i64| -> Centavos {
        linhas.iter().filter(|l| l.de.is_some() && l.valor.0 * sinal > 0).map(|l| l.valor).sum()
    };
    let ate = ate_quando(m, hoje);
    let guardado: Centavos =
        d.aplic.iter().filter(|a| a.banco_id.as_ref() == Some(&b.id)).map(|a| super::aplic::saldo_em(a, ate)).sum();
    let pend = rend_pendente(d, b, hoje);
    let sub = [b.tipo.clone(), agconta(b.agencia.as_deref(), b.conta.as_deref())];
    CardBanco {
        id: b.id.as_str().into(),
        nome: b.nome.as_str().into(),
        selo_fundo: fundo,
        selo_letra: letra,
        selo: inicial.into(),
        sub: sub.into_iter().flatten().collect::<Vec<_>>().join(" · ").into(),
        saldo: saldo.to_string().into(),
        negativo: saldo.0 < 0,
        entrou: soma(1).to_string().into(),
        saiu: soma(-1).to_string().into(),
        total: if guardado.0 == 0 { String::new() } else { (saldo + guardado).to_string() }.into(),
        para_confirmar: i32::try_from(linhas.iter().filter(|l| l.de.is_none()).count()).unwrap_or(0),
        rendimento: if pend.0 > 0 { pend.to_string() } else { String::new() }.into(),
        linhas: modelo(da_conta(d, Some(b), m, hoje)),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let bc = ui.global::<Bc>();
    if bc.get_dia().is_empty() {
        bc.set_dia(data_br(primeiro_do_mes(e.hoje), "%d/%m/%Y").into());
        bc.set_inicial("0,00".into());
    }
    let ate = ate_quando(e.mes, e.hoje);
    let contas: Centavos = bancos_ativos(d).map(|b| super::extratos::do_mes(d, b, e.mes, e.hoje).2).sum();
    let guardado: Centavos = d.aplic.iter().map(|a| super::aplic::saldo_em(a, ate)).sum();
    let faturas: Centavos = totais(d).iter().filter(|((_, ym), _)| *ym == e.mes).map(|x| x.1).sum();
    let r = |rotulo: &str, valor: Centavos, detalhe: String| Resumo {
        rotulo: rotulo.into(),
        valor: valor.to_string().into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        ..Resumo::default()
    };
    let em = format!("em {}", data_br(ate, "%d/%m/%Y"));
    bc.set_cards(modelo(vec![
        r("Nas contas", contas, em.clone()),
        r("Em aplicações", guardado, em.clone()),
        r("Contas + aplicações", contas + guardado, em),
        r("Faturas dos cartões", faturas, format!("de {}", e.rotulo_mes())),
    ]));
    bc.set_bancos(modelo(bancos_ativos(d).map(|b| cartao(d, b, e.mes, e.hoje)).collect()));
    bc.set_soltos(modelo(da_conta(d, None, e.mes, e.hoje)));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let bc = ui.global::<Bc>();
    let f = NovoBanco {
        nome: bc.get_nome().into(),
        tipo: TIPOS[usize::try_from(bc.get_tipo()).unwrap_or(0).min(4)].into(),
        agencia: bc.get_agencia().into(),
        conta: bc.get_conta().into(),
        inicial: bc.get_inicial().into(),
        dia: bc.get_dia().into(),
    };
    match adicionar(&mut e.dados, &f, crate::acesso::novo_id()) {
        Ok(()) => {
            for set in [Bc::set_nome, Bc::set_agencia, Bc::set_conta, Bc::set_dia] {
                set(&bc, SharedString::new());
            }
            bc.set_tipo(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, "🏦 Conta bancária adicionada");
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

fn ao_adicionar_fav(ui: &Principal, e: &mut AppEstado) {
    let bc = ui.global::<Bc>();
    let f = NovoFav {
        nome: bc.get_f_nome().into(),
        doc: bc.get_f_doc().into(),
        banco: bc.get_f_banco().into(),
        tipo: TIPOS[usize::try_from(bc.get_f_tipo()).unwrap_or(0).min(4)].into(),
        agencia: bc.get_f_agencia().into(),
        conta: bc.get_f_conta().into(),
    };
    match adicionar_fav(&mut e.dados, &f, crate::acesso::novo_id()) {
        Ok(aviso) => {
            for set in [Bc::set_f_nome, Bc::set_f_doc, Bc::set_f_banco, Bc::set_f_agencia, Bc::set_f_conta] {
                set(&bc, SharedString::new());
            }
            bc.set_f_tipo(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, &aviso);
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let bc = ui.global::<Bc>();
    bc.on_adicionar(com(ui, estado, ao_adicionar));
    bc.on_adicionar_fav(com(ui, estado, ao_adicionar_fav));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    bc.on_cor(move |id, hex| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if let Some(b) = e.dados.bancos.iter_mut().find(|b| b.id.as_str() == id.as_str())
            && crate::tema::hex(&hex).is_some()
        {
            b.cor = Some(hex.to_string());
            gravar(&ui, &mut e);
        }
    });
    let fraca = ui.as_weak();
    bc.on_extrato(move |id| {
        if let Some(ui) = fraca.upgrade() {
            super::extratos::abrir(&ui, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    bc.on_lancar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let hoje = e.hoje;
        if let Some(aviso) = lancar_rend(&mut e.dados, &Id(id.to_string()), hoje, crate::acesso::novo_id) {
            servicos::avisar(&ui, &aviso);
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    bc.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        if let Some(motivo) = impedimento(&est.borrow().dados, &id) {
            servicos::avisar(&ui, &format!("⚠️ {motivo}"));
            return;
        }
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, "Excluir esta conta bancária?", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            excluir(&mut e.dados, &id);
            gravar(&ui, &mut e);
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    bc.on_excluir_fav(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let e = est.borrow();
        let Some(f) = e.dados.favs.iter().find(|f| f.id == id) else { return };
        let n = e.dados.pix.iter().filter(|p| p.fav_id.as_ref() == Some(&id)).count();
        let pergunta =
            if n > 0 { format!("Excluir {} e suas {n} chave(s) PIX?", f.nome) } else { format!("Excluir {}?", f.nome) };
        drop(e);
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.pix.retain(|p| p.fav_id.as_ref() != Some(&id));
            e.dados.favs.retain(|f| f.id != id);
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn banco_saldo_real_e_rendimento() {
        let mut dados = Dados::default();
        let f = NovoBanco {
            nome: "Nubank".into(),
            tipo: "Corrente".into(),
            inicial: "1.000,00".into(),
            dia: "01/12/2026".into(),
            ..NovoBanco::default()
        };
        adicionar(&mut dados, &f, Id("b".into())).unwrap();
        assert!(adicionar(&mut dados, &NovoBanco { dia: "32/12".into(), ..f.clone() }, Id("x".into())).is_err());
        let b = Id("b".into());
        let hoje = d("2026-12-20");
        assert_eq!(rend_pendente(&dados, &dados.bancos[0], hoje), Centavos(0), "sem o saldo do banco");
        assert!(mudar(&mut dados, &b, "real", "1.012,34", hoje).unwrap());
        assert_eq!(rend_pendente(&dados, &dados.bancos[0], hoje), Centavos(1_234));
        let mut n = 0;
        let aviso = lancar_rend(&mut dados, &b, hoje, || {
            n += 1;
            Id(format!("n{n}"))
        })
        .unwrap();
        assert_eq!(aviso, "📈 Rendimento de R$\u{a0}12,34 lançado em Nubank");
        assert_eq!(dados.plats[0].nome, ORIGEM_REND, "a fonte Rendimentos é criada");
        assert_eq!(rend_pendente(&dados, &dados.bancos[0], hoje), Centavos(0), "lançado: em dia");
        assert_eq!(dados.receb.last().unwrap().valor, Centavos(1_234));
        assert_eq!(
            impedimento(&dados, &b).unwrap(),
            "Esta conta bancária está ligada a 1 registro(s): contas, entradas, extrato, aplicações ou cartões. Para não perder o histórico, marque a conta como encerrada em vez de excluir."
        );
        assert!(mudar(&mut dados, &b, "real", "", hoje).unwrap(), "apagar o saldo do banco");
        assert!(mudar(&mut dados, &b, "dia", "abc", hoje).is_err());
        assert!(!mudar(&mut dados, &b, "inicial", "1000", hoje).unwrap(), "mesmo valor");
    }

    #[test]
    fn favorecido_e_documento() {
        let mut dados = Dados::default();
        let f = NovoFav { nome: "João Pintor".into(), doc: "123.456.789-0".into(), ..NovoFav::default() };
        assert_eq!(adicionar_fav(&mut dados, &f, Id("f".into())).unwrap_err(), "CPF tem 11 números e CNPJ tem 14.");
        let f = NovoFav { doc: "123.456.789-09".into(), ..f };
        assert_eq!(adicionar_fav(&mut dados, &f, Id("f".into())).unwrap(), "👥 João Pintor cadastrado");
        assert_eq!(fmt_doc(dados.favs[0].doc.as_deref().unwrap()), "123.456.789-09");
        assert_eq!(fmt_doc("12345678000199"), "12.345.678/0001-99");
    }

    #[test]
    fn cartao_do_banco_junta_tudo_e_segue_o_mes() {
        let d = Dados {
            bancos: serde_json::from_value(serde_json::json!([
                { "id": "b", "nome": "Nubank", "saldoInicial": 100_000, "dataSaldo": "2026-11-01" }
            ]))
            .unwrap(),
            aplic: serde_json::from_value(serde_json::json!([
                { "id": "a", "nome": "Viagem", "bancoId": "b", "movs": [{ "data": "2026-12-05", "valor": 20_000 }] },
                { "id": "s", "nome": "Tesouro", "movs": [] }
            ]))
            .unwrap(),
            pix: serde_json::from_value(serde_json::json!([
                { "id": "p", "dono": "minha", "tipo": "E-mail", "chave": "eu@exemplo.com", "banco": "nubank" }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        let hoje = self::d("2026-12-20");
        let dez = cartao(&d, &d.bancos[0], AnoMes::new(2026, 12), hoje);
        assert_eq!((dez.saldo.as_str(), dez.total.as_str()), ("R$\u{a0}800,00", "R$\u{a0}1.000,00"));
        assert_eq!(da_conta(&d, Some(&d.bancos[0]), AnoMes::new(2026, 12), hoje).len(), 2, "aplicação e chave PIX");
        assert_eq!(da_conta(&d, None, AnoMes::new(2026, 12), hoje).len(), 1, "a aplicação sem conta não some");
        let nov = cartao(&d, &d.bancos[0], AnoMes::new(2026, 11), hoje);
        assert_eq!(
            (nov.saldo.as_str(), nov.total.as_str()),
            ("R$\u{a0}1.000,00", ""),
            "novembro ainda não tinha guardado"
        );
    }
}
