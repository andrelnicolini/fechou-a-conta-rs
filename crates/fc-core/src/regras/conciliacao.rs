//! Regras de `conciliacao`: extrato × contas e entradas.

use std::collections::{HashMap, HashSet};

use crate::data::{AnoMes, add_dias, data_br, dias};
use crate::dinheiro::Centavos;
use crate::entidades::{
    Aplicacao, Banco, Conciliacao, Conta, Dados, EstadoAnterior, Extras, LinhaExtrato, Movimento, Recebimento,
};
use crate::id::Id;
use crate::regras::categorizacao::{chave_desc, eh_aporte, sem_acento};
use crate::regras::pagamento::{Diferenca, Lugar, guardar_lugar, pagar};
use crate::regras::transferencia::{self, Certeza};
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Value, from_value, json};

/// `ehSaldo`: linha de saldo do extrato ("SALDO DO DIA", "S A L D O"), que não é lançamento.
#[must_use]
pub fn eh_saldo(desc: &str) -> bool {
    let t = desc.trim_start();
    ["saldo", "s a l d o"].iter().any(|p| {
        t.get(..p.len()).is_some_and(|ini| ini.eq_ignore_ascii_case(p))
            && t[p.len()..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    })
}

/// O que a linha do extrato pode ser no app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lado {
    Conta,
    Receb,
    /// Aporte ou resgate de uma aplicação (`id` é o da aplicação; o movimento guarda a linha em `extras.linha`).
    Aplic,
    /// Dinheiro que só mudou de conta: a outra ponta é a linha `id`, no extrato da outra conta.
    Transf,
    /// O dinheiro das comissões já lançadas caindo na conta: mexe no saldo e não conta de novo no mês (`id` é a própria
    /// linha).
    Saque,
}

impl Lado {
    #[must_use]
    pub fn nome(self) -> &'static str {
        match self {
            Self::Conta => "conta",
            Self::Receb => "receb",
            Self::Aplic => "aplic",
            Self::Transf => "transf",
            Self::Saque => "saque",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Candidato {
    pub tipo: Lado,
    pub id: Id,
    /// "10/12/2026 · Aluguel".
    pub rot: String,
    /// Mesmo valor e o nome combina: pode ligar sem perguntar.
    #[serde(skip)]
    pub certo: bool,
    /// O valor é o mesmo, ao centavo.
    #[serde(skip)]
    pub igual: bool,
    #[serde(skip)]
    distancia: i64,
}

fn fmt_data(d: &Dados) -> &str {
    d.cfg.extras.get("fmtData").and_then(serde_json::Value::as_str).unwrap_or("num")
}

/// O que os bancos escrevem em qualquer lançamento e, por isso, não diz de quem é.
const COMUNS: [&str; 62] = [
    "pix",
    "ted",
    "doc",
    "tef",
    "enviado",
    "enviada",
    "recebido",
    "recebida",
    "transferencia",
    "transf",
    "pagamento",
    "pagto",
    "pgto",
    "pag",
    "compra",
    "debito",
    "deb",
    "credito",
    "cred",
    "cartao",
    "conta",
    "contas",
    "boleto",
    "titulo",
    "cobranca",
    "automatico",
    "aut",
    "banco",
    "loja",
    "ltda",
    "eireli",
    "mei",
    "para",
    "por",
    "com",
    "dos",
    "das",
    "del",
    "sao",
    "santa",
    "santo",
    "via",
    "the",
    "jan",
    "fev",
    "mar",
    "abr",
    "mai",
    "jun",
    "jul",
    "ago",
    "set",
    "out",
    "nov",
    "dez",
    "dezembro",
    "janeiro",
    "bra",
    "brasil",
    "valor",
    "mes",
    "resto",
];

pub(super) fn palavras(t: &str) -> Vec<String> {
    sem_acento(t)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| p.chars().count() >= 3 && p.chars().any(char::is_alphabetic) && !COMUNS.contains(p))
        .map(ToOwned::to_owned)
        .collect()
}

/// Alguma palavra é a mesma; o banco corta as compridas ("SUPERMERC"), então o começo basta.
pub(super) fn em_comum(a: &[String], b: &[String]) -> bool {
    let igual = |x: &String, y: &String| {
        x == y || (x.len().min(y.len()) >= 4 && (x.starts_with(y.as_str()) || y.starts_with(x.as_str())))
    };
    a.iter().any(|x| b.iter().any(|y| igual(x, y)))
}

#[must_use]
pub fn nomes_combinam(a: &str, b: &str) -> bool {
    em_comum(&palavras(a), &palavras(b))
}

/// Um lançamento do app que ainda não está ligado a nenhuma linha do extrato.
struct Solto<'a> {
    tipo: Lado,
    id: &'a Id,
    saida: bool,
    valor: Centavos,
    /// O dia que aparece na lista e, quando é outro, o do pagamento.
    dias: [NaiveDate; 2],
    nome: String,
    palavras: Vec<String>,
    /// Já foi pago por outro lugar: só liga se a pessoa mandar.
    de: Option<&'a Id>,
    em_dinheiro: bool,
    /// Em aberto e com valor livre: pode ser esta conta com desconto ou juros.
    flexivel: bool,
}

/// Procura os pares das linhas do extrato. Monta uma vez só o que está solto no app: com anos de lançamentos, montar de
/// novo a cada linha travava a tela.
pub struct Procura<'a> {
    d: &'a Dados,
    soltos: Vec<Solto<'a>>,
    /// (o que o banco escreveu, o nome no app) das ligações já feitas: mês que vem não precisa perguntar de novo.
    aprendido: HashSet<(String, String)>,
    /// O que o banco escreve nas transferências entre as contas da pessoa.
    transferencias: HashSet<String>,
    /// O que o banco escreve quando as comissões caem (`true`) e o que a pessoa disse que é outra entrada (`false`).
    saques: HashMap<String, bool>,
}

fn nome_receb(r: &Recebimento) -> String {
    r.desc.clone().filter(|s| !s.is_empty()).or_else(|| r.origem.clone()).unwrap_or_default()
}

pub(super) fn em_dinheiro(e: &Extras) -> bool {
    e.get("dinheiro") == Some(&Value::Bool(true))
}

impl<'a> Procura<'a> {
    #[must_use]
    pub fn nova(d: &'a Dados) -> Self {
        let usados: HashSet<&Id> = d.extrato.iter().filter_map(|x| x.conc.as_ref().map(|c| &c.id)).collect();
        let contas = d.contas.iter().filter(|c| !usados.contains(&c.id)).map(|c| Solto {
            tipo: Lado::Conta,
            id: &c.id,
            saida: true,
            valor: c.valor,
            dias: [c.venc, c.paga_em.unwrap_or(c.venc)],
            nome: c.desc.clone(),
            palavras: palavras(&c.desc),
            de: c.banco_id.as_ref().filter(|_| c.paga),
            em_dinheiro: c.paga && em_dinheiro(&c.extras),
            flexivel: !c.paga && c.cartao_id.is_none(),
        });
        // comissão não passa pelo banco: o que cai lá é o saque
        let receb = d.receb.iter().filter(|r| r.comissao != Some(true) && !usados.contains(&r.id)).map(|r| Solto {
            tipo: Lado::Receb,
            id: &r.id,
            saida: false,
            valor: r.valor,
            dias: [r.data, r.recebido_em().unwrap_or(r.data)],
            nome: nome_receb(r),
            palavras: palavras(&format!("{} {}", r.desc.as_deref().unwrap_or(""), r.origem.as_deref().unwrap_or(""))),
            de: r.banco_id.as_ref().filter(|_| r.recebido),
            em_dinheiro: r.recebido && em_dinheiro(&r.extras),
            flexivel: !r.recebido,
        });
        let aplic = d.aplic.iter().flat_map(|a| {
            a.movs.iter().filter(|m| !m.rendimento() && !m.extras.contains_key("linha")).map(move |m| Solto {
                tipo: Lado::Aplic,
                id: &a.id,
                saida: m.valor > Centavos::ZERO,
                valor: m.valor.abs(),
                dias: [m.data, m.data],
                nome: a.nome.clone(),
                palavras: palavras(&a.nome),
                de: a.banco_id.as_ref(),
                em_dinheiro: a.banco_id.is_none(),
                flexivel: false,
            })
        });
        let soltos = contas.chain(receb).chain(aplic).collect();
        let nome_de = |c: &Conciliacao| match c.tipo.as_str() {
            "conta" => d.contas.iter().find(|x| x.id == c.id).map(|x| x.desc.clone()),
            "receb" => d.receb.iter().find(|x| x.id == c.id).map(nome_receb),
            _ => None,
        };
        let aprendido = d
            .extrato
            .iter()
            .filter_map(|l| Some((chave_desc(&l.desc), chave_desc(&nome_de(l.conc.as_ref()?)?))))
            .filter(|p| !p.0.is_empty())
            .collect();
        Self { d, soltos, aprendido, transferencias: transferencia::conhecidas(d), saques: saques_conhecidos(d) }
    }

    /// `candidatos`: o que esta linha pode ser, a mais perto primeiro. Com o mesmo valor, qualquer uma a até
    /// `cfg.janela` dias; com o valor um pouco diferente, só se o nome combinar.
    #[must_use]
    pub fn candidatos(&self, linha: usize) -> Vec<Candidato> {
        let l = &self.d.extrato[linha];
        let janela = i64::from(self.d.cfg.janela);
        let (alvo, saida) = (l.valor.abs(), l.valor < Centavos::ZERO);
        let (minhas, chave) = (palavras(&l.desc), chave_desc(&l.desc));
        let de_aplicacao = eh_aplicacao(&l.desc);
        let rot = |quando: NaiveDate, nome: &str| format!("{} · {nome}", data_br(quando, fmt_data(self.d)));
        let mut lista: Vec<Candidato> = self
            .soltos
            .iter()
            .filter(|s| s.saida == saida)
            .filter_map(|s| {
                let distancia = s.dias.iter().map(|x| dias(*x, l.data).abs()).min().unwrap_or(0);
                if distancia > janela {
                    return None;
                }
                let combina = em_comum(&minhas, &s.palavras)
                    || (s.tipo == Lado::Aplic && de_aplicacao)
                    || self.aprendido.contains(&(chave.clone(), chave_desc(&s.nome)));
                let igual = s.valor == alvo;
                // até 10% de desconto ou juros
                let perto = s.flexivel && combina && (s.valor - alvo).abs().0 * 10 <= s.valor.0;
                let outro_lugar = s.em_dinheiro || s.de.is_some_and(|b| l.banco_id.as_ref() != Some(b));
                (igual || perto).then(|| Candidato {
                    tipo: s.tipo,
                    id: s.id.clone(),
                    rot: rot(s.dias[0], &s.nome) + &if igual { String::new() } else { format!(" · {}", s.valor) },
                    certo: igual && combina && !outro_lugar,
                    igual,
                    distancia,
                })
            })
            .collect();
        // aplicou, mas o banco não diz em qual: a pessoa escolhe (vira gasto só se ela mandar)
        if de_aplicacao && !lista.iter().any(|c| c.tipo == Lado::Aplic) {
            let quais = super::aplicado::aplicacao_da_linha(self.d, l).err().unwrap_or_default();
            lista.extend(self.d.aplic.iter().filter(|a| quais.contains(&a.id)).map(|a| Candidato {
                tipo: Lado::Aplic,
                id: a.id.clone(),
                rot: format!("{} {}", if saida { "Guardar em" } else { "Resgatar de" }, a.nome),
                certo: false,
                igual: false,
                distancia: janela,
            }));
        }
        lista.sort_by_key(|x| (!x.igual, x.distancia));
        let banco = |id: Option<&Id>| {
            self.d.bancos.iter().find(|b| Some(&b.id) == id).map_or_else(|| "outra conta".into(), |b| b.nome.clone())
        };
        let criada = |c: &Conciliacao| c.extras.get("criado") == Some(&Value::Bool(true)) && c.tipo != "transf";
        let transf = self.d.extrato.iter().filter(|o| {
            o.valor == -l.valor
                && o.banco_id != l.banco_id
                && o.banco_id.is_some()
                && dias(o.data, l.data).abs() <= 3
                && o.conc.as_ref().is_none_or(criada)
        });
        lista.extend(transf.map(|o| Candidato {
            tipo: Lado::Transf,
            id: o.id.clone(),
            rot: rot(o.data, &format!("Entre minhas contas ({})", banco(o.banco_id.as_ref()))),
            certo: {
                let (eu, outra) = ((l.desc.as_str(), l.banco_id.as_ref()), (o.desc.as_str(), o.banco_id.as_ref()));
                let (sai, entra) = if saida { (eu, outra) } else { (outra, eu) };
                transferencia::certeza(self.d, sai, entra, &self.transferencias) == Some(Certeza::Certa)
            },
            igual: true,
            distancia: dias(o.data, l.data).abs(),
        }));
        if !saida && self.saques.get(&chave).copied().unwrap_or_else(|| fala_de_comissao(&l.desc)) {
            let rot = rot(l.data, "Saque de comissões");
            lista.push(Candidato { tipo: Lado::Saque, id: l.id.clone(), rot, certo: true, igual: true, distancia: 0 });
        }
        lista
    }
}

fn eh_saque(l: &LinhaExtrato) -> bool {
    l.conc.as_ref().is_some_and(|c| c.tipo == "saque")
}

fn fala_de_comissao(desc: &str) -> bool {
    let t = sem_acento(desc);
    let tem = |l: &[&str]| l.iter().any(|p| t.contains(p));
    tem(&["shopee", "emana", "comiss", "afiliad"]) && !tem(&["estorno", "reembols", "devol"])
}

/// Pelas linhas já ligadas; a mais nova vale.
fn saques_conhecidos(d: &Dados) -> HashMap<String, bool> {
    let ligada = |l: &&LinhaExtrato| eh_saque(l) || l.conc.as_ref().is_some_and(|c| c.tipo == "receb");
    let mut l: Vec<&LinhaExtrato> =
        d.extrato.iter().filter(|l| l.valor.0 > 0).filter(ligada).filter(|l| !palavras(&l.desc).is_empty()).collect();
    l.sort_by_key(|l| l.data);
    l.into_iter().map(|l| (chave_desc(&l.desc), eh_saque(l))).collect()
}

fn marcar_saque(l: &mut LinhaExtrato) {
    l.conc = Some(Conciliacao { tipo: "saque".into(), id: l.id.clone(), antes: None, extras: Extras::new() });
}

/// O dinheiro das comissões caiu em `banco`: mexe no saldo e não conta como entrada, que são as próprias comissões.
pub fn sacar(d: &mut Dados, banco: &Id, (valor, data): (Centavos, NaiveDate), desc: &str, novo: Id) {
    let mut l = transferencia::feita_no_app(novo, banco, data, desc, valor.abs());
    marcar_saque(&mut l);
    d.extrato.push(l);
}

/// A entrada era o saque de comissões já lançadas: ela some, e fica a linha do extrato. `false` se não estava recebida
/// num banco.
pub fn virar_saque(d: &mut Dados, entrada: &Id, novo: Id) -> bool {
    let Some(r) = d.receb.iter().find(|r| r.id == *entrada && r.recebido).cloned() else { return false };
    let Some(banco) = &r.banco_id else { return false };
    d.receb.retain(|x| x.id != *entrada);
    match d.extrato.iter_mut().find(|l| l.conc.as_ref().is_some_and(|c| c.id == *entrada)) {
        Some(l) => marcar_saque(l),
        None => sacar(d, banco, (r.valor, r.recebido_em().unwrap_or(r.data)), &nome_receb(&r), novo),
    }
    true
}

/// As linhas que versões antigas ligavam a uma comissão viram saque: a comissão continua na tela dela, e o saldo da
/// conta não muda.
pub fn separar_comissoes(d: &mut Dados) {
    let comissoes: HashSet<&Id> = d.receb.iter().filter(|r| r.comissao == Some(true)).map(|r| &r.id).collect();
    let de_comissao = |c: &Conciliacao| c.tipo == "receb" && comissoes.contains(&c.id);
    d.extrato.iter_mut().filter(|l| l.conc.as_ref().is_some_and(de_comissao)).for_each(marcar_saque);
}

/// `candidatos` de uma linha só.
#[must_use]
pub fn candidatos(d: &Dados, linha: usize) -> Vec<Candidato> {
    Procura::nova(d).candidatos(linha)
}

/// A linha fala de aplicação: guardou ou resgatou.
#[must_use]
pub fn eh_aplicacao(desc: &str) -> bool {
    eh_aporte(desc) || chave_desc(desc).split(' ').any(|p| matches!(p, "resgate" | "resg"))
}

/// `soltarExtrato`: a linha do extrato ligada a esse lançamento volta a ficar solta.
pub fn soltar(d: &mut Dados, alvo: &Id) {
    for l in d.extrato.iter_mut().filter(|l| l.conc.as_ref().is_some_and(|c| c.id == *alvo)) {
        l.conc = None;
    }
}

/// Como a conta estava antes de o extrato corrigir valor, dia ou lugar, para `desligar` devolver.
fn guardar_como_era(antes: &mut EstadoAnterior, valor: Value) {
    antes.extras.insert("era".into(), valor);
}

/// `ligar`: liga a linha do extrato à conta, entrada, aplicação ou à outra ponta da transferência, guardando como estava
/// para poder desfazer. O banco é quem sabe: o dia e o valor passam a ser os do extrato.
pub fn ligar(d: &mut Dados, linha: usize, tipo: Lado, alvo: &Id) {
    let l = &d.extrato[linha];
    let (meu, banco, data, valor) = (l.id.clone(), l.banco_id.clone(), l.data, l.valor.abs());
    let lugar = banco.clone().map(Lugar::Banco);
    let marcar = d.cfg.pagar_ao_conciliar;
    let mut antes = None;
    match tipo {
        Lado::Conta => {
            if let Some(i) = d.contas.iter().find(|i| i.id == *alvo).cloned() {
                let mut a = EstadoAnterior { ok: i.paga, banco_id: i.banco_id.clone(), extras: Extras::new() };
                if i.valor != valor || (i.paga && i.paga_em != Some(data)) || em_dinheiro(&i.extras) {
                    let como = json!({ "valor": i.valor, "valorOriginal": i.valor_original, "motivo": i.motivo_desc,
                        "em": i.paga_em, "dinheiro": em_dinheiro(&i.extras) });
                    guardar_como_era(&mut a, como);
                }
                if let Some(x) = d.contas.iter_mut().find(|x| x.id == *alvo) {
                    if i.paga {
                        x.paga_em = Some(data);
                    } else if marcar && i.valor == valor {
                        (x.paga, x.paga_em) = (true, Some(data));
                    }
                    if let Some(l) = &lugar {
                        guardar_lugar(&mut x.banco_id, &mut x.extras, l);
                    }
                }
                if marcar && !i.paga && i.valor != valor {
                    let motivo = Diferenca::Desconto("Diferença no extrato".into());
                    pagar(d, alvo, (valor, data), &lugar.unwrap_or(Lugar::Dinheiro), motivo, || Id(String::new()));
                }
                antes = Some(a);
            }
        }
        Lado::Receb => {
            if let Some(i) = d.receb.iter_mut().find(|i| i.id == *alvo) {
                let mut a = EstadoAnterior { ok: i.recebido, banco_id: i.banco_id.clone(), extras: Extras::new() };
                if i.valor != valor || (i.recebido && i.recebido_em() != Some(data)) || em_dinheiro(&i.extras) {
                    let como = json!({ "valor": i.valor, "em": i.recebido_em(), "dinheiro": em_dinheiro(&i.extras) });
                    guardar_como_era(&mut a, como);
                }
                if marcar || i.recebido {
                    i.marcar(Some(data));
                }
                i.valor = valor;
                if let Some(l) = &lugar {
                    guardar_lugar(&mut i.banco_id, &mut i.extras, l);
                }
                antes = Some(a);
            }
        }
        Lado::Aplic => {
            let quanto = -d.extrato[linha].valor;
            let mov = d.aplic.iter_mut().find(|a| a.id == *alvo).and_then(|a| {
                a.movs
                    .iter_mut()
                    .filter(|m| !m.rendimento() && m.valor == quanto && !m.extras.contains_key("linha"))
                    .min_by_key(|m| dias(m.data, data).abs())
            });
            let Some(m) = mov else { return };
            m.extras.insert("linha".into(), meu.0.clone().into());
        }
        Lado::Transf => {
            let criou = criado_pela_linha(d, alvo);
            desligar(d, alvo);
            let Some(o) = d.extrato.iter_mut().find(|o| o.id == *alvo) else { return };
            let antes = criou.map(|v| EstadoAnterior {
                ok: false,
                banco_id: None,
                extras: Extras::from_iter([("criou".to_owned(), v)]),
            });
            o.conc = Some(Conciliacao { tipo: tipo.nome().into(), id: meu.clone(), antes, extras: Extras::new() });
        }
        Lado::Saque => {}
    }
    if let Some(l) = d.extrato.iter_mut().find(|l| l.id == meu) {
        l.conc = Some(Conciliacao { tipo: tipo.nome().into(), id: alvo.clone(), antes, extras: Extras::new() });
    }
}

/// O gasto ou a entrada que o app criou desta linha, inteiro, para devolver se ela não era transferência.
fn criado_pela_linha(d: &Dados, linha: &Id) -> Option<Value> {
    let c = d.extrato.iter().find(|l| l.id == *linha)?.conc.as_ref()?;
    if c.extras.get("criado") != Some(&Value::Bool(true)) {
        return None;
    }
    match c.tipo.as_str() {
        "conta" => d.contas.iter().find(|x| x.id == c.id).map(|x| json!({ "conta": x })),
        "receb" => d.receb.iter().find(|x| x.id == c.id).map(|x| json!({ "receb": x })),
        _ => None,
    }
}

/// Desfaz `criado_pela_linha`: o lançamento volta e a linha fica ligada a ele.
fn devolver_criado(d: &mut Dados, c: &Conciliacao) -> Option<Conciliacao> {
    let criou = c.antes.as_ref()?.extras.get("criou")?;
    let (tipo, id) = if let Some(x) = criou.get("conta") {
        d.contas.push(from_value(x.clone()).ok()?);
        ("conta", d.contas.last()?.id.clone())
    } else {
        d.receb.push(from_value(criou.get("receb")?.clone()).ok()?);
        ("receb", d.receb.last()?.id.clone())
    };
    let extras = Extras::from_iter([("criado".to_owned(), Value::Bool(true))]);
    Some(Conciliacao { tipo: tipo.into(), id, antes: None, extras })
}

/// `desconciliar`: solta a linha. O lançamento criado por ela é apagado; o que já existia volta como estava.
pub fn desligar(d: &mut Dados, linha: &Id) {
    let Some(l) = d.extrato.iter_mut().find(|l| l.id == *linha) else { return };
    let Some(c) = l.conc.take() else { return };
    let criado = c.extras.get("criado") == Some(&Value::Bool(true));
    let era = |k: &str| c.antes.as_ref().and_then(|a| a.extras.get("era")).and_then(|e| e.get(k)).cloned();
    let valor = era("valor").and_then(|v| from_value::<Centavos>(v).ok());
    let em = era("em").and_then(|v| from_value::<NaiveDate>(v).ok());
    let dinheiro = era("dinheiro") == Some(Value::Bool(true));
    match c.tipo.as_str() {
        "conta" if criado => d.contas.retain(|x| x.id != c.id),
        "conta" => {
            let (Some(x), Some(antes)) = (d.contas.iter_mut().find(|x| x.id == c.id), &c.antes) else { return };
            if let Some(v) = valor {
                x.valor = v;
                x.valor_original = era("valorOriginal").and_then(|v| from_value(v).ok());
                x.motivo_desc = era("motivo").and_then(|v| from_value(v).ok());
                x.paga_em = em;
            }
            if !antes.ok {
                x.paga_em = None;
            }
            (x.paga, x.banco_id) = (antes.ok, antes.banco_id.clone());
            if dinheiro {
                x.extras.insert("dinheiro".into(), Value::Bool(true));
            }
        }
        "receb" if criado => d.receb.retain(|x| x.id != c.id),
        "receb" => {
            let (Some(x), Some(antes)) = (d.receb.iter_mut().find(|x| x.id == c.id), &c.antes) else { return };
            if let Some(v) = valor {
                x.valor = v;
                x.marcar(em);
            }
            if !antes.ok {
                x.marcar(None);
            }
            x.banco_id.clone_from(&antes.banco_id);
            if dinheiro {
                x.extras.insert("dinheiro".into(), Value::Bool(true));
            }
        }
        "aplic" => {
            let meu = |m: &Movimento| m.extras.get("linha").and_then(Value::as_str) == Some(linha.as_str());
            if let Some(a) = d.aplic.iter_mut().find(|a| a.id == c.id) {
                if criado {
                    a.movs.retain(|m| !meu(m));
                }
                for m in a.movs.iter_mut().filter(|m| meu(m)) {
                    m.extras.remove("linha");
                }
            }
        }
        // a outra ponta também fica solta; se foi o app que a fez, some
        _ => {
            if let Some(i) = d.extrato.iter().position(|o| o.id == c.id) {
                if feita_a_mao(&d.extrato[i]) {
                    d.extrato.remove(i);
                } else {
                    let dela = d.extrato[i].conc.take();
                    d.extrato[i].conc = dela.and_then(|c| devolver_criado(d, &c));
                }
            }
        }
    }
}

/// A linha foi escrita no app (a outra ponta de uma transferência), não veio de um arquivo do banco.
#[must_use]
pub fn feita_a_mao(l: &LinhaExtrato) -> bool {
    l.extras.get("manual") == Some(&Value::Bool(true))
}

/// Dinheiro que saiu de `de` e entrou em `para`: duas linhas de extrato ligadas uma à outra. Muda o saldo das duas
/// contas e não conta como gasto nem como entrada.
pub fn transferir(
    d: &mut Dados,
    (de, para): (&Id, &Id),
    (valor, data): (Centavos, NaiveDate),
    desc: &str,
    novo_id: &mut dyn FnMut() -> Id,
) {
    let (a, b) = (novo_id(), novo_id());
    for (id, outro, banco, valor) in [(&a, &b, de, -valor.abs()), (&b, &a, para, valor.abs())] {
        d.extrato.push(LinhaExtrato {
            id: id.clone(),
            banco_id: Some(banco.clone()),
            data,
            desc: desc.to_owned(),
            valor,
            fitid: None,
            conc: Some(Conciliacao { tipo: "transf".into(), id: outro.clone(), antes: None, extras: Extras::new() }),
            extras: std::iter::once(("manual".to_owned(), Value::Bool(true))).collect(),
        });
    }
}

/// `autoConciliar`: liga o que não deixa dúvida: mesmo valor, nome que combina e nenhuma outra linha querendo a mesma
/// conta. Com `sugestoes`, também o par único que só não tem o nome igual (a pessoa mandou ligar todas).
pub fn conciliar(d: &mut Dados, sugestoes: bool) -> usize {
    let pend: Vec<usize> = (0..d.extrato.len()).filter(|i| d.extrato[*i].conc.is_none()).collect();
    let escolhas: Vec<(usize, Lado, Id)> = {
        let p = Procura::nova(d);
        pend.iter()
            .filter_map(|l| {
                let todos = p.candidatos(*l);
                let mut certos = todos.iter().filter(|c| c.certo);
                let c = match (certos.next(), certos.next()) {
                    (Some(a), None) => a,
                    // duas iguais: só a que está mais perto do dia
                    (Some(a), Some(b)) => (a.distancia < b.distancia).then_some(a)?,
                    _ => todos.first().filter(|c| sugestoes && c.igual && todos.len() == 1)?,
                };
                Some((*l, c.tipo, c.id.clone()))
            })
            .collect()
    };
    let mut n = 0;
    for (l, tipo, id) in &escolhas {
        // na aplicação o alvo é o movimento, e `ligar` já pega um ainda solto
        let disputado = *tipo != Lado::Aplic && escolhas.iter().filter(|x| x.2 == *id).count() > 1;
        if !disputado && d.extrato[*l].conc.is_none() {
            ligar(d, *l, *tipo, id);
            n += usize::from(d.extrato[*l].conc.is_some());
        }
    }
    n
}

/// Só o que é certo, sem perguntar.
pub fn auto_conciliar(d: &mut Dados) -> usize {
    conciliar(d, false)
}

/// De onde vem um movimento da conta.
#[derive(Clone, Copy, Debug)]
pub enum Origem<'a> {
    Conta(&'a Conta),
    Receb(&'a Recebimento),
    Aplic(&'a Aplicacao, &'a Movimento),
    /// Transferência entre as próprias contas ou saque de comissões: só a linha do extrato.
    Linha(&'a LinhaExtrato),
}

/// Tudo o que mexeu no saldo da conta, cada um no dia em que o dinheiro se moveu. O que é anterior a `data_saldo` já
/// está dentro do saldo inicial.
pub fn movimentos<'a>(d: &'a Dados, b: &'a Banco) -> impl Iterator<Item = (NaiveDate, Centavos, Origem<'a>)> + 'a {
    let meu = |id: &Option<Id>| id.as_ref() == Some(&b.id);
    let recebidos = d
        .receb
        .iter()
        .filter(move |r| r.recebido && r.comissao != Some(true) && meu(&r.banco_id))
        .map(|r| (r.recebido_em().unwrap_or(r.data), r.valor, Origem::Receb(r)));
    let pagas =
        d.contas.iter().filter(move |c| c.paga && meu(&c.banco_id)).map(|c| (dia_pago(c), -c.valor, Origem::Conta(c)));
    let aplicado = d
        .aplic
        .iter()
        .filter(move |a| meu(&a.banco_id))
        .flat_map(|a| a.movs.iter().map(move |m| (a, m)))
        .filter(|(_, m)| !m.rendimento())
        .map(|(a, m)| (m.data, -m.valor, Origem::Aplic(a, m)));
    let so_no_extrato = d
        .extrato
        .iter()
        .filter(move |l| {
            meu(&l.banco_id) && l.conc.as_ref().is_some_and(|c| matches!(c.tipo.as_str(), "transf" | "saque"))
        })
        .map(|l| (l.data, l.valor, Origem::Linha(l)));
    recebidos.chain(pagas).chain(aplicado).chain(so_no_extrato).filter(|x| b.data_saldo.is_none_or(|ds| x.0 >= ds))
}

/// O que entrou (positivo) e saiu (negativo) da conta pelo app, por dia.
pub fn lancamentos_banco<'a>(d: &'a Dados, b: &'a Banco) -> impl Iterator<Item = (NaiveDate, Centavos)> + 'a {
    movimentos(d, b).map(|x| (x.0, x.1))
}

/// O dia em que a conta saiu do banco: o do pagamento ou, sem ele, o vencimento.
#[must_use]
pub fn dia_pago(c: &Conta) -> NaiveDate {
    c.paga_em.unwrap_or(c.venc)
}

/// Um saldo digitado: em "Saldos do mês" ou o inicial da conta.
struct Digitado {
    dia: NaiveDate,
    valor: Centavos,
    /// O que o app já tinha nesse dia, quando foi digitado no próprio dia.
    do_dia: Option<Centavos>,
}

fn ultimo_digitado(d: &Dados, b: &Banco, ate: NaiveDate) -> Option<Digitado> {
    let inicial = b.data_saldo.map(|ds| (add_dias(ds, -1), 0, b.saldo_inicial, None));
    // no mesmo dia, o fim de um mês vale mais que o começo digitado do outro, e os dois mais que o saldo inicial
    d.saldos
        .iter()
        .filter(|s| s.referencia == b.id)
        .flat_map(|s| {
            let fim = add_dias(s.mes.somar(1).primeiro_dia(), -1);
            let inicio = s.inicio.map(|v| (add_dias(s.mes.primeiro_dia(), -1), 1, v, None));
            let parcial = s.parcial().map(|(v, em)| (em, 2, v, s.do_dia()));
            // com os dois, o do dia digitado é o do parcial
            let no_fim = s.do_dia().filter(|_| parcial.is_none());
            [inicio, s.fim.map(|v| (fim, 2, v, no_fim)), parcial]
        })
        .flatten()
        .chain(inicial)
        .filter(|x| x.0 <= ate)
        .max_by_key(|x| (x.0, x.1))
        .map(|(dia, _, valor, do_dia)| Digitado { dia, valor, do_dia })
}

/// O dia do último saldo digitado da conta até `ate`: de onde o app parte para saber o saldo de `ate`.
#[must_use]
pub fn dia_da_partida(d: &Dados, b: &Banco, ate: NaiveDate) -> Option<NaiveDate> {
    ultimo_digitado(d, b, ate).map(|t| t.dia)
}

/// Soma do que se moveu entre os dois dias, contando os dois. O que já foi pago ou recebido com data depois de `hoje`
/// conta como hoje.
#[must_use]
pub fn movido(d: &Dados, b: &Banco, de: NaiveDate, ate: NaiveDate, hoje: NaiveDate) -> Centavos {
    lancamentos_banco(d, b).filter(|x| (de..=ate).contains(&x.0.min(hoje))).map(|x| x.1).sum()
}

/// O dinheiro que há mesmo na conta no fim do dia `ate`, em qualquer tela: o último saldo digitado mais o que o app
/// lançou depois dele.
#[must_use]
pub fn saldo_real(d: &Dados, b: &Banco, ate: NaiveDate, hoje: NaiveDate) -> Centavos {
    match ultimo_digitado(d, b, ate) {
        None => b.saldo_inicial + movido(d, b, NaiveDate::MIN, ate, hoje),
        Some(t) => t.valor + novo_no_dia(d, b, &t, hoje) + movido(d, b, add_dias(t.dia, 1), ate, hoje),
    }
}

/// O que o app lançou no próprio dia do saldo digitado, depois dele. Fica de fora o que só explica uma diferença que já
/// havia ("faltam R$ 200 de saídas" e a conta de R$ 200 marcada como paga): esse dinheiro o banco já tinha descontado.
fn novo_no_dia(d: &Dados, b: &Banco, t: &Digitado, hoje: NaiveDate) -> Centavos {
    let Some(antes) = t.do_dia else { return Centavos::ZERO };
    let novo = movido(d, b, t.dia, t.dia, hoje) - antes;
    let faltava = t.valor - (saldo_esperado(d, b, t.dia, hoje) - novo);
    let explica = if (novo.0 < 0) != (faltava.0 < 0) {
        Centavos::ZERO
    } else if novo.abs() < faltava.abs() {
        novo
    } else {
        faltava
    };
    novo - explica
}

/// O saldo inicial é de um dia no meio deste mês.
#[must_use]
pub fn comeca_no_meio(b: &Banco, m: AnoMes) -> bool {
    b.data_saldo.is_some_and(|ds| AnoMes::de(ds) == m && ds > m.primeiro_dia())
}

/// Quanto deveria haver no fim do dia `ate` só pelos lançamentos do app, desde o começo do mês. É com ele que se compara
/// o saldo que o banco mostra: o digitado nesse mesmo mês não entra.
#[must_use]
pub fn saldo_esperado(d: &Dados, b: &Banco, ate: NaiveDate, hoje: NaiveDate) -> Centavos {
    let m = AnoMes::de(ate);
    let d1 = m.primeiro_dia();
    let comeco = if comeca_no_meio(b, m) { b.saldo_inicial } else { saldo_real(d, b, add_dias(d1, -1), hoje) };
    comeco + movido(d, b, d1, ate, hoje)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn dia(t: &str) -> NaiveDate {
        t.parse().expect("data")
    }

    fn com(bancos: Value) -> Dados {
        Dados { bancos: from_value(bancos).expect("bancos"), ..Dados::default() }
    }

    /// Conta já paga pelo banco "b".
    fn paga(d: &mut Dados, reais: i64, venc: &str, em: &str) {
        let c = json!({ "id": d.contas.len().to_string(), "desc": "Luz", "valor": reais * 100, "venc": venc,
            "paga": true, "pagaEm": em, "bancoId": "b" });
        d.contas.push(from_value(c).expect("conta"));
    }

    #[test]
    fn saldo_segue_o_dia_do_pagamento() {
        let mut d = com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 100_000, "dataSaldo": "2026-12-10" }]));
        let hoje = dia("2026-12-20");
        // venceu antes do saldo digitado, mas o dinheiro saiu depois
        paga(&mut d, 100, "2026-12-05", "2026-12-12");
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(90_000));
        // vence depois, mas já tinha saído antes: está dentro do saldo digitado
        paga(&mut d, 200, "2026-12-15", "2026-12-05");
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(90_000));
        // paga hoje uma que só vence no fim do mês
        paga(&mut d, 50, "2026-12-28", "2026-12-20");
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(85_000));
        assert_eq!(saldo_real(&d, &d.bancos[0], dia("2026-12-11"), hoje), Centavos(100_000));
    }

    #[test]
    fn entrada_conta_no_dia_em_que_caiu() {
        let mut d = com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 0, "dataSaldo": "2026-12-10" }]));
        d.receb = from_value(json!([{ "id": "r", "valor": 5_000, "data": "2026-12-05", "bancoId": "b" }])).expect("r");
        d.receb[0].marcar(Some(dia("2026-12-12")));
        let hoje = dia("2026-12-20");
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(5_000));
        assert_eq!(saldo_real(&d, &d.bancos[0], dia("2026-12-11"), hoje), Centavos(0));
        d.receb[0].marcar(None);
        assert!(!d.receb[0].recebido && d.receb[0].recebido_em().is_none());
    }

    #[test]
    fn saldo_inicial_mais_novo_que_o_do_mes_vale() {
        let mut d = com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 50_000, "dataSaldo": "2026-12-15" }]));
        d.saldos = from_value(json!([{ "id": "s", "ref": "b", "mes": "2026-11", "fim": 30_000 }])).expect("saldos");
        let hoje = dia("2026-12-20");
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(50_000));
        assert_eq!(saldo_real(&d, &d.bancos[0], dia("2026-12-01"), hoje), Centavos(30_000));
    }

    /// Saldo digitado hoje de manhã: o que se paga à tarde sai dele; o que só explica a diferença, não.
    #[test]
    fn pago_no_dia_em_que_o_saldo_foi_digitado() {
        let hoje = dia("2026-12-20");
        let com_saldo = |mes: Value| {
            let mut d =
                com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 100_000, "dataSaldo": "2026-12-01" }]));
            d.saldos = vec![from_value(mes).expect("saldo")];
            d
        };
        let reais = |d: &Dados, quando: &str| saldo_real(d, &d.bancos[0], dia(quando), dia(quando)).0 / 100;

        // o banco mostrava 1.000, igual ao app, e depois saiu uma conta de 200
        let mut d = com_saldo(
            json!({ "id": "s", "ref": "b", "mes": "2026-12", "parcial": 100_000, "em": "2026-12-20", "doDia": 0 }),
        );
        assert_eq!(reais(&d, "2026-12-20"), 1_000);
        paga(&mut d, 200, "2026-12-20", "2026-12-20");
        assert_eq!((reais(&d, "2026-12-20"), reais(&d, "2026-12-27")), (800, 800));
        assert_eq!(saldo_esperado(&d, &d.bancos[0], hoje, hoje), Centavos(80_000), "e continua batendo");

        // o banco mostrava 800 (já tinha descontado): marcar a conta como paga só explica a diferença
        let mut d = com_saldo(
            json!({ "id": "s", "ref": "b", "mes": "2026-12", "parcial": 80_000, "em": "2026-12-20", "doDia": 0 }),
        );
        paga(&mut d, 200, "2026-12-20", "2026-12-20");
        assert_eq!((reais(&d, "2026-12-20"), reais(&d, "2026-12-27")), (800, 800));
        // e o que for pago além da diferença sai
        paga(&mut d, 50, "2026-12-20", "2026-12-20");
        assert_eq!(reais(&d, "2026-12-20"), 750);

        // saldo guardado antes desta regra existir, ou digitado depois do dia: o dia inteiro já está nele
        let mut d =
            com_saldo(json!({ "id": "s", "ref": "b", "mes": "2026-12", "parcial": 100_000, "em": "2026-12-20" }));
        paga(&mut d, 200, "2026-12-20", "2026-12-20");
        assert_eq!(reais(&d, "2026-12-20"), 1_000);
    }

    /// (conta "b", sem saldo inicial) + uma linha de extrato por (data, descrição, valor).
    fn com_extrato(linhas: &[(&str, &str, i64)]) -> Dados {
        let mut d = com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 0 },
            { "id": "n", "nome": "Nubank", "saldoInicial": 0 }]));
        for (i, (data, desc, valor)) in linhas.iter().enumerate() {
            let l = json!({ "id": format!("l{i}"), "bancoId": "b", "data": data, "desc": desc, "valor": valor });
            d.extrato.push(from_value(l).expect("linha"));
        }
        d
    }

    fn aberta(d: &mut Dados, id: &str, desc: &str, valor: i64, venc: &str) {
        let c = json!({ "id": id, "desc": desc, "valor": valor, "venc": venc, "paga": false });
        d.contas.push(from_value(c).expect("conta"));
    }

    #[test]
    fn so_liga_sozinho_quando_o_nome_combina() {
        let mut d = com_extrato(&[
            ("2026-12-10", "DEB AUT RGE ENERGIA", -10_000),
            ("2026-12-10", "PIX ENVIADO JOSE DA SILVA", -20_000),
            ("2026-12-11", "SUPERMERC BOM PRECO", -5_100),
        ]);
        aberta(&mut d, "luz", "RGE dezembro", 10_000, "2026-12-12");
        aberta(&mut d, "gas", "Gás", 10_000, "2026-12-10");
        aberta(&mut d, "aluguel", "Aluguel", 20_000, "2026-12-10");
        aberta(&mut d, "mercado", "Supermercado", 5_000, "2026-12-10");
        assert_eq!(auto_conciliar(&mut d), 1);
        assert_eq!(d.extrato[0].conc.as_ref().map(|c| c.id.as_str()), Some("luz"), "não o gás, do mesmo valor");
        assert_eq!(d.contas[0].paga_em, Some(dia("2026-12-10")));
        // nome diferente, ou valor diferente: só sugere
        let sug = |d: &Dados, i: usize| candidatos(d, i).iter().map(|c| c.id.0.clone()).collect::<Vec<_>>();
        assert_eq!((sug(&d, 1), sug(&d, 2)), (vec!["aluguel".to_owned()], vec!["mercado".to_owned()]));
        assert_eq!(conciliar(&mut d, true), 1, "o de outro valor continua só sugerido");
        // ligada uma vez, no mês seguinte já sabe
        let l = json!({ "id": "jan", "bancoId": "b", "data": "2027-01-10", "desc": "PIX ENVIADO JOSE DA SILVA", "valor": -20_000 });
        d.extrato.push(from_value(l).expect("linha"));
        aberta(&mut d, "aluguel2", "Aluguel", 20_000, "2027-01-10");
        assert_eq!(auto_conciliar(&mut d), 1);
    }

    #[test]
    fn valor_e_dia_passam_a_ser_os_do_banco_e_voltam_ao_desfazer() {
        let mut d = com_extrato(&[("2026-12-11", "SUPERMERC", -4_900), ("2026-12-15", "LUZ", -10_000)]);
        aberta(&mut d, "mercado", "Supermercado", 5_000, "2026-12-10");
        paga(&mut d, 100, "2026-12-10", "2026-12-14");
        let antes = d.contas.clone();
        let hoje = dia("2026-12-20");
        ligar(&mut d, 0, Lado::Conta, &Id("mercado".into()));
        let luz = d.contas[1].id.clone();
        ligar(&mut d, 1, Lado::Conta, &luz);
        assert_eq!((d.contas[0].valor, d.contas[0].paga), (Centavos(4_900), true));
        assert_eq!(d.contas[1].paga_em, Some(dia("2026-12-15")));
        assert_eq!(saldo_real(&d, &d.bancos[0], hoje, hoje), Centavos(-14_900), "igual ao extrato");
        desligar(&mut d, &Id("l0".into()));
        desligar(&mut d, &Id("l1".into()));
        assert_eq!(d.contas, antes);
    }

    #[test]
    fn aplicacao_ja_lancada_nao_conta_duas_vezes() {
        let mut d = com_extrato(&[("2026-12-10", "APLICACAO RDB", -30_000)]);
        d.aplic = from_value(json!([{ "id": "a", "nome": "Porquinho", "bancoId": "b",
            "movs": [{ "data": "2026-12-09", "valor": 30_000 }] }]))
        .expect("aplicação");
        let hoje = dia("2026-12-20");
        assert_eq!(auto_conciliar(&mut d), 1);
        assert_eq!(d.extrato[0].conc.as_ref().map(|c| c.tipo.as_str()), Some("aplic"));
        assert_eq!((d.contas.len(), saldo_real(&d, &d.bancos[0], hoje, hoje)), (0, Centavos(-30_000)));
        desligar(&mut d, &Id("l0".into()));
        assert_eq!((candidatos(&d, 0).len(), d.aplic[0].movs.len()), (1, 1));
    }

    #[test]
    fn transferencia_muda_os_dois_saldos_e_nao_e_gasto() {
        let mut d = com_extrato(&[("2026-12-10", "PIX ENVIADO", -30_000)]);
        let l = json!({ "id": "n1", "bancoId": "n", "data": "2026-12-11", "desc": "PIX RECEBIDO", "valor": 30_000 });
        d.extrato.push(from_value(l).expect("linha"));
        assert_eq!(auto_conciliar(&mut d), 0, "só sugere");
        let c = candidatos(&d, 0);
        assert_eq!((c.len(), c[0].tipo), (1, Lado::Transf));
        ligar(&mut d, 0, Lado::Transf, &c[0].id);
        let hoje = dia("2026-12-20");
        let saldos = |d: &Dados| [0, 1].map(|i| saldo_real(d, &d.bancos[i], hoje, hoje).0);
        assert_eq!(saldos(&d), [-30_000, 30_000]);
        desligar(&mut d, &Id("n1".into()));
        assert!(d.extrato.iter().all(|l| l.conc.is_none()));
        let mut n = 0;
        let mut id = || {
            n += 1;
            Id(format!("t{n}"))
        };
        let (b, nu) = (Id("b".into()), Id("n".into()));
        transferir(&mut d, (&b, &nu), (Centavos(5_000), hoje), "Reserva", &mut id);
        assert_eq!(saldos(&d), [-5_000, 5_000]);
        desligar(&mut d, &Id("t1".into()));
        assert!(!d.extrato.iter().any(|l| l.id.as_str() == "t2"), "a ponta feita pelo app some junto");
    }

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

    /// A comissão conta no mês pela tela dela; no banco só entra o saque, uma vez.
    #[test]
    fn comissao_nao_entra_no_banco_e_o_saque_sim() {
        let mut d = com(json!([{ "id": "b", "nome": "Inter", "saldoInicial": 0 }]));
        d.receb = from_value(json!([
            { "id": "c", "desc": "Comissão — Batom", "origem": "Shopee", "valor": 3_000, "data": "2026-12-05",
              "recebido": true, "bancoId": "b", "comissao": true },
            { "id": "r", "desc": "PIX EMPRESA XIS", "valor": 9_000, "data": "2026-12-08", "recebido": true, "bancoId": "b" }
        ]))
        .expect("entradas");
        d.extrato = from_value(json!([
            { "id": "1", "bancoId": "b", "data": "2026-12-06", "desc": "PIX RECEBIDO SHOPEE", "valor": 3_000 },
            { "id": "2", "bancoId": "b", "data": "2026-12-09", "desc": "ESTORNO SHOPEE", "valor": 700 },
            { "id": "3", "bancoId": "b", "data": "2026-12-04", "desc": "PIX EMANA", "valor": 500,
              "conc": { "tipo": "receb", "id": "c", "criado": true } }
        ]))
        .expect("linhas");
        let saldo = |d: &Dados| saldo_real(d, &d.bancos[0], dia("2026-12-20"), dia("2026-12-20")).0;
        assert_eq!(saldo(&d), 9_000, "só a entrada que não é comissão");
        separar_comissoes(&mut d);
        assert_eq!((saldo(&d), d.receb.len()), (9_500, 2));
        assert_eq!(auto_conciliar(&mut d), 1, "o estorno não é saque");
        assert_eq!((saldo(&d), d.receb.len()), (12_500, 2));
        // a pessoa diz que uma entrada era saque: o saldo é o mesmo e o app aprende
        assert!(virar_saque(&mut d, &Id("r".into()), Id("n".into())));
        assert_eq!((saldo(&d), d.receb.len()), (12_500, 1));
        d.extrato.push(
            from_value(
                json!({ "id": "4", "bancoId": "b", "data": "2027-01-08", "desc": "PIX EMPRESA XIS", "valor": 100 }),
            )
            .expect("linha"),
        );
        assert_eq!(auto_conciliar(&mut d), 1);
        desligar(&mut d, &Id("4".into()));
        assert!(d.extrato.iter().any(|l| l.id.as_str() == "4" && l.conc.is_none()));
    }
}
