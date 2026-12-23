//! Tela "Contas a pagar" (`renderContas`, `gruposContas`, `fConta`, `pedirPagamento` e as ações `pagar`, `editarConta`,
//! `duplicarConta`, `excluirConta` do original). A parte de cima é pura (testada sem janela); `ligar` e `mostrar`
//! copiam para o global `Ct` do Slint.
//!
//! shortcut: ainda sem "📎 Comprovantes e nota" no painel ao lado (vem com os documentos, no passo 13c).

use std::cell::RefCell;

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES, add_dias, add_meses, data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::id::Id;
use fc_core::regras::analises::{bancos_ativos, contas_do_mes, mes_de};
use fc_core::regras::categorizacao::{aprender, sem_acento, sugerir_cat};
use fc_core::regras::lancamentos::{StatusConta, banco_padrao, status_conta};
use fc_core::regras::relatorios::{MOTIVOS_PADRAO, tem_sufixo_parcela};
use serde_json::Value;
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use super::comum::{self, gravar, indice, modelo, nome_banco, opcoes, pegar, rotulo_cat};
use crate::estado::{AppEstado, Estado};
use crate::{BlocoConta, Ct, ItemPrevia, LinhaPainel, LinhaProxima, ParcelaConta, Principal, Resumo, servicos};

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

/// `economia`: quanto saiu mais barato que o valor da conta.
#[must_use]
pub fn economia(c: &Conta) -> Centavos {
    match (c.paga, c.valor_original) {
        (true, Some(o)) => Centavos(o.0 - c.valor.0),
        _ => Centavos(0),
    }
}

/// Marca como paga; abaixo do valor guarda o original e o motivo (desconto), acima vira o novo valor (juros).
pub fn pagar(c: &mut Conta, valor: Centavos, motivo: &str, em: NaiveDate) {
    c.paga = true;
    c.paga_em = Some(em);
    if valor.0 < c.valor.0 {
        c.valor_original = Some(c.valor);
        c.valor = valor;
        c.motivo_desc = Some(motivo.to_owned());
    } else {
        c.valor = valor;
    }
}

/// `desfazerPagamento`.
pub fn desfazer_pagamento(c: &mut Conta) {
    c.paga = false;
    c.paga_em = None;
    if let Some(o) = c.valor_original.take() {
        c.valor = o;
    }
    c.motivo_desc = None;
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

pub(super) fn passa(d: &Dados, f: &Filtros, c: &Conta, hoje: NaiveDate) -> bool {
    let banco = match &f.banco {
        Escolha::Todos => true,
        Escolha::Sem => c.banco_id.is_none(),
        Escolha::Um(id) => c.banco_id.as_ref() == Some(id),
    };
    let cat = match &f.cat {
        Escolha::Todos => true,
        Escolha::Sem => c.cat_id.is_none(),
        Escolha::Um(id) => {
            c.cat_id.as_ref() == Some(id)
                || d.cats
                    .iter()
                    .find(|x| Some(&x.id) == c.cat_id.as_ref())
                    .is_some_and(|x| x.pai_id.as_ref() == Some(id))
        }
    };
    let st = status_conta(c, hoje, d.cfg.alerta);
    let sit = match f.situacao {
        Situacao::Todas => true,
        Situacao::Aberta => !c.paga && st != StatusConta::Vencida,
        Situacao::Vencida => st == StatusConta::Vencida,
    };
    banco && cat && sit
}

/// Busca pela descrição ou pela loja da nota, sem acento.
pub(super) fn combina(f: &Filtros, c: &Conta) -> bool {
    let busca = sem_acento(f.busca.trim());
    let loja = c.nota.as_ref().and_then(|n| n.loja.as_deref()).unwrap_or("");
    busca.is_empty() || sem_acento(&format!("{} {loja}", c.desc)).contains(&busca)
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
/// (esses ficam em "Contas pagas").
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

/// Os cinco cartões do topo: (rótulo, valor, detalhe, é dinheiro).
#[must_use]
pub fn cards(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<(String, String, String, bool)> {
    let cm = contas_do_mes(d, m);
    let soma = |it: &mut dyn Iterator<Item = Centavos>| Centavos(it.map(|v| v.0).sum());
    let tot = soma(&mut cm.iter().map(|c| c.valor));
    let pago = soma(&mut cm.iter().filter(|c| c.paga).map(|c| c.valor));
    let vencidas = d.contas.iter().filter(|c| status_conta(c, hoje, d.cfg.alerta) == StatusConta::Vencida).count();
    let eco_mes = soma(&mut cm.iter().map(|c| economia(c)));
    let ano = m.primeiro_dia().format("%Y").to_string();
    let eco_ano = soma(&mut d.contas.iter().filter(|c| c.venc.format("%Y").to_string() == ano).map(economia));
    vec![
        ("Falta pagar".into(), Centavos(tot.0 - pago.0).to_string(), format!("de {tot} no mês"), true),
        ("Total do mês".into(), tot.to_string(), format!("{} conta(s)", cm.len()), true),
        ("Já pago".into(), pago.to_string(), String::new(), true),
        ("Vencidas (todos os meses)".into(), vencidas.to_string(), String::new(), false),
        ("💰 Economizei no mês".into(), eco_mes.to_string(), format!("no ano: {eco_ano}"), true),
    ]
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
    };
    if let Some(id) = editando {
        let c = d.contas.iter_mut().find(|c| c.id == *id).ok_or("A conta não existe mais.")?;
        aplicar(c);
        Ok(("✏️ Conta atualizada".into(), venc))
    } else {
        let mut c = Conta::nova(novo_id(), desc.clone(), valor, venc);
        aplicar(&mut c);
        d.contas.push(c);
        Ok(("✅ Conta adicionada".into(), venc))
    }
}

/// `duplicarConta`: a mesma conta no mês seguinte, em aberto, sem nota, anexos nem desconto.
pub fn duplicar(d: &mut Dados, id: &Id, novo_id: Id) -> Option<NaiveDate> {
    let c = d.contas.iter().find(|c| c.id == *id)?;
    let mut n = c.clone();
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
    n.venc = add_meses(c.venc, 1);
    let venc = n.venc;
    d.contas.push(n);
    Some(venc)
}

/// `excluirConta` (depois da confirmação): tira a conta e solta a linha do extrato ligada a ela.
pub fn excluir(d: &mut Dados, id: &Id) {
    d.contas.retain(|c| c.id != *id);
    comum::soltar_extrato(d, id);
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

/// Texto do diálogo de pagamento (`dlgPagarDet`).
#[must_use]
pub fn detalhe_pagamento(c: &Conta, hoje: NaiveDate) -> String {
    let dd = dias(hoje, c.venc);
    let quando = match dd {
        1.. => format!(" (faltam {dd} dia(s): pagando antes, informe o desconto)"),
        ..0 => format!(" (venceu há {} dia(s))", -dd),
        0 => " (vence hoje)".into(),
    };
    format!("{} — valor da conta {}, vence {}{quando}.", c.desc, c.valor, data_br(c.venc, "%d/%m/%Y"))
}

/// `dlgPagarEco`: economia ou juros.
#[must_use]
pub fn texto_economia(c: &Conta, pago: Option<Centavos>) -> String {
    let Some(v) = pago else { return String::new() };
    let e = c.valor.0 - v.0;
    match e.cmp(&0) {
        std::cmp::Ordering::Greater => {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "porcentagem pequena")]
            let pct = (e as f64 / c.valor.0 as f64 * 100.0).round() as i64;
            format!("💰 Você economiza {} ({pct}%).", Centavos(e))
        }
        std::cmp::Ordering::Less => format!("⚠️ Pagando {} a mais (juros ou multa).", Centavos(-e)),
        std::cmp::Ordering::Equal => String::new(),
    }
}

/// "Pagar" da barra de várias: marca as em aberto como pagas hoje (sem desconto); devolve quantas e a soma.
pub fn pagar_varias(d: &mut Dados, ids: &[Id], hoje: NaiveDate) -> (usize, Centavos) {
    let mut n = 0;
    let mut soma = 0;
    for c in d.contas.iter_mut().filter(|c| !c.paga && ids.contains(&c.id)) {
        c.paga = true;
        c.paga_em = Some(hoje);
        n += 1;
        soma += c.valor.0;
    }
    (n, Centavos(soma))
}

/// "Excluir" da barra de várias (sem perguntar: o aviso tem "Desfazer").
pub fn excluir_varias(d: &mut Dados, ids: &[Id]) -> usize {
    let antes = d.contas.len();
    for id in ids {
        excluir(d, id);
    }
    antes - d.contas.len()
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
        ("Vencimento", Some(data_br(c.venc, "%d/%m/%Y"))),
        ("Categoria", Some(rotulo_cat(d, c.cat_id.as_ref()).0)),
        (
            if c.paga { "Paga pela conta" } else { "Pagar pela conta" },
            c.banco_id.as_ref().map(|b| nome_banco(d, Some(b))),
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
    let total: u32 = qtd.trim().parse::<u32>().unwrap_or(1).clamp(1, 480);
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

/// Um grupo de "Todas as próximas": vencidas, esta semana ou uma semana adiante.
#[derive(Debug)]
pub struct Semana<'a> {
    pub titulo: String,
    pub vencidas: bool,
    pub contas: Vec<&'a Conta>,
}

/// `listaProximas`: contas em aberto (sem o filtro de situação), vencidas no topo, depois por semana.
#[must_use]
pub fn proximas<'a>(d: &'a Dados, f: &Filtros, hoje: NaiveDate) -> Vec<Semana<'a>> {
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
    let br = |x: NaiveDate| data_br(x, "%d/%m/%Y");
    grupos
        .into_iter()
        .map(|(k, contas)| {
            let titulo = match k {
                None => "⚠️ Vencidas".to_owned(),
                Some(k) if k <= hoje => format!("Esta semana (até {})", br(add_dias(k, 6))),
                Some(k) => format!("Semana de {} a {}", br(k), br(add_dias(k, 6))),
            };
            Semana { titulo: format!("{titulo} · {} conta(s)", contas.len()), vencidas: k.is_none(), contas }
        })
        .collect()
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
    pagando: Option<Id>,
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

fn filtros(ui: &Principal) -> Filtros {
    let ct = ui.global::<Ct>();
    LISTAS.with(|l| {
        let l = l.borrow();
        Filtros {
            busca: ct.get_busca().to_string(),
            cat: pegar(&l.cats_filtro, ct.get_f_cat()),
            banco: pegar(&l.bancos_filtro, ct.get_f_banco()),
            situacao: match ct.get_f_status() {
                1 => Situacao::Aberta,
                2 => Situacao::Vencida,
                _ => Situacao::Todas,
            },
        }
    })
}

fn marcada(c: &Conta) -> bool {
    LISTAS.with(|l| l.borrow().sel.contains(&c.id))
}

/// Situação para a faixa e a etiqueta (`Sit` em comum.slint): 0 em aberto, 1 paga, 2 vencida, 3 vence hoje.
#[must_use]
pub fn situacao(c: &Conta, hoje: NaiveDate) -> i32 {
    match (c.paga, c.venc.cmp(&hoje)) {
        (true, _) => 1,
        (_, std::cmp::Ordering::Less) => 2,
        (_, std::cmp::Ordering::Equal) => 3,
        _ => 0,
    }
}

fn parcela_ui(c: &Conta, hoje: NaiveDate) -> ParcelaConta {
    ParcelaConta {
        id: c.id.as_str().into(),
        rotulo: rotulo_parcela(c).into(),
        venc: data_br(c.venc, "%d/%m/%Y").into(),
        valor: c.valor.to_string().into(),
        sit: situacao(c, hoje),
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
    let info = format!("{info} · próxima {}", data_br(r.venc, "%d/%m/%Y"));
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
        sit: situacao(r, hoje),
        valor: falta.to_string().into(),
        detalhe: if unica { SharedString::new() } else { format!("em aberto ({})", b.abertas()).into() },
        unica,
        editavel: r.cartao_id.is_none(),
        aberto: false,
        marcada: marcada(r),
        // as pagas estão em "Contas pagas"
        parcelas: modelo(b.contas.iter().filter(|c| !c.paga).map(|c| parcela_ui(c, hoje)).collect()),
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
    let bancos: Vec<(Id, String)> = bancos_ativos(d).map(|b| (b.id.clone(), b.nome.clone())).collect();
    let cats_form: Vec<Option<Id>> = std::iter::once(None).chain(cats.iter().map(|(id, _)| Some(id.clone()))).collect();
    let bancos_form: Vec<Option<Id>> =
        std::iter::once(None).chain(bancos.iter().map(|(id, _)| Some(id.clone()))).collect();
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
    ct.set_bancos_form(nomes(&["— nenhuma —"], &bancos));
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
    ct.set_vista(i32::from(vista_lista(d)));
    ct.set_motivos(modelo(
        std::iter::once("Motivos prontos…".to_owned()).chain(motivos(d)).map(SharedString::from).collect(),
    ));
    ct.set_cards(modelo(
        cards(d, e.mes, e.hoje)
            .into_iter()
            // falta pagar e vencidas em vermelho, já pago em verde
            .zip([2, 0, 1, 2, 0])
            .map(|((rotulo, valor, detalhe, dinheiro), tom)| Resumo {
                rotulo: rotulo.into(),
                valor: valor.into(),
                detalhe: detalhe.into(),
                dinheiro,
                tom,
            })
            .collect(),
    ));
    mostrar_lista(ui, e);
}

/// Quantas contas (ou blocos) mostrar agora; 0 = todas.
pub(super) fn limite(d: &Dados) -> usize {
    match LISTAS.with(|l| l.borrow().lim) {
        0 => por_pagina(d),
        n => n,
    }
}

fn vista_lista(d: &Dados) -> bool {
    d.cfg.extras.get("vistaContas").and_then(Value::as_str) == Some("lista")
}

fn mostrar_proximas(ui: &Principal, e: &AppEstado, f: &Filtros) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    let semanas = proximas(d, f, e.hoje);
    let todas: usize = semanas.iter().map(|s| s.contas.len()).sum();
    let total: i64 = semanas.iter().flat_map(|s| &s.contas).map(|c| c.valor.0).sum();
    let mut sobra = match limite(d) {
        0 => usize::MAX,
        n => n,
    };
    let mut linhas = Vec::new();
    let mut n = 0;
    for s in &semanas {
        if sobra == 0 {
            break;
        }
        let ver = &s.contas[..s.contas.len().min(sobra)];
        sobra -= ver.len();
        let soma: i64 = ver.iter().map(|c| c.valor.0).sum();
        linhas.push(LinhaProxima {
            titulo: s.titulo.as_str().into(),
            vencidas: s.vencidas,
            valor: Centavos(soma).to_string().into(),
            ..LinhaProxima::default()
        });
        for c in ver {
            let (cat, cat_cor) = rotulo_cat(d, c.cat_id.as_ref());
            let (prazo_txt, urgente) = prazo(c, e.hoje);
            linhas.push(LinhaProxima {
                id: c.id.as_str().into(),
                desc: c.desc.as_str().into(),
                cat: cat.into(),
                cat_cor,
                banco: nome_banco(d, c.banco_id.as_ref()).into(),
                venc: data_br(c.venc, "%d/%m/%Y").into(),
                prazo: prazo_txt.into(),
                urgente,
                sit: situacao(c, e.hoje),
                valor: c.valor.to_string().into(),
                editavel: c.cartao_id.is_none(),
                marcada: marcada(c),
                ..LinhaProxima::default()
            });
        }
        n += ver.len();
    }
    ct.set_proximas(modelo(linhas));
    let mostrando = if n < todas { format!(" (mostrando {n})") } else { String::new() };
    ct.set_total_proximas(format!("Total em aberto · {todas} conta(s){mostrando}").into());
    ct.set_mais(if n < todas { format!("Mostrar mais ({})", todas - n) } else { String::new() }.into());
    ct.set_total_proximas_valor(Centavos(total).to_string().into());
    ct.set_blocos(modelo(Vec::new()));
    let vazio = match (semanas.is_empty(), d.contas.iter().any(|c| !c.paga)) {
        (false, _) => "",
        (true, true) => "Nenhuma conta em aberto com esses filtros.",
        (true, false) => "Nenhuma conta em aberto.",
    };
    ct.set_vazio(vazio.into());
    ct.set_rodape(SharedString::new());
}

/// Redesenha o painel ao lado com a conta aberta (ou fecha, se ela sumiu ou não é desta tela).
pub(super) fn mostrar_painel(ui: &Principal, e: &AppEstado) {
    let ct = ui.global::<Ct>();
    let id = ct.get_painel_id();
    if id.is_empty() {
        return;
    }
    let id = Id(id.to_string());
    let c = e.dados.contas.iter().find(|c| c.id == id && c.paga == (e.tela == "pagas"));
    let (Some(info), Some(c)) = (info_painel(&e.dados, &id, e.hoje), c) else {
        ct.set_painel_id(SharedString::new());
        return;
    };
    let (prazo_txt, urgente) = prazo(c, e.hoje);
    ct.set_painel_tipo(info.tipo.into());
    ct.set_painel_titulo(info.titulo.into());
    ct.set_painel_valor(c.valor.to_string().into());
    ct.set_painel_sit(info.situacao.into());
    ct.set_painel_prazo(prazo_txt.into());
    ct.set_painel_urgente(urgente);
    ct.set_painel_pago_em(c.paga_em.map_or_else(String::new, |p| data_br(p, "%d/%m/%Y")).into());
    ct.set_painel_editavel(info.editavel);
    ct.set_painel_linhas(modelo(
        info.linhas.into_iter().map(|(r, v)| LinhaPainel { rotulo: r.into(), valor: v.into() }).collect(),
    ));
}

fn mostrar_massa(ui: &Principal, d: &Dados) {
    let texto = LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.sel.retain(|id| d.contas.iter().any(|c| c.id == *id && !c.paga));
        let soma: i64 = d.contas.iter().filter(|c| l.sel.contains(&c.id)).map(|c| c.valor.0).sum();
        if l.sel.is_empty() { String::new() } else { format!("{} marcada(s) · {}", l.sel.len(), Centavos(soma)) }
    });
    ui.global::<Ct>().set_massa(texto.into());
}

fn mostrar_lista(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    let f = filtros(ui);
    mostrar_massa(ui, d);
    mostrar_painel(ui, e);
    if e.tela == "pagas" {
        super::pagas::mostrar_lista(ui, e, &f);
        return;
    }
    if vista_lista(d) {
        mostrar_proximas(ui, e, &f);
        return;
    }
    ct.set_proximas(modelo(Vec::new()));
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
        (true, true) => "Nenhuma conta ainda. Clique em “Lançar conta” para cadastrar a primeira.",
        (true, false) => "Nenhuma conta com esses filtros.",
    };
    ct.set_vazio(vazio.into());
    let rodape = if quitadas > 0 {
        format!("{quitadas} conta(s) já quitada(s): veja em A pagar › Contas pagas.")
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
        let cat_padrao =
            d.cfg.extras.get("catPadrao").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| Id(s.to_owned()));
        ct.set_cat(indice(&l.cats_form, &cat_padrao));
        ct.set_banco(indice(&l.bancos_form, &banco_padrao(&d.cfg, &d.bancos, None)));
    });
    ct.set_desc(SharedString::new());
    ct.set_valor(SharedString::new());
    ct.set_boleto(SharedString::new());
    ct.set_obs(SharedString::new());
    ct.set_venc(data_br(data_padrao(d, e.hoje, e.mes), "%d/%m/%Y").into());
    ct.set_editando(SharedString::new());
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
    ct.set_venc(data_br(e.hoje, "%d/%m/%Y").into());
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
    ct.set_l_venc(data_br(data_padrao(d, e.hoje, e.mes), "%d/%m/%Y").into());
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
                l.previa =
                    parcelas.into_iter().map(|p| (p.desc, data_br(p.venc, "%d/%m/%Y"), p.valor.numero())).collect();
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
        }
    })
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let f = formulario(ui);
    let editando = LISTAS.with(|l| l.borrow().editando.clone());
    match salvar(&mut e.dados, &f, editando.as_ref(), crate::acesso::novo_id) {
        Ok((aviso, venc)) => {
            servicos::fechar_form(ui);
            servicos::avisar(ui, &aviso);
            // em "Contas pagas" o mês é o do pagamento, não o do vencimento
            if e.tela != "pagas" {
                e.mes = mes_de(&e.dados.cfg, venc);
            }
            limpar_form(ui, e);
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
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
    if let Some(v) = b.valor {
        ct.set_valor(v.numero().into());
    }
    let venc = b.venc.as_deref().and_then(ler_data);
    if let Some(v) = venc {
        ct.set_venc(data_br(v, "%d/%m/%Y").into());
    }
    if ct.get_obs().trim().is_empty() {
        ct.set_obs(format!("Boleto: {}", txt.chars().filter(char::is_ascii_digit).collect::<String>()).into());
    }
    let valor = b.valor.map_or_else(|| "valor não informado".to_owned(), |v| v.to_string());
    let quando = venc.map_or_else(String::new, |v| format!(" · vence {}", data_br(v, "%d/%m/%Y")));
    servicos::avisar(ui, &format!("🧾 Boleto lido: {valor}{quando}"));
}

fn ao_editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(c) = e.dados.contas.iter().find(|c| c.id == id) else { return };
    let ct = ui.global::<Ct>();
    ct.set_desc(c.desc.as_str().into());
    ct.set_valor(c.valor.numero().into());
    ct.set_venc(data_br(c.venc, "%d/%m/%Y").into());
    ct.set_obs(c.obs.as_deref().unwrap_or("").into());
    ct.set_boleto(SharedString::new());
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        ct.set_cat(indice(&l.cats_form, &c.cat_id));
        ct.set_banco(indice(&l.bancos_form, &c.banco_id));
        l.editando = Some(id);
    });
    ct.set_editando(format!("✏️ Editando: {}", c.desc).into());
    ui.global::<crate::Form>().set_aberto("contas".into());
}

fn ao_pagar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id == id) else { return };
    if c.paga {
        desfazer_pagamento(c);
        servicos::avisar(ui, "↩️ Pagamento desfeito: voltou para Contas a pagar");
        gravar(ui, e);
        return;
    }
    let ct = ui.global::<Ct>();
    ct.set_pagar_det(detalhe_pagamento(c, e.hoje).into());
    ct.set_pagar_valor(c.valor.numero().into());
    ct.set_pagar_em(data_br(e.hoje, "%d/%m/%Y").into());
    let antes = dias(e.hoje, c.venc) > 0;
    let motivo = if antes { motivos(&e.dados).into_iter().next().unwrap_or_default() } else { String::new() };
    ct.set_pagar_motivo(motivo.into());
    ct.set_pagar_eco(SharedString::new());
    LISTAS.with(|l| l.borrow_mut().pagando = Some(id));
    ct.set_pagar_visivel(true);
}

fn ao_confirmar_pagamento(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    let Some(id) = LISTAS.with(|l| l.borrow().pagando.clone()) else { return };
    let Some(valor) = Centavos::ler(&ct.get_pagar_valor()).filter(|v| v.0 > 0) else {
        servicos::avisar(ui, "⚠️ Escreva o valor pago.");
        return;
    };
    let em = match super::pagas::ler_pago_em(&ct.get_pagar_em(), e.hoje) {
        Ok(em) => em,
        Err(erro) => {
            servicos::avisar(ui, &format!("⚠️ {erro}"));
            return;
        }
    };
    let motivo = ct.get_pagar_motivo().trim().to_owned();
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id == id) else { return };
    if valor.0 < c.valor.0 && motivo.is_empty() {
        servicos::avisar(ui, "⚠️ Escreva o motivo do desconto.");
        return;
    }
    pagar(c, valor, &motivo, em);
    let eco = economia(c);
    let aviso = format!("✅ {} paga{}", c.desc, if eco.0 > 0 { format!(" · economizou {eco}") } else { String::new() });
    servicos::tocar(&e.dados, servicos::Som::Pago);
    LISTAS.with(|l| l.borrow_mut().pagando = None);
    ct.set_pagar_visivel(false);
    servicos::avisar(ui, &aviso);
    gravar(ui, e);
}

fn ao_excluir(ui: &Principal, estado: &Estado, id: Id) {
    let e = estado.borrow();
    let Some(c) = e.dados.contas.iter().find(|c| c.id == id) else { return };
    if c.cartao_id.is_some() && !c.paga {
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
    servicos::confirmar(ui, &format!("Excluir esta conta?{anexos}"), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        excluir(&mut e.dados, &id);
        servicos::avisar(&ui, "🗑️ Conta excluída");
        gravar(&ui, &mut e);
    });
}

/// Roda uma ação da barra de várias com "Desfazer" no aviso (volta as contas e o extrato como estavam).
fn em_massa(ui: &Principal, estado: &Estado, acao: impl FnOnce(&mut Dados, &[Id], NaiveDate) -> Option<String>) {
    let ids = LISTAS.with(|l| l.borrow().sel.clone());
    let mut e = estado.borrow_mut();
    let copia = (e.dados.contas.clone(), e.dados.extrato.clone());
    let hoje = e.hoje;
    let Some(aviso) = acao(&mut e.dados, &ids, hoje) else { return };
    LISTAS.with(|l| l.borrow_mut().sel.clear());
    gravar(ui, &mut e);
    let (fraca, est) = (ui.as_weak(), estado.clone());
    servicos::avisar_com(ui, &aviso, "Desfazer", move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        (e.dados.contas, e.dados.extrato) = copia;
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "↩️ Desfeito");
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
    let com_massa = |acao: fn(&mut Dados, &[Id], NaiveDate) -> Option<String>| {
        let (fraca, est) = (ui.as_weak(), estado.clone());
        move || {
            if let Some(ui) = fraca.upgrade() {
                em_massa(&ui, &est, acao);
            }
        }
    };
    ct.on_massa_pagar(com_massa(|d, ids, hoje| {
        let (n, soma) = pagar_varias(d, ids, hoje);
        servicos::tocar(d, servicos::Som::Pago);
        Some(format!("✅ {n} conta(s) paga(s) · {soma}"))
    }));
    ct.on_massa_excluir(com_massa(|d, ids, _| Some(format!("🗑️ {} conta(s) excluída(s)", excluir_varias(d, ids)))));
    ct.on_massa_duplicar(com_massa(|d, ids, _| {
        let n = ids.iter().filter_map(|id| duplicar(d, id, crate::acesso::novo_id())).count();
        Some(format!("📋 {n} conta(s) copiada(s) para o mês seguinte"))
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_massa_cat(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(cat) =
            LISTAS.with(|l| usize::try_from(i - 1).ok().and_then(|i| l.borrow().cats_massa.get(i).cloned()))
        else {
            return;
        };
        em_massa(&ui, &est, |d, ids, _| {
            Some(format!("🏷️ Categoria mudada em {} conta(s)", mudar_cat_varias(d, ids, &cat)))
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
    let (fraca_vista, est_vista) = (ui.as_weak(), estado.clone());
    ct.on_filtrar(com(|ui, e| {
        LISTAS.with(|l| l.borrow_mut().lim = 0);
        mostrar_lista(ui, e);
    }));
    ct.on_mostrar_mais(com(|ui, e| {
        LISTAS.with(|l| {
            let mut l = l.borrow_mut();
            l.lim = mais_um_tanto(&e.dados, l.lim);
        });
        mostrar_lista(ui, e);
    }));
    ct.on_cancelar(com(|ui, e| limpar_form(ui, e)));
    ct.on_salvar(com(ao_salvar));
    ct.on_desc_pronta(com(ao_sair_da_desc));
    ct.on_cat_mudou(com(ao_mudar_cat));
    ct.on_boleto_mudou(com(ao_colar_boleto));
    ct.on_editar(com_id(ao_editar));
    ct.on_duplicar(com_id(|ui, e, id| {
        if let Some(venc) = duplicar(&mut e.dados, &id, crate::acesso::novo_id()) {
            servicos::avisar(ui, &format!("📋 Copiada para {} — ajuste o valor se mudar", data_br(venc, "%d/%m/%Y")));
            gravar(ui, e);
        }
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ct.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            ao_excluir(&ui, &est, Id(id.to_string()));
        }
    });
    ct.on_pagar(com_id(ao_pagar));
    ct.on_pagar_valor_mudou(com(|ui, e| {
        let ct = ui.global::<Ct>();
        let Some(id) = LISTAS.with(|l| l.borrow().pagando.clone()) else { return };
        if let Some(c) = e.dados.contas.iter().find(|c| c.id == id) {
            ct.set_pagar_eco(texto_economia(c, Centavos::ler(&ct.get_pagar_valor())).into());
        }
    }));
    ct.on_pagar_cancelar(com(|ui, _| {
        LISTAS.with(|l| l.borrow_mut().pagando = None);
        ui.global::<Ct>().set_pagar_visivel(false);
    }));
    ct.on_pagar_ok(com(ao_confirmar_pagamento));
    ct.on_mudar_vista(move |i| {
        if let Some(ui) = fraca_vista.upgrade() {
            let mut e = est_vista.borrow_mut();
            e.dados.cfg.extras.insert("vistaContas".into(), Value::from(if i == 1 { "lista" } else { "grupos" }));
            LISTAS.with(|l| l.borrow_mut().lim = 0);
            gravar(&ui, &mut e);
        }
    });
    ligar_massa(ui, estado);
    ct.on_abrir(com_id(|ui, e, id| {
        ui.global::<Ct>().set_painel_id(id.as_str().into());
        mostrar_painel(ui, e);
    }));
    ct.on_mudar_pago_em(com(super::pagas::ao_mudar_data));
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
        assert_eq!((l_luz.len(), quitadas), (0, 1), "paga não volta nem na busca: está em Contas pagas");
        let busca = Filtros { busca: "agua".into(), ..Filtros::default() };
        assert_eq!(blocos(&dados, &busca, hoje).0.len(), 1, "busca sem acento");
        assert_eq!(chave_conta(&dados.contas[0]), chave_conta(&dados.contas[2]));
        assert_eq!(prazo(&dados.contas[1], hoje), ("Venceu há 5 dias".into(), true));
        assert_eq!(prazo(&dados.contas[4], hoje), ("Vence em 5 dias".into(), true));
        assert!(!prazo(&dados.contas[2], hoje).1);
    }

    #[test]
    fn pagar_com_desconto_juros_e_desfazer() {
        let mut c = conta("1", "Escola", 100_000, "2026-12-20", false);
        let hoje = d("2026-12-15");
        assert!(detalhe_pagamento(&c, hoje).contains("faltam 5 dia(s)"));
        assert_eq!(texto_economia(&c, Some(Centavos(95_000))), "💰 Você economiza R$\u{a0}50,00 (5%).");
        pagar(&mut c, Centavos(95_000), "Pagamento antecipado", hoje);
        assert_eq!(c.paga_em, Some(hoje));
        assert_eq!(
            (c.valor, c.valor_original, economia(&c)),
            (Centavos(95_000), Some(Centavos(100_000)), Centavos(5_000))
        );
        desfazer_pagamento(&mut c);
        assert_eq!((c.paga, c.valor, c.valor_original, c.motivo_desc.clone()), (false, Centavos(100_000), None, None));
        assert_eq!(c.paga_em, None, "desfazer tira a data");
        pagar(&mut c, Centavos(102_000), "", hoje);
        assert_eq!((c.valor, economia(&c)), (Centavos(102_000), Centavos(0)), "juros viram o novo valor");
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
        pagar(&mut dados.contas[0], Centavos(13_000), "Negociação", d("2026-12-09"));
        assert_eq!(duplicar(&mut dados, &Id("a".into()), Id("b".into())), Some(d("2027-01-10")));
        let copia = &dados.contas[1];
        assert_eq!(
            (copia.paga, copia.valor, copia.valor_original),
            (false, Centavos(13_990), None),
            "a cópia volta ao valor cheio"
        );
        assert_eq!(pelo_ultimo(&dados, "internet").unwrap().id.as_str(), "b");
        excluir(&mut dados, &Id("a".into()));
        assert_eq!(dados.contas.len(), 1);
        assert_eq!(sem_sufixo("Geladeira (02/12) "), "Geladeira");
        assert_eq!(ler_data("2026-12-10"), Some(d("2026-12-10")));
        assert_eq!(ler_data("10/12/26"), None, "não é o ano 26");
    }

    #[test]
    fn cards_do_mes() {
        let mut c = conta("1", "Escola", 100_000, "2026-12-20", false);
        pagar(&mut c, Centavos(90_000), "Desconto à vista", d("2026-12-14"));
        let dados = Dados { contas: vec![c, conta("2", "Luz", 20_000, "2026-12-02", false)], ..Dados::default() };
        let k = cards(&dados, AnoMes::new(2026, 12), d("2026-12-15"));
        assert_eq!(k[0].1, "R$\u{a0}200,00");
        assert_eq!(k[1].2, "2 conta(s)");
        assert_eq!(k[3].1, "1", "Luz vencida");
        assert_eq!(k[4].1, "R$\u{a0}100,00");
    }

    #[test]
    fn lote_previa_e_criacao() {
        let p = previa_lote("Geladeira", "150,00", "10/01/2027", 0, "5", "24").unwrap();
        assert_eq!(p.len(), 20, "da 5ª à 24ª");
        assert_eq!(p[0], Parcela { desc: "Geladeira (05/24)".into(), venc: d("2027-01-10"), valor: Centavos(15_000) });
        assert_eq!(p[19].desc, "Geladeira (24/24)");
        assert_eq!(p[1].venc, d("2027-02-10"));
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
        let t: Vec<(&str, usize)> = s.iter().map(|x| (x.titulo.as_str(), x.contas.len())).collect();
        assert_eq!(
            t,
            [
                ("⚠️ Vencidas · 1 conta(s)", 1),
                ("Esta semana (até 20/12/2026) · 2 conta(s)", 2),
                ("Semana de 21/12/2026 a 27/12/2026 · 1 conta(s)", 1)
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
        let hoje = d("2026-12-15");
        assert_eq!(pagar_varias(&mut dados, &ids, hoje), (1, Centavos(10_000)), "a já paga não conta");
        assert_eq!((dados.contas[0].paga_em, dados.contas[1].paga_em), (Some(hoje), None));
        assert_eq!(mudar_cat_varias(&mut dados, &ids, &Id("c".into())), 2);
        assert_eq!(excluir_varias(&mut dados, &ids), 2);
        assert_eq!(dados.contas.len(), 1);
        assert!(dados.contas[0].cat_id.is_none());
    }

    #[test]
    fn painel_da_conta() {
        let mut c = conta("1", "Escola", 100_000, "2026-12-20", false);
        c.obs = Some("Boleto no e-mail".into());
        pagar(&mut c, Centavos(95_000), "Pagamento antecipado", d("2026-12-14"));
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
}
