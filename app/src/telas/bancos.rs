//! Tela "Bancos" (`renderBancos`, `renderFavs`): contas bancárias com o saldo calculado, o saldo que o banco mostra
//! e o rendimento a lançar, e as contas de quem eu pago (`favs`).

use chrono::{Datelike, NaiveDate};
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Dados, Extras, Favorecido, Fonte, Recebimento, SaldoEm};
use fc_core::id::Id;
use fc_core::regras::conciliacao::saldo_banco;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::comum::{self, com, cor_hex, gravar, imagem, logo_banco, modelo, selo};
use super::contas::ler_data;
use super::entradas::cores;
use crate::estado::{AppEstado, Estado};
use crate::{Amostra, Bc, LinhaBanco, LinhaFav, Principal, Resumo, servicos};

/// Fonte de entrada dos rendimentos lançados por aqui (`ORIGEM_REND`).
pub const ORIGEM_REND: &str = "Rendimentos";
const TIPOS: [&str; 4] = ["Corrente", "Poupança", "Pagamento", "Salário"];

/// `rendLancados`: rendimentos recebidos nesta conta desde o dia do saldo inicial.
#[must_use]
pub fn rend_lancados(d: &Dados, b: &Banco) -> Centavos {
    d.receb
        .iter()
        .filter(|r| {
            r.origem.as_deref() == Some(ORIGEM_REND)
                && r.banco_id.as_ref() == Some(&b.id)
                && r.recebido
                && b.data_saldo.is_none_or(|ds| r.data >= ds)
        })
        .map(|r| r.valor)
        .sum()
}

/// `rendPendente`: o saldo que o banco mostra menos o calculado no mesmo dia (zero sem o saldo do banco).
#[must_use]
pub fn rend_pendente(d: &Dados, b: &Banco) -> Centavos {
    b.saldo_real.as_ref().map_or_default(|s| s.valor - saldo_banco(d, b, Some(s.data)))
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
pub fn lancar_rend(d: &mut Dados, id: &Id, mut novo_id: impl FnMut() -> Id) -> Option<String> {
    let b = d.bancos.iter().find(|b| b.id == *id)?;
    let v = rend_pendente(d, b);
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
        + d.extrato.iter().filter(|l| meu(&l.banco_id)).count();
    (usos > 0).then(|| {
        format!("Esta conta bancária está ligada a {usos} registro(s). Exclua ou altere esses registros antes.")
    })
}

/// `excluirBanco` depois do "sim": as chaves PIX ligadas a ela continuam em Chaves PIX, sem o banco.
pub fn excluir(d: &mut Dados, id: &Id) {
    for p in &mut d.pix {
        if p.extras.get("bancoId").and_then(Value::as_str) == Some(id.as_str()) {
            p.extras.remove("bancoId");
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

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let bc = ui.global::<Bc>();
    if bc.get_dia().is_empty() {
        bc.set_dia(data_br(primeiro_do_mes(e.hoje), "%d/%m/%Y").into());
        bc.set_inicial("0,00".into());
    }
    let total: Centavos = d.bancos.iter().map(|b| saldo_banco(d, b, None)).sum();
    let lancados: Centavos = d.bancos.iter().map(|b| rend_lancados(d, b)).sum();
    let a_lancar: Centavos = d.bancos.iter().map(|b| rend_pendente(d, b).max(Centavos(0))).sum();
    let sem_dia = d.bancos.iter().filter(|b| b.data_saldo.is_none()).count();
    let mut cards = Vec::new();
    if !d.bancos.is_empty() {
        cards.push(Resumo {
            rotulo: "Saldo nas contas".into(),
            valor: total.to_string().into(),
            detalhe: format!("{} conta(s)", d.bancos.len()).into(),
            dinheiro: true,
            ..Resumo::default()
        });
        cards.push(Resumo {
            rotulo: "Rendimentos lançados".into(),
            valor: lancados.to_string().into(),
            detalhe: if a_lancar.0 > 0 { format!("{a_lancar} a lançar") } else { "tudo lançado".into() }.into(),
            dinheiro: true,
            ..Resumo::default()
        });
        if sem_dia > 0 {
            cards.push(Resumo {
                rotulo: "⚠️ Falta o dia do saldo inicial".into(),
                valor: format!("{sem_dia} conta(s)").into(),
                detalhe: "preencha a coluna “No dia”".into(),
                dinheiro: false,
                ..Resumo::default()
            });
        }
    }
    bc.set_cards(modelo(cards));
    bc.set_cores(modelo(cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect()));
    bc.set_linhas(modelo(
        d.bancos
            .iter()
            .map(|b| {
                let (fundo, letra, sigla) = selo(&b.nome, b.cor.as_deref());
                let s = saldo_banco(d, b, None);
                let pend = rend_pendente(d, b);
                LinhaBanco {
                    id: b.id.as_str().into(),
                    nome: b.nome.as_str().into(),
                    selo_fundo: fundo,
                    selo_letra: letra,
                    selo: sigla.into(),
                    logo: imagem(logo_banco(&b.nome)),
                    hex: b.cor.as_deref().unwrap_or("").into(),
                    tipo: b.tipo.as_deref().unwrap_or("—").into(),
                    agconta: agconta(b.agencia.as_deref(), b.conta.as_deref()).unwrap_or_else(|| "—".into()).into(),
                    inicial: b.saldo_inicial.numero().into(),
                    dia: b.data_saldo.map_or_default(|d| data_br(d, "%d/%m/%Y")).into(),
                    calculado: s.to_string().into(),
                    negativo: s.0 < 0,
                    real: b.saldo_real.as_ref().map_or_default(|r| r.valor.numero()).into(),
                    real_em: b
                        .saldo_real
                        .as_ref()
                        .map_or_default(|r| format!("em {}", data_br(r.data, "%d/%m/%Y")))
                        .into(),
                    pend: match (&b.saldo_real, pend.0) {
                        (None, _) => "—".into(),
                        (Some(_), 0) => "✅ em dia".into(),
                        _ => pend.to_string().into(),
                    },
                    pend_sinal: if b.saldo_real.is_none() { 0 } else { i32::from(pend.0 > 0) - i32::from(pend.0 < 0) },
                    lancados: rend_lancados(d, b).to_string().into(),
                }
            })
            .collect(),
    ));
    bc.set_largo_nome(comum::maior_palavra(d.bancos.iter().map(|b| b.nome.as_str())));
    let ags: Vec<String> = d.bancos.iter().filter_map(|b| agconta(b.agencia.as_deref(), b.conta.as_deref())).collect();
    bc.set_largo_agconta(comum::maior_palavra(ags.iter().map(String::as_str)));
    let mut favs: Vec<&Favorecido> = d.favs.iter().collect();
    favs.sort_by_key(|f| f.nome.to_lowercase());
    bc.set_favs(modelo(
        favs.into_iter()
            .map(|f| LinhaFav {
                id: f.id.as_str().into(),
                nome: f.nome.as_str().into(),
                doc: f.doc.as_deref().map_or_else(|| "—".into(), fmt_doc).into(),
                banco: f.banco.as_deref().unwrap_or("—").into(),
                agconta: agconta(f.agencia.as_deref(), f.conta.as_deref())
                    .map_or_else(|| "—".into(), |a| format!("{} · {a}", f.tipo.as_deref().unwrap_or("")))
                    .into(),
            })
            .collect(),
    ));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let bc = ui.global::<Bc>();
    let f = NovoBanco {
        nome: bc.get_nome().into(),
        tipo: TIPOS[usize::try_from(bc.get_tipo()).unwrap_or(0).min(3)].into(),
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
        tipo: TIPOS[usize::try_from(bc.get_f_tipo()).unwrap_or(0).min(3)].into(),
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
    bc.on_mudar(move |id, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let hoje = e.hoje;
        let id = Id(id.to_string());
        match mudar(&mut e.dados, &id, &campo, &texto, hoje) {
            Ok(true) => {
                let nome = e.dados.bancos.iter().find(|b| b.id == id).map_or_default(|b| b.nome.clone());
                servicos::avisar(&ui, &format!("🏦 {nome} atualizado"));
                gravar(&ui, &mut e);
            }
            Ok(false) => mostrar(&ui, &e),
            Err(erro) => {
                servicos::avisar(&ui, &format!("⚠️ {erro}"));
                mostrar(&ui, &e);
            }
        }
    });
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
    let (fraca, est) = (ui.as_weak(), estado.clone());
    bc.on_lancar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if let Some(aviso) = lancar_rend(&mut e.dados, &Id(id.to_string()), crate::acesso::novo_id) {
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
        servicos::confirmar(&ui, "Excluir esta conta bancária?", move || {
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
        servicos::confirmar(&ui, &pergunta, move || {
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
        assert_eq!(rend_pendente(&dados, &dados.bancos[0]), Centavos(0), "sem o saldo do banco");
        assert!(mudar(&mut dados, &b, "real", "1.012,34", hoje).unwrap());
        assert_eq!(rend_pendente(&dados, &dados.bancos[0]), Centavos(1_234));
        let mut n = 0;
        let aviso = lancar_rend(&mut dados, &b, || {
            n += 1;
            Id(format!("n{n}"))
        })
        .unwrap();
        assert_eq!(aviso, "📈 Rendimento de R$\u{a0}12,34 lançado em Nubank");
        assert_eq!(dados.plats[0].nome, ORIGEM_REND, "a fonte Rendimentos é criada");
        assert_eq!(rend_pendente(&dados, &dados.bancos[0]), Centavos(0), "lançado: em dia");
        assert_eq!(rend_lancados(&dados, &dados.bancos[0]), Centavos(1_234));
        assert_eq!(
            impedimento(&dados, &b).unwrap(),
            "Esta conta bancária está ligada a 1 registro(s). Exclua ou altere esses registros antes."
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
}
