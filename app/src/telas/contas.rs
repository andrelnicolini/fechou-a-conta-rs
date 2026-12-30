//! Tela "Meu Movimento": as entradas e as saídas do mês, e o lançamento das contas a pagar (`renderContas`, `gruposContas`, `fConta` e as ações `editarConta`, `duplicarConta`,
//! `excluirConta` do original; pagar fica em `pagar.rs`). A parte de cima é pura (testada sem janela); `ligar` e
//! `mostrar` copiam para o global `Ct` do Slint.
//!
//! shortcut: ainda sem "📎 Comprovantes e nota" no painel ao lado (vem com os documentos, no passo 13c).

use std::cell::RefCell;

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES, add_dias, add_meses, data_br, dia_no_mes, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados, Recebimento};
use fc_core::id::Id;
use fc_core::regras::analises::{mes_de, partes, receb_do_mes};
use fc_core::regras::cartao::parcelas;
use fc_core::regras::categorizacao::{aprender, sem_acento, sugerir_cat};
use fc_core::regras::compras::{Cadastrada, etiquetas, guardar_etiquetas};
use fc_core::regras::conciliacao::soltar;
use fc_core::regras::lancamentos::{StatusConta, StatusReceb, banco_padrao, economia, status_conta, status_receb};
use fc_core::regras::pagamento::{self, Diferenca, Lugar, lugar};
use fc_core::regras::relatorios::{MOTIVOS_PADRAO, tem_sufixo_parcela};
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use super::comum::{
    self, banco_ou_dinheiro, bancos_para, com_desfazer, gravar, indice, lista_bancos, modelo, nome_banco, opcoes,
    pegar, rotulo_cat,
};
use super::pagar::{self, Alvo};
use crate::estado::{AppEstado, Estado};
use crate::{
    BlocoConta, Ct, ItemPrevia, LinhaPainel, LinhaProxima, ParcelaConta, ParteConta, Principal, Resumo, servicos,
};

/// Filtro de categoria ou banco: todos, "sem" ou um id.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Escolha {
    #[default]
    Todos,
    Sem,
    Um(Id),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Situacao {
    #[default]
    Todas,
    Aberta,
    Vencida,
    Paga,
    /// Em Meu Movimento: só as contas que faltam pagar e só o que entra.
    APagar,
    Entradas,
}

#[derive(Clone, Debug, Default)]
pub struct Filtros {
    pub busca: String,
    pub cat: Escolha,
    pub banco: Escolha,
    pub situacao: Situacao,
}

/// Descrição sem o "(3/10)" do fim.
#[must_use]
pub fn sem_sufixo(desc: &str) -> &str {
    if tem_sufixo_parcela(desc) { desc.trim_end().rsplit_once('(').map_or(desc, |(a, _)| a.trim_end()) } else { desc }
}

/// `chaveConta`: parcelas e meses da mesma conta caem no mesmo bloco.
#[must_use]
pub fn chave_conta(c: &Conta) -> String {
    if let Some(f) = &c.fixa_id {
        format!("f:{}", f.as_str())
    } else if let Some(k) = &c.cartao_id {
        format!("k:{}", k.as_str())
    } else {
        format!("d:{}", sem_acento(sem_sufixo(&c.desc)).trim())
    }
}

/// `prazo`: texto e se é urgente (até 7 dias ou vencida).
#[must_use]
pub fn prazo(c: &Conta, hoje: NaiveDate) -> (String, bool) {
    if c.paga {
        return ("✅ Paga".into(), false);
    }
    let d = dias(hoje, c.venc);
    let txt = match d {
        ..0 => format!("Venceu há {} dia{}", -d, if d < -1 { "s" } else { "" }),
        0 => "Vence hoje".into(),
        1 => "Vence amanhã".into(),
        _ => format!("Vence em {d} dias"),
    };
    (txt, d <= 7)
}

fn passa(d: &Dados, f: &Filtros, c: &Conta, hoje: NaiveDate) -> bool {
    let banco = match &f.banco {
        Escolha::Todos => true,
        Escolha::Sem => c.banco_id.is_none(),
        Escolha::Um(id) => c.banco_id.as_ref() == Some(id),
    };
    let cat = match &f.cat {
        Escolha::Todos => true,
        Escolha::Sem => c.cat_id.is_none(),
        Escolha::Um(id) => partes(c).iter().any(|(cat, _)| {
            cat.as_ref() == Some(id)
                || d.cats.iter().find(|x| Some(&x.id) == cat.as_ref()).is_some_and(|x| x.pai_id.as_ref() == Some(id))
        }),
    };
    let st = status_conta(c, hoje, d.cfg.alerta);
    let sit = match f.situacao {
        Situacao::Todas => true,
        Situacao::Aberta => !c.paga && st != StatusConta::Vencida,
        Situacao::Vencida => st == StatusConta::Vencida,
        Situacao::Paga => c.paga,
        Situacao::APagar => !c.paga,
        Situacao::Entradas => false,
    };
    banco && cat && sit
}

/// O mesmo para uma entrada, que não tem categoria. As comissões ficam em Minhas Vendas.
fn passa_entrada(f: &Filtros, r: &Recebimento) -> bool {
    let banco = match &f.banco {
        Escolha::Todos => true,
        Escolha::Sem => r.banco_id.is_none(),
        Escolha::Um(id) => r.banco_id.as_ref() == Some(id),
    };
    let texto = sem_acento(&format!("{} {}", r.desc.as_deref().unwrap_or(""), r.origem.as_deref().unwrap_or("")));
    banco
        && r.comissao != Some(true)
        && f.cat == Escolha::Todos
        && matches!(f.situacao, Situacao::Todas | Situacao::Entradas)
        && texto.contains(&sem_acento(f.busca.trim()))
}

/// Busca pela descrição, pela loja da nota ou por uma etiqueta ("#viagem"), sem acento.
fn combina(f: &Filtros, c: &Conta) -> bool {
    let busca = sem_acento(f.busca.trim());
    let loja = c.nota.as_ref().and_then(|n| n.loja.as_deref()).unwrap_or("");
    busca.is_empty() || sem_acento(&format!("{} {loja}{}", c.desc, com_cerca(c))).contains(&busca)
}

/// " #viagem #reforma".
fn com_cerca(c: &Conta) -> String {
    etiquetas(&c.extras).iter().fold(String::new(), |s, t| s + " #" + t)
}

/// Um bloco de `gruposContas`: as contas da mesma chave, por vencimento, e a próxima em aberto.
#[derive(Debug)]
pub struct Bloco<'a> {
    pub contas: Vec<&'a Conta>,
    pub prox: &'a Conta,
}

impl Bloco<'_> {
    #[must_use]
    pub fn abertas(&self) -> usize {
        self.contas.iter().filter(|c| !c.paga).count()
    }
}

/// `gruposContas`: blocos com conta em aberto que passam nos filtros e quantos ficaram de fora por estarem quitados
/// (esses ficam na vista do mês).
#[must_use]
pub fn blocos<'a>(d: &'a Dados, f: &Filtros, hoje: NaiveDate) -> (Vec<Bloco<'a>>, usize) {
    let mut chaves: Vec<String> = Vec::new();
    let mut grupos: Vec<Vec<&Conta>> = Vec::new();
    for c in &d.contas {
        if !combina(f, c) {
            continue;
        }
        let k = chave_conta(c);
        if let Some(i) = chaves.iter().position(|x| *x == k) {
            grupos[i].push(c);
        } else {
            chaves.push(k);
            grupos.push(vec![c]);
        }
    }
    let mut quitadas = 0;
    let mut lista: Vec<Bloco> = grupos
        .into_iter()
        .filter(|l| l.iter().any(|c| passa(d, f, c, hoje)))
        .filter_map(|mut l| {
            l.sort_by_key(|c| c.venc);
            let Some(prox) = l.iter().copied().find(|c| !c.paga) else {
                quitadas += 1;
                return None;
            };
            Some(Bloco { contas: l, prox })
        })
        .collect();
    let ordem = d.cfg.extras.get("ordemContas").and_then(Value::as_str).unwrap_or("venc");
    lista.sort_by(|a, b| {
        let (ra, rb) = (a.prox, b.prox);
        let por_ordem = match ordem {
            "valor" => rb.valor.0.cmp(&ra.valor.0),
            "nome" => ra.desc.to_lowercase().cmp(&rb.desc.to_lowercase()),
            _ => std::cmp::Ordering::Equal,
        };
        por_ordem.then_with(|| ra.venc.cmp(&rb.venc))
    });
    (lista, quitadas)
}

/// "Parcela 3/10" ou "dez/26".
#[must_use]
pub fn rotulo_parcela(c: &Conta) -> String {
    if tem_sufixo_parcela(&c.desc) {
        let dentro = c.desc.trim_end().trim_end_matches(')').rsplit_once('(').map_or("", |(_, x)| x);
        format!("Parcela {}", dentro.trim())
    } else {
        let mes: usize = c.venc.format("%m").to_string().parse().unwrap_or(1);
        format!("{}/{}", MESES[mes - 1], c.venc.format("%y"))
    }
}

/// Dados do formulário "Uma conta".
#[derive(Clone, Debug, Default)]
pub struct Formulario {
    pub desc: String,
    pub valor: String,
    pub venc: String,
    pub cat: Option<Id>,
    pub banco: Option<Id>,
    pub obs: String,
    pub tags: String,
    /// "Dividir entre categorias": quanto vai para cada uma; o resto fica na de cima.
    pub partes: Vec<(Option<Id>, String)>,
}

/// O que ainda sobra para a categoria de cima. `None`: uma parte não dá para ler, ou elas passam do valor.
fn resto(valor: &str, partes: &[(Option<Id>, String)]) -> Option<Centavos> {
    let mut resta = Centavos::ler(valor)?;
    for (_, t) in partes {
        resta -= Centavos::ler(t).filter(|v| v.0 > 0)?;
    }
    (resta.0 >= 0).then_some(resta)
}

/// `dd/mm/aaaa` ou `aaaa-mm-dd`. Ano com dois dígitos não vale: "26" viraria o ano 26.
#[must_use]
pub fn ler_data(t: &str) -> Option<NaiveDate> {
    let t = t.trim();
    NaiveDate::parse_from_str(t, "%d/%m/%Y")
        .or_else(|_| NaiveDate::parse_from_str(t, "%Y-%m-%d"))
        .ok()
        .filter(|d| d.year() >= 1900)
}

/// `aoEnviar("fConta")`: valida, cria ou altera; devolve o aviso e o vencimento.
///
/// # Errors
/// Texto para mostrar quando falta a descrição, o valor ou a data.
pub fn salvar(
    d: &mut Dados,
    f: &Formulario,
    editando: Option<&Id>,
    novo_id: impl FnOnce() -> Id,
) -> Result<(String, NaiveDate), String> {
    let desc = f.desc.trim().to_owned();
    if desc.is_empty() {
        return Err("Escreva a descrição da conta.".into());
    }
    let valor = Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    let venc = ler_data(&f.venc).ok_or("Escreva o vencimento no formato dd/mm/aaaa.")?;
    // Configurações › Lançamentos: "Categoria obrigatória" e "Banco obrigatório"
    let obrig = |chave: &str| d.cfg.extras.get(chave).and_then(Value::as_bool) == Some(true);
    if f.cat.is_none() && obrig("obrigCat") {
        return Err("Escolha a categoria da conta.".into());
    }
    if f.banco.is_none() && obrig("obrigBanco") {
        return Err("Escolha o banco da conta.".into());
    }
    if f.partes.iter().any(|p| p.0.is_none()) {
        return Err("Falta a categoria de uma parte da divisão.".into());
    }
    if resto(&f.valor, &f.partes).is_none() {
        return Err("Confira a divisão: cada parte precisa de um valor, e a soma não pode passar do total.".into());
    }
    let partes: Vec<Value> = f
        .partes
        .iter()
        .filter_map(|(cat, t)| {
            Some(serde_json::json!({ "catId": cat.as_ref()?.as_str(), "valor": Centavos::ler(t)?.0 }))
        })
        .collect();
    if let Some(cat) = &f.cat {
        aprender(d, &desc, cat);
    }
    let obs = Some(f.obs.trim().to_owned()).filter(|o| !o.is_empty());
    let aplicar = |c: &mut Conta| {
        c.desc.clone_from(&desc);
        c.valor = valor;
        c.venc = venc;
        c.cat_id.clone_from(&f.cat);
        c.banco_id.clone_from(&f.banco);
        c.obs.clone_from(&obs);
        guardar_etiquetas(&mut c.extras, &f.tags);
        if partes.is_empty() {
            c.extras.remove("partes");
        } else {
            c.extras.insert("partes".into(), partes.clone().into());
        }
    };
    if let Some(id) = editando {
        let c = d.contas.iter_mut().find(|c| c.id == *id).ok_or("A conta não existe mais.")?;
        aplicar(c);
        acertar_desconto(c);
        Ok(("✏️ Conta atualizada".into(), venc))
    } else {
        let mut c = Conta::nova(novo_id(), desc.clone(), valor, venc);
        aplicar(&mut c);
        d.contas.push(c);
        Ok(("✅ Conta adicionada".into(), venc))
    }
}

/// Quando o valor novo chega ao cheio ou passa dele, não há mais desconto.
fn acertar_desconto(c: &mut Conta) {
    c.valor_original = c.valor_original.filter(|o| *o != c.valor);
    if economia(c) <= Centavos::ZERO {
        c.motivo_desc = None;
    }
}

/// As parcelas em aberto do bloco da conta `id`, por vencimento.
fn abertas_do_bloco<'a>(d: &'a Dados, id: &Id) -> Vec<&'a Conta> {
    let chave = d.contas.iter().find(|c| c.id == *id).map(chave_conta);
    let mut l: Vec<&Conta> = d.contas.iter().filter(|c| !c.paga && Some(chave_conta(c)) == chave).collect();
    l.sort_by_key(|c| c.venc);
    l
}

/// Edita de uma vez o bloco da conta `id`: só o que mudou entre `antes` e `f`. O nome e a categoria valem para todas as
/// parcelas (com outro nome, as pagas sairiam do bloco); o resto, só para as que faltam pagar. O vencimento é o da
/// próxima, e as outras acompanham. Devolve quantas mudaram.
///
/// # Errors
/// Texto para mostrar quando falta o nome, o valor ou a data, ou quando uma parcela dividida não cabe no valor novo.
pub fn editar_lote(d: &mut Dados, id: &Id, antes: &Formulario, f: &Formulario) -> Result<usize, String> {
    let nome = f.desc.trim().to_owned();
    if nome.is_empty() {
        return Err("Escreva a descrição da conta.".into());
    }
    let valor = (f.valor.trim() != antes.valor)
        .then(|| Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero."))
        .transpose()?;
    let venc = (f.venc != antes.venc)
        .then(|| ler_data(&f.venc).ok_or("Escreva o vencimento no formato dd/mm/aaaa."))
        .transpose()?;
    let (muda_nome, muda_cat, muda_banco) = (nome != antes.desc, f.cat != antes.cat, f.banco != antes.banco);
    let obrig = |chave: &str| d.cfg.extras.get(chave).and_then(Value::as_bool) == Some(true);
    if muda_cat && f.cat.is_none() && obrig("obrigCat") {
        return Err("Escolha a categoria da conta.".into());
    }
    if muda_banco && f.banco.is_none() && obrig("obrigBanco") {
        return Err("Escolha o banco da conta.".into());
    }
    let abertas = abertas_do_bloco(d, id);
    let Some(primeira) = abertas.first().map(|c| (chave_conta(c), c.venc)) else {
        return Err("Esta conta não tem mais parcelas em aberto.".into());
    };
    if let Some(v) = valor
        && let Some(c) = abertas.iter().find(|c| {
            let guardadas = c.extras.get("partes").and_then(Value::as_array).map_or(0, Vec::len);
            partes(c).iter().take(guardadas).map(|p| p.1).sum::<Centavos>() > v
        })
    {
        return Err(format!("{} está dividida entre categorias e a divisão não cabe nesse valor.", rotulo_parcela(c)));
    }
    let (chave, era) = primeira;
    // todas no mesmo dia do mês (ou no último, quando o mês é curto): a mudança é do dia, e não de tantos dias
    let dia = abertas.iter().map(|c| c.venc.day()).max().unwrap_or(1);
    let mensal = abertas.iter().all(|c| c.venc == dia_no_mes(AnoMes::de(c.venc), dia));
    let mover = |x: NaiveDate, novo: NaiveDate| {
        if mensal {
            let meses = (x.year() - era.year()) * 12 + x.month0().cast_signed() - era.month0().cast_signed();
            dia_no_mes(AnoMes::de(novo).somar(meses), novo.day())
        } else {
            add_dias(novo, dias(era, x))
        }
    };
    let mut n = 0;
    for c in d.contas.iter_mut().filter(|c| chave_conta(c) == chave) {
        let igual = c.clone();
        if muda_nome {
            c.desc = format!("{nome}{}", &c.desc[sem_sufixo(&c.desc).len()..]);
            if let Some(m) = c.extras.get_mut("divida") {
                m["nome"] = nome.as_str().into();
            }
        }
        if muda_cat {
            c.cat_id.clone_from(&f.cat);
        }
        if !c.paga {
            if let Some(v) = valor {
                c.valor = v;
                acertar_desconto(c);
            }
            if let Some(novo) = venc {
                c.venc = mover(c.venc, novo);
                c.extras.remove("diaCheio");
            }
            if muda_banco {
                c.banco_id.clone_from(&f.banco);
            }
            if f.tags != antes.tags {
                guardar_etiquetas(&mut c.extras, &f.tags);
            }
        }
        n += usize::from(*c != igual);
    }
    if muda_cat && let Some(cat) = &f.cat {
        aprender(d, &nome, cat);
    }
    Ok(n)
}

/// `duplicarConta`: a mesma conta no mês seguinte, em aberto, sem nota, anexos nem desconto. `None` numa fatura de
/// cartão: a do mês seguinte nasce das compras.
pub fn duplicar(d: &mut Dados, id: &Id, novo_id: Id) -> Option<NaiveDate> {
    let c = d.contas.iter().find(|c| c.id == *id && c.cartao_id.is_none())?;
    let mut n = c.clone();
    // de como foi paga, a cópia só guarda o banco
    n.extras.remove("dinheiro");
    n.extras.remove("resto");
    n.id = novo_id;
    n.paga = false;
    if let Some(o) = n.valor_original.take() {
        n.valor = o;
    }
    n.motivo_desc = None;
    n.nota = None;
    n.anexos = None;
    n.doc_fatura = None;
    n.fixa_id = None;
    n.paga_em = None;
    n.venc = comum::mes_seguinte(c.venc, &mut n.extras);
    let venc = n.venc;
    d.contas.push(n);
    Some(venc)
}

/// `excluirConta` (depois da confirmação): tira a conta e solta a linha do extrato ligada a ela.
pub fn excluir(d: &mut Dados, id: &Id) {
    d.contas.retain(|c| c.id != *id);
    soltar(d, id);
}

/// Fatura de cartão com compras: excluída, voltaria em aberto na mudança seguinte. O caminho é excluir as compras.
fn fatura_com_compras(d: &Dados, c: &Conta) -> bool {
    c.cartao_id.is_some()
        && d.compras
            .iter()
            .filter(|cp| Some(&cp.cartao_id) == c.cartao_id.as_ref())
            .any(|cp| parcelas(cp, &d.cartoes).iter().any(|p| Some(p.ym) == c.fatura))
}

/// O último lançamento com a mesma descrição (preenche banco, valor e categoria, como no original).
#[must_use]
pub fn pelo_ultimo<'a>(d: &'a Dados, desc: &str) -> Option<&'a Conta> {
    let base = |t: &str| sem_acento(sem_sufixo(t).trim());
    let alvo = base(desc);
    if alvo.is_empty() {
        return None;
    }
    d.contas.iter().filter(|c| base(&c.desc) == alvo).max_by_key(|c| c.venc)
}

/// `dataPadrao(cfg.diaVenc)`: o dia escolhido nas Configurações no mês de hoje (ou no mês aberto).
#[must_use]
pub fn data_padrao(d: &Dados, hoje: NaiveDate, mes: AnoMes) -> NaiveDate {
    let dia = d
        .cfg
        .extras
        .get("diaVenc")
        .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v > 0);
    data_no_dia(d, hoje, mes, dia)
}

/// `dataPadrao(dia)`: o dia no mês de hoje (ou no mês aberto, com `cfg.dataPadrao = "mes"`); sem dia, hoje ou o dia 1.
#[must_use]
pub fn data_no_dia(d: &Dados, hoje: NaiveDate, mes: AnoMes, dia: Option<u32>) -> NaiveDate {
    let base =
        if d.cfg.extras.get("dataPadrao").and_then(Value::as_str) == Some("mes") { mes } else { AnoMes::de(hoje) };
    let hoje_dia: u32 = hoje.format("%d").to_string().parse().unwrap_or(1);
    fc_core::data::dia_no_mes(base, dia.unwrap_or(if base == AnoMes::de(hoje) { hoje_dia } else { 1 }))
}

pub(crate) fn motivos(d: &Dados) -> Vec<String> {
    let cfg: Vec<String> = d
        .cfg
        .extras
        .get("motivos")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |l| l.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    if cfg.is_empty() { MOTIVOS_PADRAO.iter().map(|m| (*m).to_owned()).collect() } else { cfg }
}

/// O que a barra de várias pode excluir: quais, quanto somam e quantas faturas de cartão ficam.
fn a_excluir(d: &Dados, ids: &[Id]) -> (Vec<Id>, Centavos, usize) {
    let (ficam, saem): (Vec<&Conta>, Vec<&Conta>) =
        d.contas.iter().filter(|c| ids.contains(&c.id)).partition(|c| fatura_com_compras(d, c));
    (saem.iter().map(|c| c.id.clone()).collect(), saem.iter().map(|c| c.valor).sum(), ficam.len())
}

/// "Mudar categoria…" da barra de várias.
pub fn mudar_cat_varias(d: &mut Dados, ids: &[Id], cat: &Id) -> usize {
    d.contas.iter_mut().filter(|c| ids.contains(&c.id)).map(|c| c.cat_id = Some(cat.clone())).count()
}

/// O que o painel ao lado mostra de uma conta (`abrirItemPainel`).
#[derive(Debug, PartialEq, Eq)]
pub struct InfoPainel {
    pub tipo: String,
    pub titulo: String,
    pub situacao: String,
    pub linhas: Vec<(String, String)>,
    pub editavel: bool,
}

/// `abrirItemPainel` para uma conta a pagar; `None` se ela não existe mais.
#[must_use]
pub fn info_painel(d: &Dados, id: &Id, hoje: NaiveDate) -> Option<InfoPainel> {
    let c = d.contas.iter().find(|c| c.id == *id)?;
    let cartao = c.cartao_id.as_ref().and_then(|k| d.cartoes.iter().find(|x| x.id == *k));
    let st = status_conta(c, hoje, d.cfg.alerta);
    let loja = c.nota.as_ref().and_then(|n| n.loja.as_deref()).filter(|l| !l.is_empty() && *l != c.desc);
    let eco = economia(c);
    let linhas = [
        ("Vencimento", Some(comum::dia(c.venc))),
        (
            "Categoria",
            Some(match partes(c).as_slice() {
                [_] => rotulo_cat(d, c.cat_id.as_ref()).0,
                l => l
                    .iter()
                    .map(|(cat, v)| format!("{} {v}", rotulo_cat(d, cat.as_ref()).0))
                    .collect::<Vec<_>>()
                    .join("\n"),
            }),
        ),
        ("Etiquetas", Some(com_cerca(c).trim().to_owned()).filter(|t| !t.is_empty())),
        (
            if c.paga { "Paga pela conta" } else { "Pagar pela conta" },
            banco_ou_dinheiro(d, c.banco_id.as_ref(), &c.extras),
        ),
        ("Estabelecimento", loja.map(fc_core::regras::analises::nome_prod)),
        ("Desconto", (eco.0 > 0).then(|| format!("{eco} · {}", c.motivo_desc.as_deref().unwrap_or("")))),
        ("Comprovantes e nota", c.anexos.as_ref().filter(|a| !a.is_empty()).map(|a| format!("📎 {}", a.len()))),
        ("Observação", c.obs.clone().filter(|o| !o.is_empty())),
    ];
    Some(InfoPainel {
        tipo: match (cartao.is_some(), c.paga) {
            (true, _) => "Fatura do cartão",
            (_, true) => "Conta paga",
            _ => "Conta a pagar",
        }
        .into(),
        titulo: cartao.map_or_else(|| c.desc.clone(), |k| format!("Fatura {}", k.nome)),
        situacao: format!("{} {}", st.icone(), st.rotulo()),
        linhas: linhas.into_iter().filter_map(|(r, v)| v.map(|v| (r.to_owned(), v))).collect(),
        editavel: c.cartao_id.is_none(),
    })
}

/// `cfg.porPagina` (25, 50 ou 0 = todos); o original guarda número ou texto.
#[must_use]
pub fn por_pagina(d: &Dados) -> usize {
    let v = d.cfg.extras.get("porPagina");
    let n = v.and_then(Value::as_u64).or_else(|| v.and_then(Value::as_str).and_then(|s| s.parse().ok()));
    n.and_then(|n| usize::try_from(n).ok()).unwrap_or(0)
}

/// O próximo limite depois de "Mostrar mais" (o clique em `data-mais` do original).
#[must_use]
pub fn mais_um_tanto(d: &Dados, atual: usize) -> usize {
    let passo = match por_pagina(d) {
        0 => 25,
        n => n,
    };
    (if atual > 0 { atual } else { passo }) + passo
}

/// Uma parcela da prévia do cadastro em lote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcela {
    pub desc: String,
    pub venc: NaiveDate,
    pub valor: Centavos,
}

/// `fLote` (Gerar prévia): parcelas `ini..=total`, mensais, quinzenais (`rep` 1) ou semanais (`rep` 2).
///
/// # Errors
/// Texto para mostrar quando falta algum campo ou a parcela inicial passa do total.
pub fn previa_lote(
    desc: &str,
    valor: &str,
    venc: &str,
    rep: i32,
    ini: &str,
    qtd: &str,
) -> Result<Vec<Parcela>, String> {
    let nome = desc.trim();
    if nome.is_empty() {
        return Err("Escreva a descrição da conta.".into());
    }
    let valor = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    let venc = ler_data(venc).ok_or("Escreva o vencimento no formato dd/mm/aaaa.")?;
    let total: u32 = qtd.trim().parse().unwrap_or(0);
    if !(1..=480).contains(&total) {
        return Err("Escreva o total de parcelas, de 1 a 480.".into());
    }
    let ini: u32 = ini.trim().parse::<u32>().unwrap_or(1).max(1);
    if ini > total {
        return Err(format!("A parcela inicial ({ini}) não pode ser maior que o total ({total})."));
    }
    // 05/24: fica alinhado e na ordem certa
    let largura = total.to_string().len().max(2);
    Ok((0..=total - ini)
        .map(|i| {
            let data = match rep {
                1 => add_dias(venc, 15 * i64::from(i)),
                2 => add_dias(venc, 7 * i64::from(i)),
                _ => add_meses(venc, i32::try_from(i).unwrap_or(0)),
            };
            Parcela { desc: format!("{nome} ({:0largura$}/{total:0largura$})", ini + i), venc: data, valor }
        })
        .collect())
}

/// `btCriarLote`: confere as linhas da prévia (como foram editadas) e cria as contas; devolve quantas e a 1ª data.
///
/// # Errors
/// "Confira a parcela N…" na primeira linha sem descrição, data ou valor.
pub fn criar_lote(
    d: &mut Dados,
    linhas: &[(String, String, String)],
    cat: Option<&Id>,
    banco: Option<&Id>,
    mut novo_id: impl FnMut() -> Id,
) -> Result<(usize, NaiveDate), String> {
    let mut novas = Vec::with_capacity(linhas.len());
    for (i, (desc, venc, valor)) in linhas.iter().enumerate() {
        let ok =
            (!desc.trim().is_empty()).then_some(()).and(ler_data(venc)).zip(Centavos::ler(valor).filter(|v| v.0 > 0));
        let Some((venc, valor)) = ok else {
            return Err(format!("Confira a parcela {}: descrição, data e valor são obrigatórios.", i + 1));
        };
        let mut c = Conta::nova(novo_id(), desc.trim().to_owned(), valor, venc);
        c.cat_id = cat.cloned();
        c.banco_id = banco.cloned();
        novas.push(c);
    }
    let primeira = novas.first().map(|c| c.venc).ok_or("A prévia está vazia.")?;
    let n = novas.len();
    d.contas.extend(novas);
    Ok((n, primeira))
}

/// Uma linha das listas: conta a pagar (ou paga) ou entrada.
#[derive(Clone, Copy, Debug)]
pub enum Mov<'a> {
    Sai(&'a Conta),
    Entra(&'a Recebimento),
}

impl Mov<'_> {
    fn data(self) -> NaiveDate {
        match self {
            Self::Sai(c) => c.venc,
            Self::Entra(r) => r.data,
        }
    }

    fn desc(&self) -> &str {
        match self {
            Self::Sai(c) => &c.desc,
            Self::Entra(r) => r.desc.as_deref().filter(|t| !t.is_empty()).or(r.origem.as_deref()).unwrap_or(""),
        }
    }

    /// O valor com sinal: o que sai é negativo.
    fn valor(self) -> Centavos {
        match self {
            Self::Sai(c) => -c.valor,
            Self::Entra(r) => r.valor,
        }
    }

    /// Já saiu ou já entrou.
    fn feito(self) -> bool {
        match self {
            Self::Sai(c) => c.paga,
            Self::Entra(r) => r.recebido,
        }
    }

    /// O dia em que saiu ou entrou.
    fn feito_em(self) -> Option<NaiveDate> {
        match self {
            Self::Sai(c) => c.paga_em.filter(|_| c.paga),
            Self::Entra(r) => r.recebido_em(),
        }
    }
}

/// "+R$ 10,00" ou "-R$ 10,00".
fn com_sinal(v: Centavos) -> String {
    if v.0 > 0 { format!("+{v}") } else { v.to_string() }
}

/// Um grupo de linhas com título: o mês, as atrasadas de outros meses, as vencidas, uma semana…
#[derive(Debug)]
pub struct Grupo<'a> {
    pub titulo: String,
    pub vencidas: bool,
    pub linhas: Vec<Mov<'a>>,
}

/// `listaProximas`: contas em aberto (sem o filtro de situação), vencidas no topo, depois por semana.
#[must_use]
pub fn proximas<'a>(d: &'a Dados, f: &Filtros, hoje: NaiveDate) -> Vec<Grupo<'a>> {
    let sem_situacao = Filtros { situacao: Situacao::Todas, ..f.clone() };
    let mut l: Vec<&Conta> =
        d.contas.iter().filter(|c| !c.paga && passa(d, &sem_situacao, c, hoje) && combina(f, c)).collect();
    l.sort_by(|a, b| a.venc.cmp(&b.venc).then_with(|| a.desc.to_lowercase().cmp(&b.desc.to_lowercase())));
    let ini = d.cfg.extras.get("semanaInicio").and_then(Value::as_i64).unwrap_or(1);
    let semana = |v: NaiveDate| -> Option<NaiveDate> {
        (v >= hoje).then(|| add_dias(v, -(i64::from(v.weekday().num_days_from_sunday()) - ini).rem_euclid(7)))
    };
    let mut grupos: Vec<(Option<NaiveDate>, Vec<&Conta>)> = Vec::new();
    for c in l {
        let k = semana(c.venc);
        match grupos.last_mut() {
            Some((ultima, lista)) if *ultima == k => lista.push(c),
            _ => grupos.push((k, vec![c])),
        }
    }
    let br = |x: NaiveDate| comum::dia(x);
    grupos
        .into_iter()
        .map(|(k, contas)| {
            let titulo = match k {
                None => "⚠️ Vencidas".to_owned(),
                Some(k) if k <= hoje => format!("Esta semana (até {})", br(add_dias(k, 6))),
                Some(k) => format!("Semana de {} a {}", br(k), br(add_dias(k, 6))),
            };
            Grupo {
                titulo: format!("{titulo} · {}", comum::quantas(contas.len(), "conta", "contas")),
                vencidas: k.is_none(),
                linhas: contas.into_iter().map(Mov::Sai).collect(),
            }
        })
        .collect()
}

/// A vista do mês: numa lista só, por data, o que entra e o que sai. O mês é o do vencimento (ou da previsão), como nos
/// relatórios; à parte ficam o que está atrasado de outros meses (no mês de hoje) e o que foi pago ou recebido neste mês
/// e era de outro. Com busca, de todos os meses. O primeiro número é a posição do grupo do mês.
#[must_use]
pub fn do_mes<'a>(d: &'a Dados, f: &Filtros, m: AnoMes, hoje: NaiveDate) -> (usize, Vec<Grupo<'a>>) {
    let br = |m: AnoMes| format!("{}/{}", comum::mes_maiusculo(m.mes), m.ano);
    let contas = d.contas.iter().filter(|c| passa(d, f, c, hoje) && combina(f, c)).map(Mov::Sai);
    let mut todos: Vec<Mov> = contas.chain(d.receb.iter().filter(|r| passa_entrada(f, r)).map(Mov::Entra)).collect();
    todos.sort_by_cached_key(|x| (x.data(), x.desc().to_lowercase()));
    let filtrar = |quais: &dyn Fn(&Mov) -> bool| todos.iter().copied().filter(|x| quais(x)).collect::<Vec<_>>();
    let grupo = |titulo: String, vencidas, linhas: Vec<Mov<'a>>| Grupo {
        titulo: format!("{titulo} · {}", comum::quantas(linhas.len(), "lançamento", "lançamentos")),
        vencidas,
        linhas,
    };
    if !f.busca.trim().is_empty() {
        todos.reverse();
        let v = if todos.is_empty() {
            Vec::new()
        } else {
            vec![grupo("Encontrados em todos os meses".into(), false, todos)]
        };
        return (0, v);
    }
    let do_mes = |x: &Mov| mes_de(&d.cfg, x.data()) == m;
    let atrasados = filtrar(&|x| m == AnoMes::de(hoje) && !x.feito() && x.data() < hoje && !do_mes(x));
    let feitos = filtrar(&|x| x.feito() && !do_mes(x) && x.feito_em().is_some_and(|p| AnoMes::de(p) == m));
    let mut v = Vec::new();
    if !atrasados.is_empty() {
        v.push(grupo("⚠️ Em atraso, de outros meses".into(), true, atrasados));
    }
    let i = v.len();
    let l = filtrar(&do_mes);
    if !l.is_empty() {
        v.push(grupo(br(m), false, l));
    }
    if !feitos.is_empty() {
        v.push(grupo(format!("Pagos ou recebidos em {}, de outros meses", br(m)), false, feitos));
    }
    (i, v)
}

/// O que fica embaixo da lista do mês: entrou, falta receber, saiu, falta pagar e, se houver, as comissões (que ficam em
/// Minhas Vendas). Valem o banco, a categoria e a busca; o botão TUDO/ENTRADAS/A PAGAR/PAGAS só muda a lista.
#[must_use]
pub fn totais(d: &Dados, f: &Filtros, m: AnoMes, hoje: NaiveDate) -> Vec<(&'static str, Centavos, i32)> {
    let (i, grupos) = do_mes(d, &Filtros { situacao: Situacao::Todas, ..f.clone() }, m, hoje);
    let linhas = grupos.get(i).map_or(&[][..], |g| &g.linhas);
    let soma = |entra: bool, feito: bool| -> Centavos {
        linhas.iter().filter(|x| matches!(x, Mov::Entra(_)) == entra && x.feito() == feito).map(|x| x.valor()).sum()
    };
    let mut v = vec![
        ("Entrou", soma(true, true), 1),
        ("Falta receber", soma(true, false), 1),
        ("Saiu", soma(false, true), 2),
        ("Falta pagar", soma(false, false), 2),
    ];
    let comissoes: Centavos =
        receb_do_mes(d, m).into_iter().filter(|r| r.comissao == Some(true)).map(|r| r.valor).sum();
    if comissoes.0 != 0 && f.busca.trim().is_empty() {
        v.push(("Comissões (em Minhas Vendas)", comissoes, 1));
    }
    v
}

// ---------- janela ----------

#[derive(Default)]
struct Listas {
    iniciado: bool,
    cats_form: Vec<Option<Id>>,
    bancos_form: Vec<Option<Id>>,
    cats_filtro: Vec<Escolha>,
    bancos_filtro: Vec<Escolha>,
    editando: Option<Id>,
    /// Como estavam os campos ao abrir a edição do lote: só muda o que ficou diferente.
    lote: Option<Formulario>,
    /// Linhas da prévia do lote como estão escritas (descrição, vencimento, valor), com a categoria e o banco do
    /// momento em que foi gerada (como o original).
    previa: Vec<(String, String, String)>,
    previa_cat: Option<Id>,
    previa_banco: Option<Id>,
    /// Contas marcadas para a barra de ações em várias.
    sel: Vec<Id>,
    cats_massa: Vec<Id>,
    /// `limLista.contas`: quantas mostrar depois de "Mostrar mais" (0 = o `cfg.porPagina`).
    lim: usize,
}

thread_local! {
    static LISTAS: RefCell<Listas> = RefCell::new(Listas::default());
}

/// Esquece o estado da tela (outro perfil foi aberto).
pub fn reiniciar() {
    LISTAS.with(|l| *l.borrow_mut() = Listas::default());
}

/// Categorias em ordem de pai e filhas (`opcoesCats`).
pub(super) fn cats_em_ordem(d: &Dados) -> Vec<(Id, String)> {
    let topo = d.cats.iter().filter(|c| c.pai_id.as_ref().is_none_or(|p| !d.cats.iter().any(|x| x.id == *p)));
    topo.flat_map(|c| {
        std::iter::once((c.id.clone(), c.nome.clone())).chain(
            d.cats
                .iter()
                .filter(|f| f.pai_id.as_ref() == Some(&c.id))
                .map(|f| (f.id.clone(), format!("\u{a0}\u{a0}\u{a0}› {}", f.nome))),
        )
    })
    .collect()
}

/// Deixa a lista de Meu Movimento filtrada, para quem vai para ela de outra tela.
pub(super) fn filtrar(ui: &Principal, busca: &str, cat: Escolha) {
    LISTAS.with(|l| l.borrow_mut().cats_filtro = vec![Escolha::Todos, cat]);
    let ct = ui.global::<Ct>();
    ct.set_busca(busca.into());
    ct.set_f_cat(1);
    ct.set_f_banco(0);
    ct.set_f_status(0);
}

/// Próximas contas só com as vencidas (o "Pagar" do Dashboard quando são várias).
pub(super) fn so_vencidas(ui: &Principal) {
    let ct = ui.global::<Ct>();
    ct.set_busca("".into());
    ct.set_f_cat(0);
    ct.set_f_banco(0);
    ct.set_f_status(2);
    ct.invoke_filtrar();
}

fn filtros(ui: &Principal) -> Filtros {
    let ct = ui.global::<Ct>();
    let mes = ct.get_vista() == 0;
    LISTAS.with(|l| {
        let l = l.borrow();
        Filtros {
            busca: ct.get_busca().to_string(),
            cat: pegar(&l.cats_filtro, ct.get_f_cat()),
            banco: pegar(&l.bancos_filtro, ct.get_f_banco()),
            situacao: match (mes, ct.get_f_status()) {
                (true, 1) => Situacao::Entradas,
                (true, 2) => Situacao::APagar,
                (true, 3) => Situacao::Paga,
                (false, 1) => Situacao::Aberta,
                (false, 2) => Situacao::Vencida,
                _ => Situacao::Todas,
            },
        }
    })
}

fn marcada(c: &Conta) -> bool {
    LISTAS.with(|l| l.borrow().sel.contains(&c.id))
}

/// Situação para a cor e a etiqueta (`Sit` em comum.slint): 0 em aberto, 1 paga, 2 em atraso, 3 vence logo (dentro do
/// aviso das Configurações).
#[must_use]
pub fn situacao(c: &Conta, hoje: NaiveDate, alerta: u32) -> i32 {
    match status_conta(c, hoje, alerta) {
        StatusConta::Paga => 1,
        StatusConta::Vencida => 2,
        StatusConta::Vence => 3,
        StatusConta::Aberta => 0,
    }
}

fn parcela_ui(c: &Conta, hoje: NaiveDate, alerta: u32) -> ParcelaConta {
    ParcelaConta {
        id: c.id.as_str().into(),
        rotulo: rotulo_parcela(c).into(),
        venc: comum::dia(c.venc).into(),
        valor: c.valor.to_string().into(),
        sit: situacao(c, hoje, alerta),
        marcada: marcada(c),
    }
}

fn bloco_ui(d: &Dados, b: &Bloco, hoje: NaiveDate) -> BlocoConta {
    let r = b.prox;
    let unica = b.contas.len() == 1;
    let nome = if let Some(k) = &r.cartao_id {
        format!("💳 Fatura {}", d.cartoes.iter().find(|x| x.id == *k).map_or("", |x| x.nome.as_str()))
    } else {
        sem_sufixo(&r.desc).to_owned()
    };
    let pagas = b.contas.len() - b.abertas();
    let info = if unica { nome_banco(d, r.banco_id.as_ref()) } else { format!("{pagas} de {} pagas", b.contas.len()) };
    let info = format!("{info} · próxima {}", comum::dia(r.venc));
    let (prazo_txt, urgente) = prazo(r, hoje);
    let falta = Centavos(b.contas.iter().filter(|c| !c.paga).map(|c| c.valor.0).sum());
    let (cat, cat_cor) = rotulo_cat(d, r.cat_id.as_ref());
    #[allow(clippy::cast_precision_loss, reason = "contagem pequena")]
    let progresso = pagas as f32 / b.contas.len() as f32;
    BlocoConta {
        id: r.id.as_str().into(),
        nome: nome.into(),
        cat: cat.into(),
        cat_cor,
        info: info.into(),
        progresso,
        prazo: prazo_txt.into(),
        urgente,
        sit: situacao(r, hoje, d.cfg.alerta),
        valor: falta.to_string().into(),
        detalhe: if unica { SharedString::new() } else { format!("em aberto ({})", b.abertas()).into() },
        unica,
        editavel: r.cartao_id.is_none(),
        aberto: false,
        marcada: marcada(r),
        // as pagas estão na vista do mês
        parcelas: modelo(b.contas.iter().filter(|c| !c.paga).map(|c| parcela_ui(c, hoje, d.cfg.alerta)).collect()),
    }
}

/// Redesenha a tela com o estado atual (chamado pelo `telas::mostrar`).
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    ct.set_ver_info(super::config::listas::visivel(d, "contas:info"));
    ct.set_ver_prazo(super::config::listas::visivel(d, "contas:prazo"));
    let primeira = LISTAS.with(|l| !l.borrow().iniciado);
    // listas dos campos, mantendo o que estava escolhido
    let (cat_f, banco_f, fcat, fbanco, lcat, lbanco) = LISTAS.with(|l| {
        let l = l.borrow();
        (
            pegar(&l.cats_form, ct.get_cat()),
            pegar(&l.bancos_form, ct.get_banco()),
            pegar(&l.cats_filtro, ct.get_f_cat()),
            pegar(&l.bancos_filtro, ct.get_f_banco()),
            pegar(&l.cats_form, ct.get_l_cat()),
            pegar(&l.bancos_form, ct.get_l_banco()),
        )
    });
    let cats = cats_em_ordem(d);
    let bancos = bancos_para(d, None);
    let cats_form: Vec<Option<Id>> = std::iter::once(None).chain(cats.iter().map(|(id, _)| Some(id.clone()))).collect();
    let editada = LISTAS.with(|l| l.borrow().editando.clone());
    let banco_dela = d.contas.iter().find(|c| Some(&c.id) == editada.as_ref()).and_then(|c| c.banco_id.as_ref());
    let (bancos_form, nomes_bancos) = lista_bancos(d, banco_dela);
    let cats_filtro: Vec<Escolha> =
        [Escolha::Todos, Escolha::Sem].into_iter().chain(cats.iter().map(|(id, _)| Escolha::Um(id.clone()))).collect();
    let bancos_filtro: Vec<Escolha> = [Escolha::Todos, Escolha::Sem]
        .into_iter()
        .chain(bancos.iter().map(|(id, _)| Escolha::Um(id.clone())))
        .collect();
    let nomes = |primeiros: &[&str], l: &[(Id, String)]| -> ModelRc<SharedString> {
        opcoes(
            primeiros
                .iter()
                .map(|s| SharedString::from(*s))
                .chain(l.iter().map(|(_, n)| SharedString::from(n.as_str())))
                .collect(),
        )
    };
    ct.set_cats_form(nomes(&["— sem categoria —"], &cats));
    ct.set_cats_massa(nomes(&["🏷️ Mudar categoria…"], &cats));
    ct.set_bancos_form(nomes_bancos);
    ct.set_cats_filtro(nomes(&["Todas as categorias", "Sem categoria"], &cats));
    ct.set_bancos_filtro(nomes(&["Todos os bancos", "Sem banco"], &bancos));
    ct.set_cat(indice(&cats_form, &cat_f));
    ct.set_banco(indice(&bancos_form, &banco_f));
    ct.set_f_cat(indice(&cats_filtro, &fcat));
    ct.set_f_banco(indice(&bancos_filtro, &fbanco));
    ct.set_l_cat(indice(&cats_form, &lcat));
    ct.set_l_banco(indice(&bancos_form, &lbanco));
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.cats_form = cats_form;
        l.bancos_form = bancos_form;
        l.cats_filtro = cats_filtro;
        l.bancos_filtro = bancos_filtro;
        l.cats_massa = cats.iter().map(|(id, _)| id.clone()).collect();
        l.iniciado = true;
    });
    if primeira {
        limpar_form(ui, e);
        limpar_lote(ui, e);
    }
    // as abas não têm os mesmos filtros: cada uma abre em "Tudo"
    let v = vista(&e.vis, ct.get_agrupar());
    if ct.get_vista() != v {
        ct.set_vista(v);
        ct.set_f_status(0);
        LISTAS.with(|l| l.borrow_mut().lim = 0);
    }
    mostrar_lista(ui, e);
}

/// Quantas contas (ou blocos) mostrar agora; 0 = todas.
fn limite(d: &Dados) -> usize {
    match LISTAS.with(|l| l.borrow().lim) {
        0 => por_pagina(d),
        n => n,
    }
}

/// O que a lista mostra: 0 o mês (entradas e saídas), 1 as próximas contas por data, 2 as próximas agrupadas.
fn vista(vis: &str, agrupar: bool) -> i32 {
    match vis {
        "proximas" if agrupar => 2,
        "proximas" => 1,
        _ => 0,
    }
}

fn linha_conta(d: &Dados, c: &Conta, hoje: NaiveDate) -> LinhaProxima {
    let (cat, cat_cor) = rotulo_cat(d, c.cat_id.as_ref());
    let (prazo_txt, urgente) = match (c.paga, c.paga_em) {
        (true, Some(p)) => (format!("em {}", comum::dia(p)), false),
        (true, None) => ("sem a data".into(), false),
        _ => prazo(c, hoje),
    };
    let sem_lugar = if c.paga { "⚠️ sem banco" } else { "" };
    let sit = situacao(c, hoje, d.cfg.alerta);
    LinhaProxima {
        id: c.id.as_str().into(),
        desc: c.desc.as_str().into(),
        cat: cat.into(),
        cat_cor,
        banco: banco_ou_dinheiro(d, c.banco_id.as_ref(), &c.extras).unwrap_or_else(|| sem_lugar.into()).into(),
        venc: comum::dia(c.venc).into(),
        prazo: prazo_txt.into(),
        urgente,
        sit,
        sit_texto: ["Em aberto", "Paga", "Em atraso", "Vence logo"][usize::try_from(sit).unwrap_or(0)].into(),
        valor: com_sinal(-c.valor).into(),
        editavel: c.cartao_id.is_none(),
        marcada: marcada(c),
        ..LinhaProxima::default()
    }
}

fn linha_entrada(d: &Dados, r: &Recebimento, hoje: NaiveDate) -> LinhaProxima {
    let (cat, cat_cor) = super::receb::rotulo_fonte(d, r.origem.as_deref());
    let falta = dias(hoje, r.data);
    let (sit, sit_texto, prazo_txt) = match status_receb(r, hoje) {
        StatusReceb::Recebido => {
            (1, "Recebida", r.recebido_em().map_or_else(|| "sem a data".into(), |p| format!("em {}", comum::dia(p))))
        }
        StatusReceb::Atrasado => {
            (2, "Em atraso", format!("Prevista há {} dia{}", -falta, if falta < -1 { "s" } else { "" }))
        }
        StatusReceb::Previsto => (
            0,
            "A receber",
            match falta {
                0 => "Prevista para hoje".into(),
                1 => "Prevista para amanhã".into(),
                n => format!("Prevista em {n} dias"),
            },
        ),
    };
    let sem_lugar = if r.recebido { "⚠️ sem banco" } else { "" };
    LinhaProxima {
        entrada: true,
        id: r.id.as_str().into(),
        desc: Mov::Entra(r).desc().into(),
        cat: cat.into(),
        cat_cor,
        banco: banco_ou_dinheiro(d, r.banco_id.as_ref(), &r.extras).unwrap_or_else(|| sem_lugar.into()).into(),
        venc: comum::dia(r.data).into(),
        prazo: prazo_txt.into(),
        urgente: sit == 2,
        sit,
        sit_texto: sit_texto.into(),
        valor: com_sinal(r.valor).into(),
        editavel: true,
        ..LinhaProxima::default()
    }
}

/// As linhas do mês e das próximas contas; `total`, o texto e a soma da última linha (só nas próximas).
/// A categoria mais comprida da lista: as etiquetas ficam todas da largura dela.
fn largo_cat<'a>(ct: &Ct, cats: impl Iterator<Item = &'a SharedString>) {
    ct.set_largo_cat(cats.max_by_key(|c| c.chars().count()).cloned().unwrap_or_default());
}

fn mostrar_linhas(ui: &Principal, e: &AppEstado, grupos: &[Grupo], total: Option<(&str, Centavos)>) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    let todas: usize = grupos.iter().map(|g| g.linhas.len()).sum();
    let mut sobra = match limite(d) {
        0 => usize::MAX,
        n => n,
    };
    let mut linhas = Vec::new();
    let mut n = 0;
    for g in grupos {
        if sobra == 0 {
            break;
        }
        let ver = &g.linhas[..g.linhas.len().min(sobra)];
        sobra -= ver.len();
        // o título diz quantas são ao todo: a soma também é a de todas, mesmo com parte da lista por mostrar. No mês, o que
        // entra e o que sai têm os totais embaixo
        let soma: Centavos = g.linhas.iter().map(|x| x.valor()).sum();
        linhas.push(LinhaProxima {
            titulo: g.titulo.as_str().into(),
            vencidas: g.vencidas,
            valor: if total.is_some() { com_sinal(soma).into() } else { SharedString::new() },
            ..LinhaProxima::default()
        });
        linhas.extend(ver.iter().map(|x| match x {
            Mov::Sai(c) => linha_conta(d, c, e.hoje),
            Mov::Entra(r) => linha_entrada(d, r, e.hoje),
        }));
        n += ver.len();
    }
    largo_cat(&ct, linhas.iter().map(|l| &l.cat));
    ct.set_proximas(modelo(linhas));
    let mostrando = if n < todas { format!(" (mostrando {n})") } else { String::new() };
    let (rotulo, valor) =
        total.filter(|_| todas > 0).map_or_default(|(rotulo, v)| (format!("{rotulo}{mostrando}"), com_sinal(v)));
    ct.set_total_proximas(rotulo.into());
    ct.set_total_proximas_valor(valor.into());
    ct.set_mais(if n < todas { format!("Mostrar mais ({})", todas - n) } else { String::new() }.into());
    ct.set_blocos(modelo(Vec::new()));
    let vazio = match (grupos.is_empty(), total.is_some(), d.contas.is_empty() && d.receb.is_empty()) {
        (false, ..) => "",
        (_, _, true) => "Nada lançado ainda. Clique em “Entrada” ou em “Saída” para começar.",
        (_, false, _) => "Nenhum lançamento neste mês com esses filtros.",
        _ => "Nenhuma conta em aberto com esses filtros.",
    };
    ct.set_vazio(vazio.into());
    ct.set_rodape(SharedString::new());
}

/// Redesenha o painel ao lado com a conta aberta (ou fecha, se ela sumiu).
pub(super) fn mostrar_painel(ui: &Principal, e: &AppEstado) {
    let ct = ui.global::<Ct>();
    let id = ct.get_painel_id();
    if id.is_empty() {
        return;
    }
    let id = Id(id.to_string());
    let c = e.dados.contas.iter().find(|c| c.id == id);
    let (Some(info), Some(c)) = (info_painel(&e.dados, &id, e.hoje), c) else {
        ct.set_painel_id(SharedString::new());
        return;
    };
    let (prazo_txt, urgente) = prazo(c, e.hoje);
    ct.set_painel_tipo(info.tipo.into());
    ct.set_painel_titulo(info.titulo.into());
    ct.set_painel_valor(c.valor.to_string().into());
    ct.set_painel_sit(info.situacao.into());
    ct.set_painel_prazo(if c.paga { String::new() } else { prazo_txt }.into());
    ct.set_painel_urgente(urgente);
    ct.set_painel_paga(c.paga);
    ct.set_painel_pago_em(c.paga_em.map_or_else(String::new, data_br).into());
    let (nomes, onde): (Vec<String>, Vec<_>) = pagar::lugares(&e.dados, c.banco_id.as_ref(), false).into_iter().unzip();
    ct.set_painel_lugares(opcoes(nomes.into_iter().map(Into::into).collect()));
    ct.set_painel_lugar(indice(&onde, &lugar(c.banco_id.as_ref(), &c.extras)));
    ct.set_painel_editavel(info.editavel);
    ct.set_painel_arquivos(modelo(
        c.anexos
            .iter()
            .flatten()
            .map(|a| LinhaPainel { rotulo: a.id.as_str().into(), valor: a.nome.as_deref().unwrap_or("arquivo").into() })
            .collect(),
    ));
    ct.set_painel_linhas(modelo(
        info.linhas.into_iter().map(|(r, v)| LinhaPainel { rotulo: r.into(), valor: v.into() }).collect(),
    ));
}

/// A barra de várias. O que o filtro escondeu deixa de estar marcado: senão seria pago ou excluído sem ninguém ver.
fn mostrar_massa(ui: &Principal, d: &Dados, f: &Filtros, (mes, hoje): (AnoMes, NaiveDate)) {
    let contas = |grupos: Vec<Grupo<'_>>| -> Vec<Id> {
        let linhas = grupos.into_iter().flat_map(|g| g.linhas);
        linhas.filter_map(|x| if let Mov::Sai(c) = x { (!c.paga).then(|| c.id.clone()) } else { None }).collect()
    };
    let visiveis: Vec<Id> = match ui.global::<Ct>().get_vista() {
        0 => contas(do_mes(d, f, mes, hoje).1),
        1 => contas(proximas(d, f, hoje)),
        _ => {
            let todas = blocos(d, f, hoje).0.into_iter().flat_map(|b| b.contas);
            todas.filter(|c| !c.paga).map(|c| c.id.clone()).collect()
        }
    };
    let texto = LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.sel.retain(|id| visiveis.contains(id));
        let soma: i64 = d.contas.iter().filter(|c| l.sel.contains(&c.id)).map(|c| c.valor.0).sum();
        if l.sel.is_empty() { String::new() } else { format!("{} marcada(s) · {}", l.sel.len(), Centavos(soma)) }
    });
    ui.global::<Ct>().set_massa(texto.into());
}

fn mostrar_lista(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    let f = filtros(ui);
    mostrar_massa(ui, d, &f, (e.mes, e.hoje));
    mostrar_painel(ui, e);
    let vista = ct.get_vista();
    if vista == 0 {
        ct.set_totais(modelo(
            totais(d, &f, e.mes, e.hoje)
                .into_iter()
                .map(|(rotulo, v, tom)| Resumo {
                    rotulo: rotulo.into(),
                    valor: com_sinal(v).into(),
                    tom: if v.0 == 0 { 0 } else { tom },
                    ..Resumo::default()
                })
                .collect(),
        ));
        return mostrar_linhas(ui, e, &do_mes(d, &f, e.mes, e.hoje).1, None);
    }
    if vista == 1 {
        let grupos = proximas(d, &f, e.hoje);
        let soma = grupos.iter().flat_map(|g| &g.linhas).map(|x| x.valor()).sum();
        return mostrar_linhas(ui, e, &grupos, Some(("Total em aberto", soma)));
    }
    ct.set_proximas(modelo(Vec::new()));
    ct.set_total_proximas(SharedString::new());
    // blocos abertos continuam abertos depois de pagar ou filtrar (pelo id de qualquer parcela)
    let abertos: Vec<SharedString> = ct
        .get_blocos()
        .iter()
        .filter(|b| b.aberto)
        .flat_map(|b| b.parcelas.iter().map(|p| p.id).collect::<Vec<_>>())
        .collect();
    let (mut lista, quitadas) = blocos(d, &f, e.hoje);
    let resto = match limite(d) {
        0 => 0,
        n => lista.len().saturating_sub(n),
    };
    lista.truncate(lista.len() - resto);
    ct.set_mais(if resto > 0 { format!("Mostrar mais ({resto})") } else { String::new() }.into());
    let abrir_tudo = !f.busca.trim().is_empty();
    ct.set_blocos(modelo(
        lista
            .iter()
            .map(|b| {
                let ui_b = bloco_ui(d, b, e.hoje);
                let aberto = !ui_b.unica
                    && (abrir_tudo || b.contas.iter().any(|c| abertos.iter().any(|a| a.as_str() == c.id.as_str())));
                BlocoConta { aberto, ..ui_b }
            })
            .collect(),
    ));
    let vazio = match (lista.is_empty(), d.contas.is_empty()) {
        (false, _) => "",
        (true, true) => "Nenhuma conta ainda. Clique em “Saída” para lançar a primeira.",
        (true, false) => "Nenhuma conta com esses filtros.",
    };
    ct.set_vazio(vazio.into());
    let rodape = if quitadas > 0 {
        format!("{quitadas} conta(s) já quitada(s): veja em “Entradas e saídas”.")
    } else {
        String::new()
    };
    ct.set_rodape(rodape.into());
}

fn limpar_form(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.editando = None;
        l.lote = None;
        let cat_padrao =
            d.cfg.extras.get("catPadrao").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| Id(s.to_owned()));
        ct.set_cat(indice(&l.cats_form, &cat_padrao));
        ct.set_banco(indice(&l.bancos_form, &banco_padrao(&d.cfg, &d.bancos, None)));
    });
    ct.set_desc(SharedString::new());
    ct.set_valor(SharedString::new());
    ct.set_boleto(SharedString::new());
    ct.set_obs(SharedString::new());
    ct.set_tags(SharedString::new());
    ct.set_partes(modelo(Vec::new()));
    mostrar_resto(ui);
    ct.set_venc(data_br(data_padrao(d, e.hoje, e.mes)).into());
    ct.set_editando(SharedString::new());
    ct.set_ja_paga(false);
}

/// O que foi escrito na busca ("mercado 85,90 nubank ontem"), na janela de lançar, para conferir e salvar.
pub fn abrir_frase(ui: &Principal, e: &AppEstado, f: &super::frase::Frase) {
    let ult = pelo_ultimo(&e.dados, &f.desc);
    let cat = ult.and_then(|c| c.cat_id.clone()).or_else(|| sugerir_cat(&e.dados, &f.desc));
    let banco = f.banco.clone().or_else(|| ult.and_then(|c| c.banco_id.clone()));
    abrir_nova(
        ui,
        e,
        &Cadastrada { nome: f.desc.clone(), valor: f.valor, cat_id: cat, banco_id: banco, ..Default::default() },
        f.quando,
    );
    ui.global::<Ct>().set_ja_paga(f.quando <= e.hoje);
}

/// A conta nova já preenchida (o lançamento de uma assinatura), por cima da tela que estiver aberta.
pub fn abrir_nova(ui: &Principal, e: &AppEstado, a: &Cadastrada, quando: NaiveDate) {
    mostrar(ui, e);
    preencher_nova(ui, e, &a.nome, a.cat_id.as_ref(), a.banco_id.as_ref());
    let ct = ui.global::<Ct>();
    ct.set_modo(0);
    ct.set_valor(a.valor.numero().into());
    ct.set_venc(data_br(quando).into());
    ui.global::<crate::Form>().set_aberto("contas".into());
}

/// Um ⚡ favorito sem valor: a conta nova já com a descrição, a categoria, o banco e o vencimento hoje.
pub fn preencher_nova(ui: &Principal, e: &AppEstado, desc: &str, cat: Option<&Id>, banco: Option<&Id>) {
    limpar_form(ui, e);
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        if cat.is_some() {
            ct.set_cat(indice(&l.cats_form, &cat.cloned()));
        }
        if banco.is_some() {
            ct.set_banco(indice(&l.bancos_form, &banco.cloned()));
        }
    });
    ct.set_desc(desc.into());
    ct.set_venc(data_br(e.hoje).into());
}

fn limpar_lote(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        let cat_padrao =
            d.cfg.extras.get("catPadrao").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| Id(s.to_owned()));
        ct.set_l_cat(indice(&l.cats_form, &cat_padrao));
        ct.set_l_banco(indice(&l.bancos_form, &banco_padrao(&d.cfg, &d.bancos, None)));
    });
    ct.set_l_desc(SharedString::new());
    ct.set_l_valor(SharedString::new());
    ct.set_l_venc(data_br(data_padrao(d, e.hoje, e.mes)).into());
    ct.set_l_rep(0);
    ct.set_l_ini("1".into());
    ct.set_l_qtd("12".into());
}

fn mostrar_previa(ui: &Principal) {
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        ct.set_previa(modelo(
            l.previa
                .iter()
                .map(|(desc, venc, valor)| ItemPrevia { desc: desc.into(), venc: venc.into(), valor: valor.into() })
                .collect(),
        ));
        let total: i64 = l.previa.iter().filter_map(|(_, _, v)| Centavos::ler(v)).map(|v| v.0).sum();
        ct.set_previa_total(Centavos(total).to_string().into());
    });
}

fn ao_gerar_previa(ui: &Principal, _e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    match previa_lote(
        &ct.get_l_desc(),
        &ct.get_l_valor(),
        &ct.get_l_venc(),
        ct.get_l_rep(),
        &ct.get_l_ini(),
        &ct.get_l_qtd(),
    ) {
        Ok(parcelas) => {
            LISTAS.with(|l| {
                let mut l = l.borrow_mut();
                l.previa = parcelas.into_iter().map(|p| (p.desc, data_br(p.venc), p.valor.numero())).collect();
                l.previa_cat = pegar(&l.cats_form, ct.get_l_cat());
                l.previa_banco = pegar(&l.bancos_form, ct.get_l_banco());
            });
            mostrar_previa(ui);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

fn ao_criar_lote(ui: &Principal, e: &mut AppEstado) {
    let (linhas, cat, banco) = LISTAS.with(|l| {
        let l = l.borrow();
        (l.previa.clone(), l.previa_cat.clone(), l.previa_banco.clone())
    });
    match criar_lote(&mut e.dados, &linhas, cat.as_ref(), banco.as_ref(), crate::acesso::novo_id) {
        Ok((n, venc)) => {
            servicos::fechar_form(ui);
            servicos::avisar(ui, &format!("✅ {n} conta(s) criada(s)"));
            e.mes = mes_de(&e.dados.cfg, venc);
            LISTAS.with(|l| l.borrow_mut().previa.clear());
            mostrar_previa(ui);
            limpar_lote(ui, e);
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

fn formulario(ui: &Principal) -> Formulario {
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        Formulario {
            desc: ct.get_desc().into(),
            valor: ct.get_valor().into(),
            venc: ct.get_venc().into(),
            cat: pegar(&l.cats_form, ct.get_cat()),
            banco: pegar(&l.bancos_form, ct.get_banco()),
            obs: ct.get_obs().into(),
            tags: ct.get_tags().into(),
            partes: ct.get_partes().iter().map(|p| (pegar(&l.cats_form, p.cat), p.valor.into())).collect(),
        }
    })
}

/// Quanto sobra para a categoria de cima, enquanto se divide a conta.
fn mostrar_resto(ui: &Principal) {
    let ct = ui.global::<Ct>();
    let partes: Vec<(Option<Id>, String)> = ct.get_partes().iter().map(|p| (None, p.valor.into())).collect();
    ct.set_resto(resto(&ct.get_valor(), &partes).map_or_default(|v| v.to_string().into()));
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let f = formulario(ui);
    let editando = LISTAS.with(|l| l.borrow().editando.clone());
    let id = crate::acesso::novo_id();
    let ja_paga = editando.is_none() && ui.global::<Ct>().get_ja_paga();
    match salvar(&mut e.dados, &f, editando.as_ref(), || id.clone()) {
        Ok((aviso, venc)) => {
            servicos::fechar_form(ui);
            let paga = ja_paga && pagar_no_dia(&mut e.dados, &id);
            servicos::avisar(ui, if paga { "✅ Conta lançada e paga" } else { &aviso });
            e.mes = mes_de(&e.dados.cfg, venc);
            limpar_form(ui, e);
            gravar(ui, e);
            if ja_paga && !paga {
                // sem banco escolhido: a janela de pagar pergunta de onde saiu
                super::pagar::abrir(ui, e, super::pagar::Alvo::Conta(id));
            }
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// "Já paguei nesse dia": paga a conta nova pelo valor e no dia dela. `false` se falta o banco.
pub(super) fn pagar_no_dia(d: &mut Dados, id: &Id) -> bool {
    let Some(c) = d.contas.iter().find(|c| c.id == *id) else { return false };
    let Some(banco) = c.banco_id.clone() else { return false };
    let quanto = (c.valor, c.venc);
    pagamento::pagar(d, id, quanto, &Lugar::Banco(banco), Diferenca::FaltaPagar, crate::acesso::novo_id)
}

/// Saiu do campo Descrição: preenche pelo último lançamento igual ou sugere a categoria.
fn ao_sair_da_desc(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    if LISTAS.with(|l| l.borrow().editando.is_some()) {
        return;
    }
    let desc = ct.get_desc();
    let mut feito = Vec::new();
    if let Some(ult) = pelo_ultimo(&e.dados, &desc) {
        LISTAS.with(|l| {
            let l = l.borrow();
            if ct.get_banco() == 0 && ult.banco_id.as_ref().is_some_and(|b| l.bancos_form.contains(&Some(b.clone()))) {
                ct.set_banco(indice(&l.bancos_form, &ult.banco_id));
                feito.push("banco");
            }
            if ct.get_valor().trim().is_empty() {
                ct.set_valor(ult.valor_original.unwrap_or(ult.valor).numero().into());
                feito.push("valor");
            }
            if ct.get_cat() == 0 && ult.cat_id.is_some() {
                ct.set_cat(indice(&l.cats_form, &ult.cat_id));
                feito.push("categoria");
            }
        });
    }
    if !feito.is_empty() {
        servicos::avisar(ui, &format!("🕘 Preenchido pelo último lançamento: {}", feito.join(", ")));
    } else if ct.get_cat() == 0
        && let Some(s) = sugerir_cat(&e.dados, &desc)
    {
        LISTAS.with(|l| ct.set_cat(indice(&l.borrow().cats_form, &Some(s.clone()))));
        let nome = e.dados.cats.iter().find(|c| c.id == s).map_or_else(String::new, |c| c.nome.clone());
        servicos::avisar(ui, &format!("🏷️ Categoria sugerida: {nome}"));
    }
}

fn ao_mudar_cat(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        if l.editando.is_some() {
            return;
        }
        let cat: Option<Id> = pegar(&l.cats_form, ct.get_cat());
        let da_cat = cat
            .as_ref()
            .and_then(|c| e.dados.cfg.extras.get("bancoCat")?.get(c.as_str())?.as_str().map(|b| Id(b.to_owned())));
        if let Some(b) = da_cat.filter(|b| l.bancos_form.contains(&Some(b.clone()))) {
            ct.set_banco(indice(&l.bancos_form, &Some(b)));
        }
    });
}

fn ao_colar_boleto(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    let txt = ct.get_boleto();
    let Some(b) = fc_import::boleto::ler_boleto(&txt, e.hoje) else { return };
    if !fc_import::boleto::confere(&txt) {
        // uma guia (começa com 8) tem 48 números: com 47, ainda falta um
        if !txt.trim_start().starts_with('8') || txt.chars().filter(char::is_ascii_digit).count() == 48 {
            servicos::avisar(ui, "⚠️ Um número da linha do boleto está errado. Confira com o papel ou cole de novo.");
        }
        return;
    }
    if let Some(v) = b.valor {
        ct.set_valor(v.numero().into());
    }
    let venc = b.venc.as_deref().and_then(ler_data);
    if let Some(v) = venc {
        ct.set_venc(data_br(v).into());
    }
    if ct.get_obs().trim().is_empty() {
        ct.set_obs(format!("Boleto: {}", txt.chars().filter(char::is_ascii_digit).collect::<String>()).into());
    }
    let valor = b.valor.map_or_else(|| "valor não informado".to_owned(), |v| v.to_string());
    let quando = venc.map_or_else(String::new, |v| format!(" · vence {}", comum::dia(v)));
    servicos::avisar(ui, &format!("🧾 Boleto lido: {valor}{quando}"));
}

pub(super) fn ao_editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(c) = e.dados.contas.iter().find(|c| c.id == id) else { return };
    let ct = ui.global::<Ct>();
    // a lista de bancos passa a ter o dela, mesmo encerrado
    LISTAS.with(|l| l.borrow_mut().editando = Some(id));
    mostrar(ui, e);
    ct.set_desc(c.desc.as_str().into());
    ct.set_valor(c.valor.numero().into());
    ct.set_venc(data_br(c.venc).into());
    ct.set_obs(c.obs.as_deref().unwrap_or("").into());
    ct.set_tags(etiquetas(&c.extras).join(", ").into());
    ct.set_boleto(SharedString::new());
    LISTAS.with(|l| {
        let l = l.borrow();
        ct.set_cat(indice(&l.cats_form, &c.cat_id));
        ct.set_banco(indice(&l.bancos_form, &c.banco_id));
        // a última é o resto, que fica na categoria de cima
        let guardadas = c.extras.get("partes").and_then(Value::as_array).map_or(0, Vec::len);
        ct.set_partes(modelo(
            partes(c)
                .iter()
                .take(guardadas)
                .map(|(cat, v)| ParteConta { cat: indice(&l.cats_form, cat), valor: v.numero().into() })
                .collect(),
        ));
    });
    mostrar_resto(ui);
    ct.set_editando(format!("✏️ Editando: {}", c.desc).into());
    ui.global::<crate::Form>().set_aberto("contas".into());
}

/// O lápis de um bloco: a mesma janela, com o que vale para todas as parcelas.
fn ao_editar_lote(ui: &Principal, e: &mut AppEstado, id: Id) {
    let l: Vec<Conta> = abertas_do_bloco(&e.dados, &id).into_iter().cloned().collect();
    let (Some(a), Some(z)) = (l.first(), l.last()) else { return };
    ao_editar(ui, e, id);
    let ct = ui.global::<Ct>();
    let nome = sem_sufixo(&a.desc);
    let iguais = l.iter().all(|c| c.valor == a.valor);
    ct.set_desc(nome.into());
    if !iguais {
        ct.set_valor(SharedString::new());
    }
    ct.set_editando(format!("✏️ Editando em lote: {nome}").into());
    ct.set_lote_info(
        format!(
            "{} em aberto, {}.{}",
            comum::quantas(l.len(), "parcela", "parcelas"),
            if l.len() == 1 {
                format!("com vencimento em {}", data_br(a.venc))
            } else {
                format!("de {} a {}", data_br(a.venc), data_br(z.venc))
            },
            if iguais { "" } else { " Os valores são diferentes: em branco, cada uma fica com o seu." }
        )
        .into(),
    );
    let antes = formulario(ui);
    LISTAS.with(|l| l.borrow_mut().lote = Some(antes));
    ui.global::<crate::Form>().set_aberto("lote".into());
}

fn ao_salvar_lote(ui: &Principal, estado: &Estado) {
    let Some((id, antes)) = LISTAS.with(|l| {
        let l = l.borrow();
        l.editando.clone().zip(l.lote.clone())
    }) else {
        return;
    };
    let f = formulario(ui);
    let mut feito = Ok(0);
    let mudou = com_desfazer(ui, estado, |d, _| {
        feito = editar_lote(d, &id, &antes, &f);
        let n = feito.as_ref().ok().filter(|n| **n > 0)?;
        Some(format!("✏️ {} de uma vez", comum::quantas(*n, "parcela alterada", "parcelas alteradas")))
    });
    if let Err(erro) = feito {
        return servicos::erro_form(ui, &erro);
    }
    servicos::fechar_form(ui);
    limpar_form(ui, &estado.borrow());
    if !mudou {
        servicos::avisar(ui, "Nada foi alterado.");
    }
}

pub(super) fn ao_excluir(ui: &Principal, estado: &Estado, id: Id) {
    let e = estado.borrow();
    let Some(c) = e.dados.contas.iter().find(|c| c.id == id) else { return };
    if fatura_com_compras(&e.dados, c) {
        servicos::avisar(
            ui,
            "Esta é a fatura do cartão: ela some sozinha quando não tiver compras. Exclua as compras na tela 💳 Cartões de crédito.",
        );
        return;
    }
    let n = c.anexos.as_ref().map_or(0, Vec::len);
    let anexos =
        if n > 0 { format!(" Os {n} comprovante(s) anexado(s) também serão apagados.") } else { String::new() };
    drop(e);
    let (fraca, est) = (ui.as_weak(), estado.clone());
    super::comum::confirmar_exclusao(ui, &format!("Excluir esta conta?{anexos}"), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        excluir(&mut e.dados, &id);
        servicos::avisar(&ui, "🗑️ Conta excluída");
        gravar(&ui, &mut e);
    });
}

fn ligar_massa(ui: &Principal, estado: &Estado) {
    let ct = ui.global::<Ct>();
    let fraca = ui.as_weak();
    let est = estado.clone();
    ct.on_marcar(move |id, sim| {
        let Some(ui) = fraca.upgrade() else { return };
        LISTAS.with(|l| {
            let mut l = l.borrow_mut();
            let id = Id(id.to_string());
            l.sel.retain(|x| *x != id);
            if sim {
                l.sel.push(id);
            }
        });
        mostrar_lista(&ui, &est.borrow());
    });
    let marcadas = || LISTAS.with(|l| l.borrow().sel.clone());
    let desmarcar = || LISTAS.with(|l| l.borrow_mut().sel.clear());
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_pagar(move || {
        if let Some(ui) = fraca.upgrade() {
            pagar::abrir(&ui, &est.borrow(), Alvo::Varias(marcadas()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_excluir(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (ids, soma, faturas) = a_excluir(&est.borrow().dados, &marcadas());
        let ficam = if faturas > 0 {
            format!(" {faturas} fatura(s) de cartão com compras ficam: exclua as compras em 💳 Cartões de crédito.")
        } else {
            String::new()
        };
        if ids.is_empty() {
            return servicos::avisar(&ui, ficam.trim_start());
        }
        let (fraca, est) = (fraca.clone(), est.clone());
        servicos::confirmar(&ui, &format!("Excluir {} conta(s), que somam {soma}?{ficam}", ids.len()), move || {
            let Some(ui) = fraca.upgrade() else { return };
            desmarcar();
            com_desfazer(&ui, &est, |d, _| {
                for id in &ids {
                    excluir(d, id);
                }
                Some(format!("🗑️ {} conta(s) excluída(s)", ids.len()))
            });
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_duplicar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let ids = marcadas();
        let feito = com_desfazer(&ui, &est, |d, _| {
            let n = ids.iter().filter_map(|id| duplicar(d, id, crate::acesso::novo_id())).count();
            let faturas = ids.len() - n;
            let fora =
                if faturas > 0 { format!(" · {faturas} fatura(s) de cartão não se copiam") } else { String::new() };
            (n > 0).then(|| format!("📋 {n} conta(s) copiada(s) para o mês seguinte{fora}"))
        });
        if feito {
            desmarcar();
            mostrar_lista(&ui, &est.borrow());
        } else {
            servicos::avisar(&ui, "A fatura do mês seguinte nasce das compras: não se copia.");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_cat(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(cat) =
            LISTAS.with(|l| usize::try_from(i - 1).ok().and_then(|i| l.borrow().cats_massa.get(i).cloned()))
        else {
            return;
        };
        let ids = marcadas();
        desmarcar();
        com_desfazer(&ui, &est, |d, _| {
            Some(format!("🏷️ Categoria mudada em {} conta(s)", mudar_cat_varias(d, &ids, &cat)))
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_limpar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        LISTAS.with(|l| l.borrow_mut().sel.clear());
        mostrar_lista(&ui, &est.borrow());
    });
}

/// Liga os callbacks do global `Ct`.
#[allow(clippy::too_many_lines, reason = "um callback por ação da tela, em sequência")]
pub fn ligar(ui: &Principal, estado: &Estado) {
    let ct = ui.global::<Ct>();
    let com = |f: fn(&Principal, &mut AppEstado)| comum::com(ui, estado, f);
    let com_id = |f: fn(&Principal, &mut AppEstado, Id)| comum::com_id(ui, estado, f);
    let com_indice = |f: fn(&Principal, usize)| {
        let fraca = ui.as_weak();
        move |i: i32| {
            if let (Some(ui), Ok(i)) = (fraca.upgrade(), usize::try_from(i)) {
                f(&ui, i);
            }
        }
    };
    ct.on_filtrar(com(|ui, e| {
        LISTAS.with(|l| l.borrow_mut().lim = 0);
        mostrar_lista(ui, e);
    }));
    ct.on_mudar_vista(com(|ui, e| mostrar(ui, e)));
    ct.on_mostrar_mais(com(|ui, e| {
        LISTAS.with(|l| {
            let mut l = l.borrow_mut();
            l.lim = mais_um_tanto(&e.dados, l.lim);
        });
        mostrar_lista(ui, e);
    }));
    ct.on_cancelar(com(|ui, e| {
        limpar_form(ui, e);
        mostrar(ui, e);
    }));
    ct.on_salvar(com(ao_salvar));
    ct.on_partes_mudaram(com(|ui, _| mostrar_resto(ui)));
    ct.on_mais_parte(com(|ui, _| {
        let ct = ui.global::<Ct>();
        ct.set_partes(modelo(ct.get_partes().iter().chain([ParteConta::default()]).collect()));
        mostrar_resto(ui);
    }));
    let fraca = ui.as_weak();
    ct.on_tirar_parte(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let ct = ui.global::<Ct>();
        let todas = ct.get_partes();
        let ficam = todas.iter().enumerate().filter(|(n, _)| i32::try_from(*n) != Ok(i));
        ct.set_partes(modelo(ficam.map(|p| p.1).collect()));
        mostrar_resto(&ui);
    });
    ct.on_desc_pronta(com(ao_sair_da_desc));
    ct.on_cat_mudou(com(ao_mudar_cat));
    ct.on_boleto_mudou(com(ao_colar_boleto));
    ct.on_editar(com_id(ao_editar));
    ct.on_editar_lote(com_id(ao_editar_lote));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_salvar_lote(move || {
        if let Some(ui) = fraca.upgrade() {
            ao_salvar_lote(&ui, &est);
        }
    });
    ct.on_duplicar(com_id(|ui, e, id| {
        if let Some(venc) = duplicar(&mut e.dados, &id, crate::acesso::novo_id()) {
            servicos::avisar(ui, &format!("📋 Copiada para {} — ajuste o valor se mudar", comum::dia(venc)));
            gravar(ui, e);
        }
    }));
    ct.on_transferencia(com_id(|ui, e, id| super::transferir::abrir_no_lugar(ui, e, &id)));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_abrir_arquivo(move |id| {
        if let Some(ui) = fraca.upgrade() {
            super::comprovante::abrir(&ui, &est, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            ao_excluir(&ui, &est, Id(id.to_string()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_pagar(move |id| {
        if let Some(ui) = fraca.upgrade() {
            pagar::ao_pagar(&ui, &est, Id(id.to_string()));
        }
    });
    ligar_massa(ui, estado);
    ct.on_abrir(com_id(|ui, e, id| {
        // um painel por vez: o de uma entrada fecha
        ui.global::<crate::Rb>().set_painel_id(SharedString::new());
        ui.global::<Ct>().set_painel_id(id.as_str().into());
        mostrar_painel(ui, e);
    }));
    ct.on_mudar_pago_em(com(super::pagas::ao_mudar_data));
    ct.on_mudar_lugar(com(super::pagas::ao_mudar_lugar));
    ct.on_fechar_painel(com(|ui, _| ui.global::<Ct>().set_painel_id(SharedString::new())));
    ct.on_gerar_previa(com(ao_gerar_previa));
    ct.on_criar_lote(com(ao_criar_lote));
    ct.on_cancelar_lote(com(|ui, _| {
        LISTAS.with(|l| l.borrow_mut().previa.clear());
        mostrar_previa(ui);
    }));
    ct.on_tirar_previa(com_indice(|ui, i| {
        LISTAS.with(|l| {
            let mut l = l.borrow_mut();
            if i < l.previa.len() {
                l.previa.remove(i);
            }
        });
        mostrar_previa(ui);
    }));
    let fraca = ui.as_weak();
    ct.on_previa_mudou(move |i, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        // só guarda o texto: redesenhar a lista a cada tecla tiraria o cursor do campo
        LISTAS.with(|l| {
            let mut l = l.borrow_mut();
            if let Some(linha) = usize::try_from(i).ok().and_then(|i| l.previa.get_mut(i)) {
                match campo.as_str() {
                    "desc" => linha.0 = texto.into(),
                    "venc" => linha.1 = texto.into(),
                    _ => linha.2 = texto.into(),
                }
            }
            let total: i64 = l.previa.iter().filter_map(|(_, _, v)| Centavos::ler(v)).map(|v| v.0).sum();
            ui.global::<Ct>().set_previa_total(Centavos(total).to_string().into());
        });
    });
    ct.on_l_desc_pronta(com(|ui, e| {
        let ct = ui.global::<Ct>();
        if ct.get_l_cat() != 0 {
            return;
        }
        if let Some(s) = sugerir_cat(&e.dados, &ct.get_l_desc()) {
            LISTAS.with(|l| ct.set_l_cat(indice(&l.borrow().cats_form, &Some(s.clone()))));
            let nome = e.dados.cats.iter().find(|c| c.id == s).map_or_else(String::new, |c| c.nome.clone());
            servicos::avisar(ui, &format!("🏷️ Categoria sugerida: {nome}"));
        }
    }));
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn conta(id: &str, desc: &str, valor: i64, venc: &str, paga: bool) -> Conta {
        let mut c = Conta::nova(Id(id.into()), desc.into(), Centavos(valor), d(venc));
        c.paga = paga;
        c
    }

    /// Paga com desconto.
    fn paga_por(c: &mut Conta, valor: i64, motivo: &str, em: &str) {
        (c.paga, c.paga_em) = (true, Some(d(em)));
        (c.valor_original, c.motivo_desc) = (Some(c.valor), Some(motivo.into()));
        c.valor = Centavos(valor);
    }

    #[test]
    fn categoria_e_banco_obrigatorios_pelas_configuracoes() {
        let mut dados = Dados::default();
        let f = Formulario {
            desc: "Luz".into(),
            valor: "100,00".into(),
            venc: "10/12/2026".into(),
            ..Formulario::default()
        };
        dados.cfg.extras.insert("obrigCat".into(), Value::Bool(true));
        assert_eq!(salvar(&mut dados, &f, None, || Id("1".into())).unwrap_err(), "Escolha a categoria da conta.");
        let com_cat = Formulario { cat: Some(Id("c".into())), ..f.clone() };
        dados.cfg.extras.insert("obrigBanco".into(), Value::Bool(true));
        assert_eq!(salvar(&mut dados, &com_cat, None, || Id("1".into())).unwrap_err(), "Escolha o banco da conta.");
        dados.cfg.extras.clear();
        // dividida: 30 no mercado e o resto, 70, na de cima
        let parte = |v: &str| (Some(Id("m".into())), v.to_owned());
        let dividida = Formulario { partes: vec![parte("30,00")], tags: "Viagem, #viagem".into(), ..com_cat.clone() };
        for ruim in [vec![parte("")], vec![parte("60,00"), parte("40,01")], vec![(None, "1,00".into())]] {
            let f = Formulario { partes: ruim, ..dividida.clone() };
            assert!(salvar(&mut dados, &f, None, || Id("1".into())).is_err());
        }
        salvar(&mut dados, &dividida, None, || Id("1".into())).unwrap();
        let v: Vec<_> = partes(&dados.contas[0]).into_iter().map(|p| (p.0.unwrap().0, p.1.0)).collect();
        assert_eq!(v, [("m".into(), 3_000), ("c".into(), 7_000)]);
        let busca = |t: &str| Filtros { busca: t.into(), ..Filtros::default() };
        assert!(combina(&busca("#VIAGEM"), &dados.contas[0]) && !combina(&busca("#reforma"), &dados.contas[0]));
        salvar(&mut dados, &com_cat, Some(&Id("1".into())), || Id("1".into())).unwrap();
        assert!(dados.contas[0].extras.is_empty(), "sem divisão nem etiqueta outra vez");
        dados.contas.clear();
        assert!(salvar(&mut dados, &f, None, || Id("1".into())).is_ok(), "sem as opções, pode salvar sem os dois");
    }

    #[test]
    fn blocos_agrupam_parcelas_e_escondem_quitadas() {
        let dados = Dados {
            contas: vec![
                conta("1", "Geladeira (01/03)", 10_000, "2026-11-10", true),
                conta("2", "Geladeira (02/03)", 10_000, "2026-12-10", false),
                conta("3", "Geladeira (03/03)", 10_000, "2027-01-10", false),
                conta("4", "Luz", 15_000, "2026-12-05", true),
                conta("5", "Água", 8_000, "2026-12-20", false),
            ],
            ..Dados::default()
        };
        let hoje = d("2026-12-15");
        let (l, quitadas) = blocos(&dados, &Filtros::default(), hoje);
        assert_eq!(quitadas, 1, "Luz paga some");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].contas.len(), 3, "Geladeira vence antes (10/12) que Água (20/12)");
        assert_eq!(l[0].prox.id.as_str(), "2");
        assert_eq!(l[0].abertas(), 2);
        assert_eq!(rotulo_parcela(l[0].contas[0]), "Parcela 01/03");
        assert_eq!(rotulo_parcela(l[1].contas[0]), "dez/26");
        let luz = Filtros { busca: "luz".into(), ..Filtros::default() };
        let (l_luz, quitadas) = blocos(&dados, &luz, hoje);
        assert_eq!((l_luz.len(), quitadas), (0, 1), "paga não volta nem na busca: está na vista do mês");
        let busca = Filtros { busca: "agua".into(), ..Filtros::default() };
        assert_eq!(blocos(&dados, &busca, hoje).0.len(), 1, "busca sem acento");
        assert_eq!(chave_conta(&dados.contas[0]), chave_conta(&dados.contas[2]));
        assert_eq!(prazo(&dados.contas[1], hoje), ("Venceu há 5 dias".into(), true));
        assert_eq!(prazo(&dados.contas[4], hoje), ("Vence em 5 dias".into(), true));
        assert!(!prazo(&dados.contas[2], hoje).1);
    }

    #[test]
    fn salvar_duplicar_excluir_e_pelo_ultimo() {
        let mut dados = Dados::default();
        let f = Formulario {
            desc: " Internet ".into(),
            valor: "129,90".into(),
            venc: "10/12/2026".into(),
            ..Formulario::default()
        };
        let (aviso, venc) = salvar(&mut dados, &f, None, || Id("a".into())).unwrap();
        assert_eq!((aviso.as_str(), venc), ("✅ Conta adicionada", d("2026-12-10")));
        assert_eq!((dados.contas[0].desc.as_str(), dados.contas[0].valor), ("Internet", Centavos(12_990)));
        assert!(salvar(&mut dados, &Formulario { valor: "0".into(), ..f.clone() }, None, || Id("b".into())).is_err());
        assert!(
            salvar(&mut dados, &Formulario { venc: "31/02/2026".into(), ..f.clone() }, None, || Id("b".into()))
                .is_err()
        );
        let editar = Formulario { valor: "139,90".into(), ..f.clone() };
        assert_eq!(
            salvar(&mut dados, &editar, Some(&Id("a".into())), || Id("x".into())).unwrap().0,
            "✏️ Conta atualizada"
        );
        assert_eq!(dados.contas.len(), 1);
        paga_por(&mut dados.contas[0], 13_000, "Negociação", "2026-12-09");
        assert_eq!(duplicar(&mut dados, &Id("a".into()), Id("b".into())), Some(d("2027-01-10")));
        let copia = &dados.contas[1];
        assert_eq!(
            (copia.paga, copia.valor, copia.valor_original),
            (false, Centavos(13_990), None),
            "a cópia volta ao valor cheio"
        );
        assert_eq!(pelo_ultimo(&dados, "internet").unwrap().id.as_str(), "b");
        // editar a paga com desconto para o valor cheio: o desconto e o motivo saem
        assert!(economia(&dados.contas[0]).0 > 0);
        salvar(&mut dados, &editar, Some(&Id("a".into())), || Id("x".into())).unwrap();
        assert_eq!((dados.contas[0].valor_original, dados.contas[0].motivo_desc.clone()), (None, None));
        excluir(&mut dados, &Id("a".into()));
        assert_eq!(dados.contas.len(), 1);
        assert_eq!(sem_sufixo("Geladeira (02/12) "), "Geladeira");
        assert_eq!(ler_data("2026-12-10"), Some(d("2026-12-10")));
        assert_eq!(ler_data("10/12/26"), None, "não é o ano 26");
    }

    #[test]
    fn copia_do_dia_31_nao_perde_o_dia() {
        let mut dados = Dados { contas: vec![conta("0", "Escola", 100, "2027-01-31", false)], ..Dados::default() };
        let mut vencs = Vec::new();
        for i in 0..4 {
            vencs.push(duplicar(&mut dados, &Id(i.to_string()), Id((i + 1).to_string())).unwrap().to_string());
        }
        assert_eq!(vencs, ["2027-02-28", "2027-03-31", "2027-04-30", "2027-05-31"]);
        // quem mudou o vencimento da cópia para outro dia manda
        dados.contas[1].venc = d("2027-02-10");
        assert_eq!(duplicar(&mut dados, &Id("1".into()), Id("z".into())), Some(d("2027-03-10")));
    }

    #[test]
    fn lote_previa_e_criacao() {
        let p = previa_lote("Geladeira", "150,00", "10/01/2027", 0, "5", "24").unwrap();
        assert_eq!(p.len(), 20, "da 5ª à 24ª");
        assert_eq!(p[0], Parcela { desc: "Geladeira (05/24)".into(), venc: d("2027-01-10"), valor: Centavos(15_000) });
        assert_eq!(p[19].desc, "Geladeira (24/24)");
        assert_eq!(p[1].venc, d("2027-02-10"));
        for total in ["481", "0", "abc"] {
            assert!(previa_lote("Geladeira", "150,00", "10/01/2027", 0, "1", total).is_err(), "{total} parcelas");
        }
        assert_eq!(previa_lote("TV", "10", "31/01/2027", 1, "1", "3").unwrap()[2].venc, d("2027-03-02"), "quinzenal");
        assert_eq!(previa_lote("TV", "10", "31/01/2027", 2, "1", "3").unwrap()[1].venc, d("2027-02-07"), "semanal");
        assert_eq!(previa_lote("TV", "10", "31/01/2027", 0, "1", "120").unwrap()[0].desc, "TV (001/120)");
        assert!(
            previa_lote("TV", "10", "31/01/2027", 0, "5", "3")
                .unwrap_err()
                .contains("(5) não pode ser maior que o total (3)")
        );
        let mut dados = Dados::default();
        let mut n = 0;
        let mut id = || {
            n += 1;
            Id(n.to_string())
        };
        let linhas = vec![
            ("A (1/2)".to_owned(), "10/01/2027".to_owned(), "50,00".to_owned()),
            ("A (2/2)".into(), "10/02/2027".into(), String::new()),
        ];
        assert_eq!(
            criar_lote(&mut dados, &linhas, None, None, &mut id).unwrap_err(),
            "Confira a parcela 2: descrição, data e valor são obrigatórios."
        );
        assert!(dados.contas.is_empty(), "nada é criado se uma linha está errada");
        let linhas = vec![linhas[0].clone(), ("A (2/2)".into(), "10/02/2027".into(), "55,00".into())];
        let cat = Id("c".into());
        assert_eq!(criar_lote(&mut dados, &linhas, Some(&cat), None, &mut id).unwrap(), (2, d("2027-01-10")));
        assert_eq!((dados.contas[1].valor, dados.contas[1].cat_id.as_ref()), (Centavos(5_500), Some(&cat)));
    }

    #[test]
    fn editar_o_lote_muda_so_o_que_a_pessoa_mudou() {
        let mut dados = Dados {
            contas: vec![
                conta("1", "Curso (01/04)", 10_000, "2026-11-30", true),
                conta("2", "Curso (02/04)", 10_000, "2026-12-31", false),
                conta("3", "Curso (03/04)", 12_000, "2027-01-31", false),
                conta("4", "Curso (04/04)", 10_000, "2027-02-28", false),
                conta("5", "Luz", 5_000, "2026-12-31", false),
            ],
            ..Dados::default()
        };
        let luz = dados.contas[4].clone();
        let id = Id("2".into());
        let antes = Formulario { desc: "Curso".into(), venc: "31/12/2026".into(), ..Formulario::default() };
        assert_eq!(editar_lote(&mut dados, &id, &antes, &antes), Ok(0), "nada mudou");
        // nome e categoria em todas; banco só nas que faltam; os valores diferentes ficam
        let (cat, banco) = (Some(Id("c".into())), Some(Id("b".into())));
        let f = Formulario { desc: "Pós".into(), cat: cat.clone(), banco: banco.clone(), ..antes.clone() };
        assert_eq!(editar_lote(&mut dados, &id, &antes, &f), Ok(4));
        assert_eq!(dados.contas.iter().map(|c| c.valor.0).collect::<Vec<_>>(), [10_000, 10_000, 12_000, 10_000, 5_000]);
        assert_eq!((dados.contas[0].desc.as_str(), dados.contas[3].desc.as_str()), ("Pós (01/04)", "Pós (04/04)"));
        assert!(dados.contas[..4].iter().all(|c| c.cat_id == cat));
        assert_eq!(
            (&dados.contas[0].banco_id, &dados.contas[1].banco_id),
            (&None, &banco),
            "a paga fica como foi paga"
        );
        // valor e dia: as pagas não mudam, e cada uma continua no seu mês
        let f = Formulario { valor: "90,40".into(), venc: "08/01/2027".into(), ..antes.clone() };
        let antes = Formulario { desc: "Pós".into(), ..antes };
        assert_eq!(editar_lote(&mut dados, &id, &antes, &Formulario { desc: "Pós".into(), ..f }), Ok(3));
        let vencs: Vec<_> = dados.contas[..4].iter().map(|c| (c.valor.0, c.venc)).collect();
        let certo = [(10_000, "2026-11-30"), (9_040, "2027-01-08"), (9_040, "2027-02-08"), (9_040, "2027-03-08")];
        assert_eq!(vencs, certo.map(|(v, x)| (v, d(x))));
        assert_eq!(dados.contas[4], luz, "a outra conta não muda");
        let ruim = |valor: &str, venc: &str| Formulario { valor: valor.into(), venc: venc.into(), ..antes.clone() };
        assert!(editar_lote(&mut dados, &id, &antes, &ruim("abc", "31/12/2026")).is_err());
        assert!(editar_lote(&mut dados, &id, &antes, &ruim("", "99/99/2026")).is_err());
        // semanal: todas andam os mesmos dias
        let mut dados = Dados {
            contas: vec![
                conta("1", "Feira (1/2)", 1_000, "2027-01-28", false),
                conta("2", "Feira (2/2)", 1_000, "2027-02-04", false),
            ],
            ..Dados::default()
        };
        let antes = Formulario { desc: "Feira".into(), venc: "28/01/2027".into(), ..Formulario::default() };
        let f = Formulario { venc: "30/01/2027".into(), ..antes.clone() };
        assert_eq!(editar_lote(&mut dados, &Id("1".into()), &antes, &f), Ok(2));
        assert_eq!(dados.contas[1].venc, d("2027-02-06"));
    }

    #[test]
    fn proximas_por_semana() {
        // 2026-12-15 é terça; a semana começa na segunda (padrão)
        let dados = Dados {
            contas: vec![
                conta("1", "Luz", 100, "2026-12-10", false),
                conta("2", "Água", 100, "2026-12-15", false),
                conta("3", "Gás", 100, "2026-12-20", false),
                conta("4", "Net", 100, "2026-12-21", false),
                conta("5", "Paga", 100, "2026-12-16", true),
            ],
            ..Dados::default()
        };
        let s = proximas(&dados, &Filtros { situacao: Situacao::Vencida, ..Filtros::default() }, d("2026-12-15"));
        let t: Vec<(&str, usize)> = s.iter().map(|x| (x.titulo.as_str(), x.linhas.len())).collect();
        assert_eq!(
            t,
            [
                ("⚠️ Vencidas · 1 conta", 1),
                ("Esta semana (até 20/12/2026) · 2 contas", 2),
                ("Semana de 21/12/2026 a 27/12/2026 · 1 conta", 1)
            ],
            "o filtro de situação não vale nesta vista"
        );
    }

    #[test]
    fn acoes_em_varias() {
        let mut dados = Dados {
            contas: vec![
                conta("1", "Luz", 10_000, "2026-12-10", false),
                conta("2", "Água", 5_000, "2026-12-11", true),
                conta("3", "Gás", 2_500, "2026-12-12", false),
            ],
            ..Dados::default()
        };
        let ids = [Id("1".into()), Id("2".into())];
        assert_eq!(mudar_cat_varias(&mut dados, &ids, &Id("c".into())), 2);
        assert!(dados.contas[2].cat_id.is_none());
        assert_eq!(a_excluir(&dados, &ids), (ids.to_vec(), Centavos(15_000), 0));
        // fatura com compras não se exclui nem se copia; a que ficou sem compras, sim
        dados.cartoes = serde_json::from_value(serde_json::json!([
            { "id": "v", "nome": "Visa", "fecha": 5, "vence": 12 }
        ]))
        .unwrap();
        (dados.contas[0].cartao_id, dados.contas[0].fatura) = (Some(Id("v".into())), Some(AnoMes::new(2026, 12)));
        assert_eq!(a_excluir(&dados, &ids).2, 0, "sem compras");
        dados.compras = serde_json::from_value(serde_json::json!([
            { "id": "p", "cartaoId": "v", "desc": "TV", "valor": 100, "data": "2026-11-20", "parcelas": 1 }
        ]))
        .unwrap();
        assert_eq!(a_excluir(&dados, &ids), (vec![Id("2".into())], Centavos(5_000), 1));
        assert_eq!(duplicar(&mut dados, &Id("1".into()), Id("x".into())), None);
    }

    #[test]
    fn painel_da_conta() {
        let mut c = conta("1", "Escola", 100_000, "2026-12-20", false);
        c.obs = Some("Boleto no e-mail".into());
        paga_por(&mut c, 95_000, "Pagamento antecipado", "2026-12-14");
        let dados = Dados { contas: vec![c], ..Dados::default() };
        let p = info_painel(&dados, &Id("1".into()), d("2026-12-15")).unwrap();
        assert_eq!((p.tipo.as_str(), p.titulo.as_str(), p.situacao.as_str()), ("Conta paga", "Escola", "✅ Paga"));
        let rotulos: Vec<&str> = p.linhas.iter().map(|(r, _)| r.as_str()).collect();
        assert_eq!(rotulos, ["Vencimento", "Categoria", "Desconto", "Observação"], "sem banco, loja nem anexos");
        assert_eq!(p.linhas[2].1, "R$\u{a0}50,00 · Pagamento antecipado");
        assert!(info_painel(&dados, &Id("x".into()), d("2026-12-15")).is_none());
    }

    #[test]
    fn mostrar_mais_pelo_por_pagina() {
        let mut dados = Dados::default();
        assert_eq!((por_pagina(&dados), mais_um_tanto(&dados, 0)), (0, 50), "sem porPagina: tudo; o botão soma 25");
        dados.cfg.extras.insert("porPagina".into(), Value::from("50"));
        assert_eq!((por_pagina(&dados), mais_um_tanto(&dados, 0), mais_um_tanto(&dados, 100)), (50, 100, 150));
        dados.cfg.extras.insert("porPagina".into(), Value::from(25));
        assert_eq!(por_pagina(&dados), 25, "número também vale");
    }

    #[test]
    fn vista_do_mes_junta_a_pagar_e_pagas() {
        let dia = |t: &str| NaiveDate::parse_from_str(t, "%Y-%m-%d").unwrap();
        let conta = |id: &str, venc: &str, paga_em: Option<&str>| {
            let mut c = Conta::nova(Id(id.into()), id.into(), Centavos(1_000), dia(venc));
            (c.paga, c.paga_em) = (paga_em.is_some(), paga_em.map(dia));
            c
        };
        let d = Dados {
            contas: vec![
                conta("atrasada", "2026-11-20", None),
                conta("aberta", "2026-12-28", None),
                conta("paga", "2026-12-05", Some("2026-12-04")),
                conta("de novembro", "2026-11-30", Some("2026-12-02")),
                conta("logo", "2026-12-17", None),
            ],
            ..Dados::default()
        };
        let (hoje, f) = (dia("2026-12-15"), Filtros::default());
        let nomes = |m: AnoMes, f: &Filtros| -> Vec<Vec<String>> {
            do_mes(&d, f, m, hoje).1.iter().map(|g| g.linhas.iter().map(|x| x.desc().to_owned()).collect()).collect()
        };
        let dez = AnoMes::de(hoje);
        assert_eq!(nomes(dez, &f), [vec!["atrasada"], vec!["paga", "logo", "aberta"], vec!["de novembro"]]);
        assert_eq!(do_mes(&d, &f, dez, hoje).0, 1);
        // mudou o mês, mudou a lista
        assert_eq!(nomes(dez.somar(-1), &f), [vec!["atrasada", "de novembro"]]);
        assert_eq!(nomes(dez.somar(1), &f).len(), 0);
        assert_eq!(nomes(dez, &Filtros { situacao: Situacao::Paga, ..f.clone() }), [vec!["paga"], vec!["de novembro"]]);
        assert_eq!(nomes(dez.somar(1), &Filtros { busca: "nov".into(), ..f }), [vec!["de novembro"]]);
        let cor = |i: usize| situacao(&d.contas[i], hoje, 3);
        assert_eq!([cor(0), cor(1), cor(2), cor(4)], [2, 0, 1, 3], "atrasada, aberta, paga e perto de vencer");
    }
    #[test]
    fn entradas_e_saidas_numa_lista_so() {
        let hoje = d("2026-12-15");
        let mut d = Dados {
            contas: vec![
                conta("1", "Luz", 20_000, "2026-12-20", false),
                conta("2", "Água", 5_000, "2026-12-05", true),
                conta("3", "Net", 9_000, "2027-01-05", false),
            ],
            ..Dados::default()
        };
        d.receb = serde_json::from_value(serde_json::json!([
            { "id": "a", "desc": "Salário", "origem": "Emprego", "valor": 300_000, "data": "2026-12-10",
              "recebido": true, "bancoId": "b" },
            { "id": "b", "origem": "PIX", "valor": 1_000, "data": "2026-12-28" },
            { "id": "c", "desc": "Batom", "valor": 700, "data": "2026-12-11", "comissao": true },
            { "id": "d", "desc": "Aluguel", "valor": 50_000, "data": "2026-11-10" }
        ]))
        .unwrap();
        let m = AnoMes::new(2026, 12);
        let nomes = |f: &Filtros| -> Vec<Vec<String>> {
            do_mes(&d, f, m, hoje).1.iter().map(|g| g.linhas.iter().map(|x| x.desc().to_owned()).collect()).collect()
        };
        let so = |situacao| Filtros { situacao, ..Filtros::default() };
        assert_eq!(nomes(&Filtros::default()), [vec!["Aluguel"], vec!["Água", "Salário", "Luz", "PIX"]], "por data");
        assert_eq!(nomes(&so(Situacao::Entradas)), [vec!["Aluguel"], vec!["Salário", "PIX"]]);
        assert_eq!(nomes(&so(Situacao::APagar)), [vec!["Luz"]]);
        assert_eq!(nomes(&so(Situacao::Paga)), [vec!["Água"]]);
        assert_eq!(nomes(&Filtros { busca: "emprego".into(), ..Filtros::default() }), [vec!["Salário"]]);
        assert_eq!(nomes(&Filtros { banco: Escolha::Um(Id("b".into())), ..Filtros::default() }), [vec!["Salário"]]);
        // o botão da situação não muda os totais, e as comissões ficam à parte
        let t: Vec<i64> = totais(&d, &so(Situacao::Paga), m, hoje).iter().map(|x| x.1.0).collect();
        assert_eq!(t, [300_000, 1_000, -5_000, -20_000, 700]);
        assert_eq!(
            (com_sinal(Centavos(100)), com_sinal(Centavos(-100))),
            ("+R$\u{a0}1,00".into(), "-R$\u{a0}1,00".into())
        );
        let l = linha_entrada(&d, &d.receb[3], hoje);
        assert_eq!((l.sit, l.sit_texto.as_str(), l.prazo.as_str()), (2, "Em atraso", "Prevista há 35 dias"));
    }
}
