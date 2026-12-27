//! A janela de pagar e de receber, a mesma em todas as telas: quanto, em que dia e de onde saiu (ou onde entrou) o
//! dinheiro. O que muda nos dados está em `fc_core::regras::pagamento`.

use std::cell::RefCell;

use chrono::NaiveDate;
use fc_core::data::{data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::lancamentos::{banco_padrao, economia};
use fc_core::regras::pagamento::{self, Diferenca, Lugar, lugar};
use slint::ComponentHandle;

use super::comum::{self, bancos_para, com, com_desfazer, indice, modelo, opcoes, pegar};
use super::contas::{chave_conta, motivos};
use super::pagas::ler_pago_em;
use crate::estado::{AppEstado, Estado};
use crate::{Pg, Principal, servicos};

/// O que a janela vai pagar ou receber.
#[derive(Clone, Debug)]
pub enum Alvo {
    Conta(Id),
    Varias(Vec<Id>),
    /// Um ⚡ favorito: a conta só passa a existir quando a pessoa confirma.
    Nova(Box<Conta>),
    Entrada(Id),
}

impl Alvo {
    fn conta<'a>(&'a self, d: &'a Dados) -> Option<&'a Conta> {
        match self {
            Self::Conta(id) => d.contas.iter().find(|c| c.id == *id && !c.paga),
            Self::Nova(c) => Some(c),
            Self::Varias(_) | Self::Entrada(_) => None,
        }
    }
}

#[derive(Default)]
struct Aberta {
    alvo: Option<Alvo>,
    /// Os lugares da lista, na ordem; o primeiro é "— escolha —".
    lugares: Vec<Option<Lugar>>,
}

thread_local! {
    static ABERTA: RefCell<Aberta> = RefCell::default();
}

/// O que a lista de lugares mostra e o que cada linha quer dizer. O banco do lançamento entra mesmo encerrado.
#[must_use]
pub fn lugares(d: &Dados, proprio: Option<&Id>, entrada: bool) -> Vec<(String, Option<Lugar>)> {
    let vivo = if entrada { "Dinheiro (não entra em nenhum banco)" } else { "Dinheiro (não sai de nenhum banco)" };
    let mut l = vec![("— escolha —".to_owned(), None)];
    l.extend(bancos_para(d, proprio).into_iter().map(|(id, nome)| (nome, Some(Lugar::Banco(id)))));
    l.push((vivo.into(), Some(Lugar::Dinheiro)));
    l[1..].sort_by_cached_key(|x| sem_acento(&x.0));
    l
}

/// O lugar que já vem escolhido: o do lançamento, o da última vez, o padrão das Configurações ou a única conta aberta.
fn de_sempre(d: &Dados, proprio: Option<Lugar>, ultimo: Option<Lugar>, padrao: Option<Id>) -> Option<Lugar> {
    let serve = |l: &Lugar| match l {
        Lugar::Banco(id) => bancos_ativos(d).any(|b| b.id == *id),
        Lugar::Dinheiro => true,
    };
    let unico = || {
        let mut b = bancos_ativos(d);
        match (b.next(), b.next()) {
            (None, _) => Some(Lugar::Dinheiro),
            (Some(b), None) => Some(Lugar::Banco(b.id.clone())),
            _ => None,
        }
    };
    proprio.filter(serve).or_else(|| ultimo.filter(serve)).or_else(|| padrao.map(Lugar::Banco)).or_else(unico)
}

/// De onde costuma sair o dinheiro desta conta (`None` = não dá para saber).
#[must_use]
pub fn de_onde_sai(d: &Dados, c: &Conta) -> Option<Lugar> {
    let chave = chave_conta(c);
    let ultimo = d
        .contas
        .iter()
        .filter(|x| x.paga && chave_conta(x) == chave)
        .filter_map(|x| Some((x.paga_em.unwrap_or(x.venc), lugar(x.banco_id.as_ref(), &x.extras)?)))
        .max_by_key(|x| x.0);
    let padrao = banco_padrao(&d.cfg, &d.bancos, c.cat_id.as_ref());
    de_sempre(d, lugar(c.banco_id.as_ref(), &c.extras), ultimo.map(|x| x.1), padrao)
}

/// O texto de cima da janela de uma conta.
fn detalhe(c: &Conta, hoje: NaiveDate) -> String {
    let dd = dias(hoje, c.venc);
    let quando = match dd {
        1.. => format!(" (faltam {dd} dia(s))"),
        ..0 => format!(" (venceu há {} dia(s))", -dd),
        0 => " (vence hoje)".into(),
    };
    format!("{} — valor da conta {}, vence {}{quando}.", c.desc, c.valor, comum::dia(c.venc))
}

/// O valor pago é outro: a pergunta (pagou menos) e a explicação da resposta, ou dos juros.
fn diferenca(c: &Conta, pago: Option<Centavos>, resposta: i32) -> (String, String) {
    let falta = pago.map_or(Centavos::ZERO, |v| c.valor - v);
    if falta < Centavos::ZERO {
        return (String::new(), format!("⚠️ Pagando {} a mais (juros ou multa).", -falta));
    }
    if falta == Centavos::ZERO {
        return (String::new(), String::new());
    }
    let nota = match resposta {
        0 => format!("💰 Você economiza {falta} ({}%).", (falta.0 * 100 + c.valor.0 / 2) / c.valor.0.max(1)),
        1 => format!("{falta} continuam em aberto, na conta “{} · resto”, com o mesmo vencimento.", c.desc),
        _ => String::new(),
    };
    (format!("Você pagou {falta} a menos. O que é essa diferença?"), nota)
}

/// O valor pago e o que é a diferença.
fn ler_valor(devido: Centavos, valor: &str, resposta: i32, motivo: &str) -> Result<(Centavos, Diferenca), String> {
    let v = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Escreva o valor pago.")?;
    let motivo = motivo.trim();
    let dif = match resposta {
        _ if v >= devido => Diferenca::FaltaPagar,
        0 if motivo.is_empty() => return Err("Escreva o motivo do desconto.".into()),
        0 => Diferenca::Desconto(motivo.to_owned()),
        1 => Diferenca::FaltaPagar,
        _ => return Err("Diga se foi desconto ou se ainda falta pagar.".into()),
    };
    Ok((v, dif))
}

/// O que a janela mostra ao abrir.
struct Textos {
    titulo: String,
    detalhe: String,
    dia: NaiveDate,
    rotulo_banco: String,
    /// O banco que o lançamento já tem.
    banco: Option<Id>,
    escolhido: Option<Lugar>,
    confirmar: String,
}

fn textos(d: &Dados, alvo: &Alvo, hoje: NaiveDate) -> Option<Textos> {
    Some(match alvo {
        Alvo::Conta(_) | Alvo::Nova(_) => {
            let c = alvo.conta(d)?;
            Textos {
                titulo: "✅ Pagar conta".into(),
                detalhe: detalhe(c, hoje),
                dia: hoje,
                rotulo_banco: "De onde saiu o dinheiro".into(),
                banco: c.banco_id.clone(),
                escolhido: de_onde_sai(d, c),
                confirmar: "✅ Confirmar pagamento".into(),
            }
        }
        Alvo::Varias(ids) => {
            let l: Vec<&Conta> = d.contas.iter().filter(|c| !c.paga && ids.contains(&c.id)).collect();
            let sem = l.iter().filter(|c| c.banco_id.is_none()).count();
            let total: Centavos = l.iter().map(|c| c.valor).sum();
            if l.is_empty() {
                return None;
            }
            Textos {
                titulo: format!("✅ Pagar {} conta(s)", l.len()),
                detalhe: format!("Somam {total}, cada uma pelo valor dela."),
                dia: hoje,
                rotulo_banco: match sem {
                    0 => String::new(),
                    n if n == l.len() => "De onde saiu o dinheiro".into(),
                    n => format!("De onde saiu o dinheiro das que não têm banco ({n})"),
                },
                banco: None,
                escolhido: de_sempre(d, None, None, banco_padrao(&d.cfg, &d.bancos, None)),
                confirmar: "✅ Confirmar pagamento".into(),
            }
        }
        Alvo::Entrada(id) => {
            let r = d.receb.iter().find(|r| r.id == *id && !r.recebido)?;
            let ultima = d
                .receb
                .iter()
                .filter(|x| x.recebido && x.origem == r.origem)
                .filter_map(|x| Some((x.recebido_em().unwrap_or(x.data), lugar(x.banco_id.as_ref(), &x.extras)?)))
                .max_by_key(|x| x.0);
            let nome = r.desc.as_deref().filter(|t| !t.is_empty()).or(r.origem.as_deref()).unwrap_or("Entrada");
            Textos {
                titulo: "✅ Receber".into(),
                detalhe: format!("{nome} — {}, previsto para {}.", r.valor, comum::dia(r.data)),
                // já passou do dia previsto: o mais provável é que tenha caído nele
                dia: r.data.min(hoje),
                rotulo_banco: "Onde o dinheiro entrou".into(),
                banco: r.banco_id.clone(),
                escolhido: de_sempre(
                    d,
                    lugar(r.banco_id.as_ref(), &r.extras),
                    ultima.map(|x| x.1),
                    banco_padrao(&d.cfg, &d.bancos, None),
                ),
                confirmar: "✅ Confirmar".into(),
            }
        }
    })
}

/// Abre a janela.
pub fn abrir(ui: &Principal, e: &AppEstado, alvo: Alvo) {
    let d = &e.dados;
    let Some(t) = textos(d, &alvo, e.hoje) else { return };
    let pg = ui.global::<Pg>();
    let entrada = matches!(alvo, Alvo::Entrada(_));
    let (nomes, lugares): (Vec<String>, Vec<_>) = lugares(d, t.banco.as_ref(), entrada).into_iter().unzip();
    let conta = alvo.conta(d);
    pg.set_titulo(t.titulo.into());
    pg.set_detalhe(t.detalhe.into());
    pg.set_tem_valor(conta.is_some());
    pg.set_valor(conta.map_or_default(|c| c.valor.numero()).into());
    let antes = conta.is_some_and(|c| dias(e.hoje, c.venc) > 0);
    let motivo = || {
        let l = motivos(d);
        l.iter().find(|m| m.to_lowercase().contains("antecipa")).or(l.first()).cloned().unwrap_or_default()
    };
    pg.set_motivo(if antes { motivo() } else { String::new() }.into());
    pg.set_motivos(modelo(std::iter::once("Motivos prontos…".to_owned()).chain(motivos(d)).map(Into::into).collect()));
    pg.set_resposta(-1);
    pg.set_pergunta("".into());
    pg.set_nota("".into());
    pg.set_rotulo_dia(if entrada { "Caiu em" } else { "Pago em" }.into());
    pg.set_dia(data_br(t.dia, "%d/%m/%Y").into());
    pg.set_rotulo_banco(t.rotulo_banco.into());
    pg.set_bancos(opcoes(nomes.into_iter().map(Into::into).collect()));
    pg.set_banco(indice(&lugares, &t.escolhido));
    pg.set_confirmar(t.confirmar.into());
    ABERTA.with(|a| *a.borrow_mut() = Aberta { alvo: Some(alvo), lugares });
    pg.set_visivel(true);
}

/// Fecha sem pagar (também ao sair do perfil).
pub fn fechar(ui: &Principal) {
    ABERTA.with(|a| *a.borrow_mut() = Aberta::default());
    let pg = ui.global::<Pg>();
    pg.set_visivel(false);
    pg.set_detalhe("".into());
    pg.set_valor("".into());
}

/// "✅ Pagar" numa conta em aberto; numa paga, desfaz o pagamento na hora.
pub fn ao_pagar(ui: &Principal, estado: &Estado, id: Id) {
    if estado.borrow().dados.contas.iter().any(|c| c.id == id && !c.paga) {
        abrir(ui, &estado.borrow(), Alvo::Conta(id));
        return;
    }
    com_desfazer(ui, estado, |d, _| {
        let ligada = d.extrato.iter().any(|l| l.conc.as_ref().is_some_and(|c| c.id == id));
        let extrato = if ligada { ", e a linha do extrato ficou sem conta" } else { "" };
        pagamento::desfazer(d, &id).then(|| format!("↩️ Pagamento desfeito: voltou a ficar em aberto{extrato}"))
    });
}

/// "✅ Receber" numa entrada a receber; numa recebida, desfaz na hora.
pub fn ao_receber(ui: &Principal, estado: &Estado, id: Id) {
    if estado.borrow().dados.receb.iter().any(|r| r.id == id && !r.recebido) {
        abrir(ui, &estado.borrow(), Alvo::Entrada(id));
        return;
    }
    com_desfazer(ui, estado, |d, _| pagamento::desfazer_receb(d, &id).then(|| "↩️ Recebimento desfeito".into()));
}

/// As respostas da janela, já conferidas.
struct Resposta {
    valor: Centavos,
    em: NaiveDate,
    de: Lugar,
    dif: Diferenca,
}

fn ler(ui: &Principal, e: &AppEstado, alvo: &Alvo) -> Result<Resposta, String> {
    let pg = ui.global::<Pg>();
    let (valor, dif) = match alvo.conta(&e.dados) {
        Some(c) => ler_valor(c.valor, &pg.get_valor(), pg.get_resposta(), &pg.get_motivo())?,
        None => (Centavos::ZERO, Diferenca::FaltaPagar),
    };
    let em = ler_pago_em(&pg.get_dia(), e.hoje)?;
    let de = match ABERTA.with(|a| pegar(&a.borrow().lugares, pg.get_banco())) {
        Some(l) => l,
        // todas já têm banco: o lugar não é usado
        None if pg.get_rotulo_banco().is_empty() => Lugar::Dinheiro,
        None if matches!(alvo, Alvo::Entrada(_)) => return Err("Escolha onde o dinheiro entrou.".into()),
        None => return Err("Escolha de onde saiu o dinheiro.".into()),
    };
    Ok(Resposta { valor, em, de, dif })
}

/// Paga ou recebe; devolve o aviso (`None` = não havia o que fazer).
fn aplicar(d: &mut Dados, alvo: Alvo, r: Resposta, novo_id: impl FnOnce() -> Id) -> Option<String> {
    let id = match alvo {
        Alvo::Varias(ids) => {
            let (n, soma) = pagamento::pagar_varias(d, &ids, r.em, &r.de);
            return (n > 0).then(|| format!("✅ {n} conta(s) paga(s) · {soma}"));
        }
        Alvo::Entrada(id) => {
            return pagamento::receber(d, &id, r.em, &r.de).then(|| "✅ Entrada recebida".into());
        }
        Alvo::Conta(id) => id,
        Alvo::Nova(c) => {
            let id = c.id.clone();
            d.contas.push(*c);
            id
        }
    };
    let n = d.contas.len();
    if !pagamento::pagar(d, &id, (r.valor, r.em), &r.de, r.dif, novo_id) {
        return None;
    }
    let c = d.contas.iter().find(|c| c.id == id)?;
    let mais = match d.contas.get(n) {
        Some(resto) => format!(" · faltam {}, em “{}”", resto.valor, resto.desc),
        None if economia(c).0 > 0 => format!(" · economizou {}", economia(c)),
        None => String::new(),
    };
    Some(format!("✅ {} paga{mais}", c.desc))
}

fn confirmar(ui: &Principal, estado: &Estado) {
    let Some(alvo) = ABERTA.with(|a| a.borrow().alvo.clone()) else { return };
    let r = ler(ui, &estado.borrow(), &alvo);
    match r {
        Err(erro) => servicos::erro_form(ui, &erro),
        Ok(r) => {
            fechar(ui);
            let som = if matches!(alvo, Alvo::Entrada(_)) { servicos::Som::Recebido } else { servicos::Som::Pago };
            if com_desfazer(ui, estado, |d, _| aplicar(d, alvo, r, crate::acesso::novo_id)) {
                servicos::tocar(&estado.borrow().dados, som);
            }
        }
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pg = ui.global::<Pg>();
    pg.on_mudou(com(ui, estado, |ui, e| {
        let pg = ui.global::<Pg>();
        let Some(alvo) = ABERTA.with(|a| a.borrow().alvo.clone()) else { return };
        if let Some(c) = alvo.conta(&e.dados) {
            let (pergunta, nota) = diferenca(c, Centavos::ler(&pg.get_valor()), pg.get_resposta());
            pg.set_pergunta(pergunta.into());
            pg.set_nota(nota.into());
        }
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pg.on_ok(move || {
        if let Some(ui) = fraca.upgrade() {
            confirmar(&ui, &est);
        }
    });
    pg.on_cancelar(com(ui, estado, |ui, e| {
        fechar(ui);
        // a caixinha "Paga" de Notas volta ao que estava
        crate::mostrar(ui, e);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(s: &str) -> Id {
        Id(s.into())
    }

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn banco(id: &str) -> Lugar {
        Lugar::Banco(Id(id.into()))
    }

    fn dados(bancos: &serde_json::Value) -> Dados {
        let c = Conta::nova(id("c"), "Luz".into(), Centavos(20_000), d("2026-12-20"));
        Dados { contas: vec![c], bancos: serde_json::from_value(bancos.clone()).unwrap(), ..Dados::default() }
    }

    #[test]
    fn ja_vem_escolhido_de_onde_costuma_sair() {
        let mut dd = dados(&json!([]));
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), Some(Lugar::Dinheiro), "sem conta bancária nenhuma");
        dd = dados(&json!([{ "id": "n", "nome": "Nubank" }]));
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), Some(banco("n")), "a única que existe");
        dd = dados(&json!([
            { "id": "n", "nome": "Nubank" }, { "id": "i", "nome": "Itaú" },
            { "id": "v", "nome": "Velha", "encerrado": true }
        ]));
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), None, "duas contas: pergunta");
        let mut antes = Conta::nova(id("p"), "Luz".into(), Centavos(1), d("2026-11-20"));
        (antes.paga, antes.banco_id) = (true, Some(id("i")));
        dd.contas.push(antes);
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), Some(banco("i")), "a da última vez");
        dd.contas[1].banco_id = Some(id("v"));
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), None, "a da última vez já foi encerrada");
        dd.contas[0].banco_id = Some(id("n"));
        assert_eq!(de_onde_sai(&dd, &dd.contas[0]), Some(banco("n")), "a da própria conta");
        let nomes: Vec<String> = lugares(&dd, Some(&id("v")), false).into_iter().map(|x| x.0).collect();
        assert_eq!(nomes, ["— escolha —", "Dinheiro (não sai de nenhum banco)", "Itaú", "Nubank", "Velha (encerrada)"]);
        assert_eq!(lugares(&dd, None, false).len(), 4, "a encerrada só aparece para quem é dela");
    }

    #[test]
    fn pagou_menos_precisa_dizer_o_que_e() {
        let v = Centavos(20_000);
        assert!(ler_valor(v, "", -1, "").is_err() && ler_valor(v, "0", -1, "").is_err());
        assert_eq!(ler_valor(v, "200", -1, ""), Ok((v, Diferenca::FaltaPagar)), "valor certo: nada a dizer");
        assert!(ler_valor(v, "150", -1, "x").unwrap_err().starts_with("Diga se"));
        assert!(ler_valor(v, "150", 0, " ").unwrap_err().starts_with("Escreva o motivo"));
        assert_eq!(ler_valor(v, "150", 0, " À vista "), Ok((Centavos(15_000), Diferenca::Desconto("À vista".into()))));
        let c = Conta::nova(id("c"), "Luz".into(), v, d("2026-12-20"));
        assert_eq!(diferenca(&c, Some(v), -1), (String::new(), String::new()));
        assert!(diferenca(&c, Some(Centavos(19_000)), 0).1.contains("(5%)"));
        assert!(diferenca(&c, Some(Centavos(15_000)), 1).1.contains("“Luz · resto”"));
        assert!(diferenca(&c, Some(Centavos(21_000)), -1).1.contains("a mais"));
    }

    #[test]
    fn avisos_e_favorito_so_entra_ao_confirmar() {
        let hoje = d("2026-12-15");
        let mut dd = dados(&json!([{ "id": "n", "nome": "Nubank" }]));
        let r = |valor, dif| Resposta { valor: Centavos(valor), em: hoje, de: banco("n"), dif };
        let aviso = aplicar(&mut dd, Alvo::Conta(id("c")), r(15_000, Diferenca::FaltaPagar), || id("r")).unwrap();
        assert_eq!(aviso.replace('\u{a0}', " "), "✅ Luz paga · faltam R$ 50,00, em “Luz · resto”");
        let aviso = aplicar(&mut dd, Alvo::Conta(id("r")), r(4_000, Diferenca::Desconto("x".into())), || id("z"));
        assert_eq!(aviso.unwrap().replace('\u{a0}', " "), "✅ Luz · resto paga · economizou R$ 10,00");
        let novo = Alvo::Nova(Box::new(Conta::nova(id("f"), "Padaria".into(), Centavos(1_000), hoje)));
        assert!(textos(&dd, &novo, hoje).unwrap().detalhe.contains("vence hoje"));
        assert_eq!(dd.contas.len(), 2, "abrir a janela não cria a conta");
        assert_eq!(aplicar(&mut dd, novo, r(1_000, Diferenca::FaltaPagar), || id("z")).unwrap(), "✅ Padaria paga");
        assert_eq!((dd.contas.len(), dd.contas[2].banco_id.clone()), (3, Some(id("n"))));
        assert!(textos(&dd, &Alvo::Varias(vec![id("c"), id("r")]), hoje).is_none(), "já estão pagas");
    }
}
