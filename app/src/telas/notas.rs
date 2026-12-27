//! Tela "Notas, cupons e faturas" (`renderNotas`, `notaPainel`): os documentos presos às contas, com filtros, e o
//! painel lateral em que tudo é editável e salva sozinho a cada campo.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados, ItemNota, Nota};
use fc_core::id::Id;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::lancamentos::{StatusConta, economia, status_conta};
use slint::{ComponentHandle, Model, SharedString, VecModel};

use super::bancos::fmt_doc;
use super::comum::{self, bancos_para, escolhido, gravar, modelo, opcoes};
use super::contas::{cats_em_ordem, ler_data, prazo};
use super::gastos::{dividir, fmt_qtd, ler_qtd, loja_de, nome_prod, vezes};
use crate::estado::{AppEstado, Estado};
use crate::{ArqNp, ItemNp, LinhaNota, Nt, Principal, Resumo, servicos};

/// `ROT_MODELO`, na ordem do filtro "Tipo de documento".
pub const MODELOS: [(&str, &str); 9] = [
    ("Boleto", "💸 Boleto"),
    ("CT-e", "📦 CT-e (transporte)"),
    ("Fatura", "📄 Fatura (luz, água…)"),
    ("Guia", "🏛️ Guia (DARF, DAS…)"),
    ("NF-e", "🧾 NF-e (produto)"),
    ("NFC-e", "🧾 NFC-e (cupom)"),
    ("NFS-e", "🛠️ NFS-e (serviço)"),
    ("Nota", "🧾 Outra nota"),
    ("Recibo", "📝 Recibo"),
];
const CHIPS: [&str; 5] = ["", "produto", "servico", "fatura", "aberto"];
const SITUACOES: [&str; 4] = ["", "aberto", "paga", "vencida"];

fn tem_fatura_anexa(c: &Conta) -> bool {
    c.anexos.iter().flatten().any(|a| a.doc.as_deref() == Some("fatura"))
}

/// `ehDoc`: a conta tem nota, é fatura ou tem uma fatura anexada.
#[must_use]
pub fn eh_doc(c: &Conta) -> bool {
    c.nota.is_some() || c.doc_fatura == Some(true) || tem_fatura_anexa(c)
}

/// `modeloDoc`.
#[must_use]
pub fn modelo_doc(c: &Conta) -> &'static str {
    let m = c.nota.as_ref().and_then(|n| n.modelo.as_deref());
    if c.doc_fatura == Some(true) || m == Some("Fatura") || (c.nota.is_none() && tem_fatura_anexa(c)) {
        return "Fatura";
    }
    MODELOS.iter().map(|(k, _)| *k).find(|k| Some(*k) == m && *k != "Fatura").unwrap_or("Nota")
}

fn rotulo_modelo(k: &str) -> &'static str {
    MODELOS.iter().find(|(m, _)| *m == k).map_or("🧾 Outra nota", |(_, r)| r)
}

/// `GRUPO_DOC`.
pub(super) fn grupo(modelo: &str) -> &'static str {
    match modelo {
        "NFS-e" | "CT-e" => "servico",
        "Fatura" | "Boleto" | "Guia" | "Recibo" => "fatura",
        _ => "produto",
    }
}

fn onde(c: &Conta) -> &str {
    Some(loja_de(c)).filter(|l| !l.is_empty()).unwrap_or(&c.desc)
}

#[derive(Clone, Debug, Default)]
pub struct Filtro {
    pub busca: String,
    /// "", produto, servico, fatura ou aberto.
    pub chip: String,
    pub tipo: String,
    pub loja: String,
    /// "" todas, "-" sem categoria, ou o id.
    pub cat: String,
    pub de: Option<NaiveDate>,
    pub ate: Option<NaiveDate>,
    /// "", paga, aberto (inclui as vencidas) ou vencida.
    pub sit: String,
}

fn sit(c: &Conta, hoje: NaiveDate, alerta: u32) -> &'static str {
    if c.paga {
        "paga"
    } else if status_conta(c, hoje, alerta) == StatusConta::Vencida {
        "vencida"
    } else {
        "aberto"
    }
}

fn passa(c: &Conta, f: &Filtro, hoje: NaiveDate, alerta: u32) -> bool {
    let modelo = modelo_doc(c);
    let chip_ok = match f.chip.as_str() {
        "" => true,
        "aberto" => !c.paga,
        g => grupo(modelo) == g,
    };
    let situ = sit(c, hoje, alerta);
    let busca = sem_acento(&f.busca);
    let texto = || {
        let n = c.nota.as_ref();
        let cnpj = n.and_then(|n| n.cnpj.as_deref()).unwrap_or("");
        let mut partes = vec![c.desc.as_str(), loja_de(c), cnpj, n.and_then(|n| n.chave.as_deref()).unwrap_or("")];
        partes.extend(c.obs.as_deref());
        partes.extend(n.and_then(|n| n.itens.as_ref()).into_iter().flatten().map(|i| i.desc.as_str()));
        sem_acento(&format!("{} {}", partes.join(" "), fmt_doc(cnpj)))
    };
    chip_ok
        && (f.tipo.is_empty() || modelo == f.tipo)
        && (f.loja.is_empty() || onde(c) == f.loja)
        && (f.cat.is_empty() || c.cat_id.as_ref().map_or("-", Id::as_str) == f.cat)
        && f.de.is_none_or(|d| c.venc >= d)
        && f.ate.is_none_or(|d| c.venc <= d)
        && (f.sit.is_empty() || situ == f.sit || (f.sit == "aberto" && situ == "vencida"))
        && (busca.is_empty() || texto().contains(&busca))
}

/// Os documentos filtrados, do mais novo para o mais antigo.
#[must_use]
pub fn lista<'a>(d: &'a Dados, f: &Filtro, hoje: NaiveDate) -> Vec<&'a Conta> {
    let mut l: Vec<&Conta> = d.contas.iter().filter(|c| eh_doc(c) && passa(c, f, hoje, d.cfg.alerta)).collect();
    l.sort_by_key(|c| std::cmp::Reverse(c.venc));
    l
}

/// Os estabelecimentos dos documentos, para o filtro.
fn lojas(d: &Dados) -> Vec<String> {
    let mut l: Vec<String> = d.contas.iter().filter(|c| eh_doc(c)).map(|c| onde(c).to_owned()).collect();
    l.sort_by_cached_key(|x| (sem_acento(x), x.clone()));
    l.dedup();
    l
}

/// As quatro contagens dos cards.
#[must_use]
pub fn cards(d: &Dados, mes: AnoMes) -> Vec<Resumo> {
    let docs: Vec<&Conta> = d.contas.iter().filter(|c| eh_doc(c)).collect();
    let do_mes: Vec<&&Conta> = docs.iter().filter(|c| AnoMes::de(c.venc) == mes).collect();
    let conta = |grupos: &[&str]| docs.iter().filter(|c| grupos.contains(&modelo_doc(c))).count().to_string();
    let card = |rotulo: &str, valor: String, detalhe: String| Resumo {
        rotulo: rotulo.into(),
        valor: valor.into(),
        detalhe: detalhe.into(),
        dinheiro: false,
        ..Resumo::default()
    };
    vec![
        card(
            "Documentos no mês",
            do_mes.len().to_string(),
            do_mes.iter().map(|c| c.valor).sum::<Centavos>().to_string(),
        ),
        card("🧾 Notas de produto", conta(&["NFC-e", "NF-e", "Nota"]), String::new()),
        card("🛠️ Serviço e transporte", conta(&["NFS-e", "CT-e"]), String::new()),
        card("📄 Faturas, guias e recibos", conta(&["Fatura", "Boleto", "Guia", "Recibo"]), String::new()),
    ]
}

// ---------- painel ----------

/// `npNota`: a nota da conta, criada se ainda não tem.
fn nota_mut(c: &mut Conta) -> &mut Nota {
    let m = modelo_doc(c);
    c.nota.get_or_insert_with(|| Nota { modelo: Some(m.into()), itens: Some(Vec::new()), ..Nota::default() })
}

fn itens_mut(c: &mut Conta) -> &mut Vec<ItemNota> {
    nota_mut(c).itens.get_or_insert_with(Vec::new)
}

fn texto(v: &str) -> Option<String> {
    Some(v.to_owned()).filter(|v| !v.is_empty())
}

/// Valor da nota novo, mantendo o desconto (se ainda couber) ou os juros (`case "valor"` e `usarSoma`).
pub(super) fn novo_valor(c: &mut Conta, nb: Centavos) {
    match c.valor_original.map(|o| o - c.valor) {
        Some(d) if d < nb => {
            c.valor_original = Some(nb);
            c.valor = nb - d;
        }
        _ => {
            c.valor = nb;
            c.valor_original = None;
            c.motivo_desc = None;
        }
    }
}

/// O `change` de um campo do painel. `Err` traz o aviso e nada muda.
///
/// # Errors
/// Texto do aviso quando o valor não serve.
pub fn mudar(c: &mut Conta, campo: &str, v: &str, hoje: NaiveDate) -> Result<(), String> {
    let v = v.trim();
    let data = |v: &str| {
        if v.is_empty() {
            Ok(None)
        } else {
            ler_data(v).map(Some).ok_or_else(|| "Data inválida: use dd/mm/aaaa.".to_owned())
        }
    };
    match campo {
        "tipo" => {
            c.doc_fatura = (v == "Fatura").then_some(true);
            nota_mut(c).modelo = Some(v.to_owned());
        }
        "loja" => nota_mut(c).loja = texto(v),
        "desc" if v.is_empty() => return Err("A descrição da conta não pode ficar vazia.".into()),
        "desc" => v.clone_into(&mut c.desc),
        "cnpj" => {
            let d: String = v.chars().filter(char::is_ascii_digit).collect();
            if !d.is_empty() && !fc_import::comum::cnpj_valido(&d) && !fc_import::comum::cpf_valido(&d) {
                return Err("CNPJ ou CPF inválido: confira os números (não foi salvo).".into());
            }
            nota_mut(c).cnpj = texto(&d);
        }
        "cidade" => nota_mut(c).cidade = texto(v),
        "chave" => nota_mut(c).chave = texto(v),
        "emissao" => {
            let e = data(v)?;
            let venc = c.venc;
            nota_mut(c).emissao = e.filter(|e| *e != venc);
        }
        "venc" => c.venc = data(v)?.ok_or("Informe o vencimento.")?,
        "valor" => novo_valor(c, Centavos::ler(v).filter(|n| n.0 > 0).ok_or("Valor inválido.")?),
        "pagaEm" => {
            super::pagas::mudar_data(c, v, hoje)?;
        }
        // campo vazio de quem não tem desconto: os juros, se houver, ficam
        "desconto" if v.is_empty() && economia(c) == Centavos::ZERO => {}
        "desconto" => {
            let base = c.valor_original.unwrap_or(c.valor);
            let d = if v.is_empty() { Some(Centavos(0)) } else { Centavos::ler(v) };
            let d = d.filter(|d| d.0 >= 0 && *d < base).ok_or("O desconto precisa ser menor que o valor da nota.")?;
            if d.0 > 0 {
                c.valor_original = Some(base);
                c.valor = Centavos(base.0 - d.0);
                c.motivo_desc.get_or_insert_with(String::new);
            } else {
                c.valor = base;
                c.valor_original = None;
                c.motivo_desc = None;
            }
        }
        "motivo" if economia(c).0 > 0 => c.motivo_desc = Some(v.to_owned()),
        "obs" => c.obs = texto(v),
        _ => {}
    }
    Ok(())
}

/// O `change` de um campo de item (descrição, quantidade, unidade ou valor unitário).
///
/// # Errors
/// Texto do aviso quando o valor não serve.
pub fn mudar_item(c: &mut Conta, i: usize, campo: &str, v: &str) -> Result<(), String> {
    editar_item(itens_mut(c), i, campo, v)
}

/// O mesmo para uma lista solta de itens (a conferência de "Enviar documentos").
///
/// # Errors
/// Texto do aviso quando o valor não serve.
pub(super) fn editar_item(itens: &mut [ItemNota], i: usize, campo: &str, v: &str) -> Result<(), String> {
    let Some(it) = itens.get_mut(i) else { return Ok(()) };
    let v = v.trim();
    let atual = it.qtd.filter(|q| *q > 0.0).unwrap_or(1.0);
    match campo {
        "desc" => v.clone_into(&mut it.desc),
        "un" => it.un = Some(if v.is_empty() { "un" } else { v }.to_owned()),
        "qtd" => {
            let nq = ler_qtd(v).filter(|q| *q > 0.0).ok_or("Quantidade inválida.")?;
            it.valor = vezes(it.valor, nq / atual);
            it.qtd = Some(nq);
        }
        "unit" => {
            let unit =
                Centavos::ler(if v.is_empty() { "0" } else { v }).filter(|u| u.0 >= 0).ok_or("Valor inválido.")?;
            it.valor = vezes(unit, atual);
        }
        _ => {}
    }
    Ok(())
}

/// Os botões dos itens: novo, subir, descer, excluir e "usar a soma como valor".
pub fn acao_item(c: &mut Conta, acao: &str, k: usize) {
    if acao == "usarSoma" {
        let tot: Centavos = itens_mut(c).iter().map(|i| i.valor).sum();
        if tot.0 > 0 {
            novo_valor(c, tot);
        }
    } else {
        mover_item(itens_mut(c), acao, k);
    }
}

/// Novo, excluir, subir e descer numa lista de itens.
pub(super) fn mover_item(itens: &mut Vec<ItemNota>, acao: &str, k: usize) {
    match acao {
        "novo" => itens.push(ItemNota {
            desc: String::new(),
            qtd: Some(1.0),
            un: Some("un".into()),
            valor: Centavos(0),
            extras: fc_core::entidades::Extras::default(),
        }),
        "excluir" if k < itens.len() => {
            itens.remove(k);
        }
        "subir" if k > 0 && k < itens.len() => itens.swap(k - 1, k),
        "descer" if k + 1 < itens.len() => itens.swap(k, k + 1),
        _ => {}
    }
}

pub(super) fn vazio(i: &ItemNota) -> bool {
    i.desc.trim().is_empty() && i.valor.0 == 0
}

/// `npLimparItens`: itens em branco saem ao fechar ou trocar de nota. Devolve se mudou algo.
pub fn limpar_itens(d: &mut Dados, id: &Id) -> bool {
    let Some(itens) =
        d.contas.iter_mut().find(|c| c.id == *id).and_then(|c| c.nota.as_mut()).and_then(|n| n.itens.as_mut())
    else {
        return false;
    };
    let antes = itens.len();
    itens.retain(|i| !vazio(i));
    itens.len() != antes
}

/// `npSomaHTML`: o texto e se a soma difere do valor da nota.
#[must_use]
pub fn soma(c: &Conta) -> (String, bool) {
    let itens = c.nota.as_ref().and_then(|n| n.itens.as_ref()).map_or(&[][..], Vec::as_slice);
    texto_soma(itens, c.valor_original.unwrap_or(c.valor), "o valor da nota")
}

/// A soma dos itens comparada a `base` ("o valor da nota" no painel, "o valor" na conferência).
#[must_use]
pub(super) fn texto_soma(itens: &[ItemNota], base: Centavos, qual: &str) -> (String, bool) {
    if itens.is_empty() {
        return (String::new(), false);
    }
    let tot: Centavos = itens.iter().map(|i| i.valor).sum();
    let dif = tot.0 - base.0;
    if dif == 0 {
        (format!("Soma dos itens: {tot} · ✓ bate com {qual}"), false)
    } else {
        let quanto = if dif > 0 { "passa" } else { "falta" };
        (format!("Soma dos itens: {tot} · {quanto} {} d{qual}", Centavos(dif.abs())), true)
    }
}

/// `excluirNota`: tira a nota e os arquivos dela; a conta continua.
pub fn tirar_nota(c: &mut Conta) {
    if let Some(a) = c.anexos.as_mut() {
        let doc = |t: &str| t.contains("xml") || t.contains("pdf") || t.starts_with("image");
        a.retain(|a| a.doc.is_none() && !a.tipo.as_deref().is_some_and(doc));
    }
    c.nota = None;
    c.doc_fatura = None;
}

// ---------- tela ----------

fn filtro_da_tela(ui: &Principal, d: &Dados) -> Filtro {
    let nt = ui.global::<Nt>();
    let pos = |i: i32| usize::try_from(i).ok().and_then(|i| i.checked_sub(1));
    Filtro {
        busca: nt.get_busca().into(),
        chip: CHIPS.get(usize::try_from(nt.get_chip()).unwrap_or(0)).unwrap_or(&"").to_string(),
        tipo: pos(nt.get_tipo()).and_then(|i| MODELOS.get(i)).map_or_default(|(k, _)| (*k).to_owned()),
        // pelo nome mostrado: uma nota nova muda a posição das outras lojas e categorias
        loja: escolhido(&nt.get_lojas(), nt.get_loja(), 1)
            .and_then(|n| lojas(d).into_iter().find(|l| nome_prod(l) == n))
            .unwrap_or_default(),
        cat: match nt.get_cat() {
            1 => "-".into(),
            i => escolhido(&nt.get_cats(), i, 2)
                .and_then(|n| cats_em_ordem(d).into_iter().find(|(_, r)| *r == n))
                .map_or_default(|(id, _)| id.as_str().to_owned()),
        },
        de: ler_data(&nt.get_de()),
        ate: ler_data(&nt.get_ate()),
        sit: SITUACOES.get(usize::try_from(nt.get_sit()).unwrap_or(0)).unwrap_or(&"").to_string(),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let nt = ui.global::<Nt>();
    let filtro = filtro_da_tela(ui, d);
    let todas: Vec<&Conta> = d.contas.iter().filter(|c| eh_doc(c)).collect();
    let conta_chip =
        |k: &str| todas.iter().filter(|c| if k == "aberto" { !c.paga } else { grupo(modelo_doc(c)) == k }).count();
    let rotulos = ["Todas", "🧾 Produto", "🛠️ Serviço", "📄 Faturas e guias", "⏳ Em aberto"];
    nt.set_chips(modelo(
        rotulos
            .iter()
            .zip(CHIPS)
            .map(|(r, k)| format!("{r} {}", if k.is_empty() { todas.len() } else { conta_chip(k) }).into())
            .collect(),
    ));
    nt.set_tipos(opcoes(
        std::iter::once("Todos").chain(MODELOS.iter().map(|(_, r)| *r)).map(SharedString::from).collect(),
    ));
    nt.set_lojas(opcoes(std::iter::once("Todos".into()).chain(lojas(d).iter().map(|l| nome_prod(l).into())).collect()));
    nt.set_cats(opcoes(
        ["Todas", "Sem categoria"]
            .into_iter()
            .map(SharedString::from)
            .chain(cats_em_ordem(d).into_iter().map(|(_, n)| n.into()))
            .collect(),
    ));
    let posicao = |i: Option<usize>, antes: usize| i32::try_from(i.map_or(0, |i| i + antes)).unwrap_or(0);
    nt.set_loja(posicao(lojas(d).iter().position(|l| *l == filtro.loja), 1));
    nt.set_cat(match filtro.cat.as_str() {
        "-" => 1,
        c => posicao(cats_em_ordem(d).iter().position(|(id, _)| id.as_str() == c), 2),
    });
    nt.set_cards(modelo(cards(d, e.mes)));
    let docs = lista(d, &filtro, e.hoje);
    nt.set_resumo(
        format!(
            "{} de {} documento(s) · total {}",
            docs.len(),
            todas.len(),
            docs.iter().map(|c| c.valor).sum::<Centavos>()
        )
        .into(),
    );
    nt.set_vazio(
        if todas.is_empty() {
            "Nenhum documento enviado ainda. Use 📤 Enviar documentos."
        } else {
            "Nenhum documento com esses filtros."
        }
        .into(),
    );
    let linhas: Vec<LinhaNota> = docs
        .iter()
        .map(|c| {
            let (sit, urgente) = prazo(c, e.hoje);
            let n = c.nota.as_ref().and_then(|n| n.itens.as_ref()).map_or(0, Vec::len);
            LinhaNota {
                id: c.id.as_str().into(),
                data: comum::dia_curto(c.venc).into(),
                titulo: nome_prod(onde(c)).into(),
                itens: if n > 0 { format!("{n} item(ns)").into() } else { SharedString::new() },
                tipo: rotulo_modelo(modelo_doc(c)).into(),
                total: c.valor.to_string().into(),
                sit: sit.into(),
                urgente,
                paga: c.paga,
            }
        })
        .collect();
    nt.set_largo(super::comum::maior_palavra(linhas.iter().map(|l| l.titulo.as_str()).chain(["Estabelecimento"])));
    nt.set_linhas(modelo(linhas));
    let aberto = nt.get_aberto();
    match d.contas.iter().find(|c| c.id.as_str() == aberto.as_str()).filter(|c| eh_doc(c)) {
        Some(c) => mostrar_painel(ui, d, c, e.hoje),
        None => nt.set_aberto(SharedString::new()),
    }
}

/// Troca as linhas uma a uma quando a quantidade não mudou, para o campo em edição não perder o foco.
pub(super) fn atualizar<T: Clone + PartialEq + 'static>(
    atual: &slint::ModelRc<T>,
    novo: Vec<T>,
) -> Option<slint::ModelRc<T>> {
    let Some(vm) = atual.as_any().downcast_ref::<VecModel<T>>().filter(|vm| vm.row_count() == novo.len()) else {
        return Some(modelo(novo));
    };
    for (i, x) in novo.into_iter().enumerate() {
        if vm.row_data(i).as_ref() != Some(&x) {
            vm.set_row_data(i, x);
        }
    }
    None
}

/// As linhas de itens da tela (painel e conferência).
pub(super) fn linhas_itens(itens: &[ItemNota]) -> Vec<ItemNp> {
    itens
        .iter()
        .map(|i| {
            let q = i.qtd.filter(|q| *q > 0.0).unwrap_or(1.0);
            ItemNp {
                desc: i.desc.as_str().into(),
                qtd: fmt_qtd(q).into(),
                un: i.un.clone().unwrap_or_else(|| "un".into()).into(),
                unit: dividir(i.valor, q).numero().into(),
                total: i.valor.to_string().into(),
            }
        })
        .collect()
}

fn posicao<T>(lista: &[(Id, T)], id: Option<&Id>) -> i32 {
    id.and_then(|id| lista.iter().position(|(x, _)| x == id)).map_or(0, |i| i32::try_from(i + 1).unwrap_or(0))
}

fn mostrar_painel(ui: &Principal, d: &Dados, c: &Conta, hoje: NaiveDate) {
    let nt = ui.global::<Nt>();
    let nota = c.nota.clone().unwrap_or_default();
    let tipo = modelo_doc(c);
    let (sit, urgente) = prazo(c, hoje);
    let eco = economia(c);
    nt.set_p_tipo_rot(rotulo_modelo(tipo).into());
    nt.set_p_titulo(nome_prod(onde(c)).into());
    nt.set_p_total(c.valor.to_string().into());
    nt.set_p_sit(if eco.0 > 0 { format!("{sit} · economizou {eco}") } else { sit }.into());
    nt.set_p_urgente(urgente);
    nt.set_p_tipo(super::comum::indice(&MODELOS.map(|(k, _)| k), &tipo));
    nt.set_p_loja(nota.loja.unwrap_or_default().into());
    nt.set_p_desc(c.desc.as_str().into());
    nt.set_p_cnpj(fmt_doc(nota.cnpj.as_deref().unwrap_or("")).into());
    nt.set_p_cidade(nota.cidade.unwrap_or_default().into());
    nt.set_p_chave(nota.chave.unwrap_or_default().into());
    nt.set_p_emissao(data_br(nota.emissao.unwrap_or(c.venc), "%d/%m/%Y").into());
    nt.set_p_venc(data_br(c.venc, "%d/%m/%Y").into());
    nt.set_p_valor(c.valor_original.unwrap_or(c.valor).numero().into());
    nt.set_p_paga(c.paga);
    nt.set_p_paga_em(c.paga_em.map_or_default(|p| data_br(p, "%d/%m/%Y")).into());
    nt.set_p_desconto(if eco.0 > 0 { eco.numero() } else { String::new() }.into());
    nt.set_p_motivo(c.motivo_desc.clone().unwrap_or_default().into());
    nt.set_p_tem_desconto(eco.0 > 0);
    let cats = cats_em_ordem(d);
    nt.set_p_cats(opcoes(
        std::iter::once("— sem categoria —".into()).chain(cats.iter().map(|(_, n)| n.into())).collect(),
    ));
    nt.set_p_cat(posicao(&cats, c.cat_id.as_ref()));
    let bancos = bancos_para(d, c.banco_id.as_ref());
    nt.set_p_bancos(opcoes(std::iter::once("— nenhum —".into()).chain(bancos.iter().map(|(_, n)| n.into())).collect()));
    nt.set_p_banco(posicao(&bancos, c.banco_id.as_ref()));
    nt.set_p_obs(c.obs.clone().unwrap_or_default().into());
    let itens = linhas_itens(nota.itens.as_deref().unwrap_or_default());
    if let Some(novo) = atualizar(&nt.get_p_itens(), itens) {
        nt.set_p_itens(novo);
    }
    let (texto_soma, difere) = soma(c);
    nt.set_p_soma(texto_soma.into());
    nt.set_p_difere(difere);
    let arqs: Vec<ArqNp> = c
        .anexos
        .iter()
        .flatten()
        .map(|a| {
            let t = a.tipo.as_deref().unwrap_or("");
            ArqNp {
                id: a.id.as_str().into(),
                nome: a.nome.clone().unwrap_or_default().into(),
                icone: if t.contains("pdf") {
                    "📄"
                } else if t.starts_with("image/") {
                    "🖼️"
                } else {
                    "🧾"
                }
                .into(),
            }
        })
        .collect();
    if let Some(novo) = atualizar(&nt.get_p_arqs(), arqs) {
        nt.set_p_arqs(novo);
    }
}

/// Muda a conta aberta no painel e grava; `Err` avisa e volta o painel ao que estava salvo.
fn na_aberta(
    ui: &Principal,
    estado: &Estado,
    aviso: Option<&str>,
    f: impl FnOnce(&mut Conta, NaiveDate) -> Result<(), String>,
) {
    let mut e = estado.borrow_mut();
    let aberto = ui.global::<Nt>().get_aberto();
    let hoje = e.hoje;
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id.as_str() == aberto.as_str()) else { return };
    let antes = c.clone();
    match f(c, hoje) {
        Err(msg) => {
            *c = antes;
            servicos::avisar(ui, &format!("⚠️ {msg}"));
            mostrar(ui, &e);
        }
        Ok(()) if *c == antes => {}
        Ok(()) => {
            if let Some(a) = aviso {
                servicos::avisar(ui, a);
            }
            gravar(ui, &mut e);
        }
    }
}

fn fechar_painel(ui: &Principal, estado: &Estado) {
    let nt = ui.global::<Nt>();
    let id = Id(nt.get_aberto().into());
    nt.set_aberto(SharedString::new());
    let mut e = estado.borrow_mut();
    if limpar_itens(&mut e.dados, &id) {
        gravar(ui, &mut e);
    }
}

fn ligar_filtros(ui: &Principal, estado: &Estado) {
    let nt = ui.global::<Nt>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_filtrar(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_limpar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let nt = ui.global::<Nt>();
        for set in [Nt::set_busca, Nt::set_de, Nt::set_ate] {
            set(&nt, SharedString::new());
        }
        for set in [Nt::set_chip, Nt::set_tipo, Nt::set_loja, Nt::set_cat, Nt::set_sit] {
            set(&nt, 0);
        }
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_abrir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let nt = ui.global::<Nt>();
        if nt.get_aberto() != id {
            fechar_painel(&ui, &est);
            nt.set_aberto(id);
        }
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_fechar(move || {
        if let Some(ui) = fraca.upgrade() {
            fechar_painel(&ui, &est);
            mostrar(&ui, &est.borrow());
        }
    });
}

fn ligar_campos(ui: &Principal, estado: &Estado) {
    let nt = ui.global::<Nt>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_mudar(move |campo, v| {
        if let Some(ui) = fraca.upgrade() {
            na_aberta(&ui, &est, Some("💾 Salvo"), |c, hoje| mudar(c, &campo, &v, hoje));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_escolher(move |campo, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let idx = usize::try_from(i).unwrap_or(0);
        let escolhido = {
            let e = est.borrow();
            let aberto = ui.global::<Nt>().get_aberto();
            let Some(c) = e.dados.contas.iter().find(|c| c.id.as_str() == aberto.as_str()) else { return };
            let lista = match campo.as_str() {
                "tipo" => MODELOS.iter().map(|(k, _)| (Id((*k).into()), String::new())).collect(),
                "cat" => cats_em_ordem(&e.dados),
                _ => bancos_para(&e.dados, c.banco_id.as_ref()),
            };
            // tipo não tem a opção "nenhum" na frente
            let i = if campo == "tipo" { Some(idx) } else { idx.checked_sub(1) };
            i.and_then(|i| lista.into_iter().nth(i)).map(|(id, _)| id)
        };
        na_aberta(&ui, &est, Some("💾 Salvo"), move |c, hoje| match campo.as_str() {
            "tipo" => escolhido.map_or(Ok(()), |m| mudar(c, "tipo", m.as_str(), hoje)),
            "cat" => {
                c.cat_id = escolhido;
                Ok(())
            }
            _ => {
                c.banco_id = escolhido;
                Ok(())
            }
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_item(move |i, campo, v| {
        if let Some(ui) = fraca.upgrade() {
            na_aberta(&ui, &est, None, |c, _| mudar_item(c, usize::try_from(i).unwrap_or(usize::MAX), &campo, &v));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_acao_item(move |acao, k| {
        let Some(ui) = fraca.upgrade() else { return };
        let k = usize::try_from(k).unwrap_or(usize::MAX);
        let pergunta = if acao == "excluir" {
            let e = est.borrow();
            let aberto = ui.global::<Nt>().get_aberto();
            e.dados
                .contas
                .iter()
                .find(|c| c.id.as_str() == aberto.as_str())
                .and_then(|c| c.nota.as_ref()?.itens.as_ref()?.get(k))
                .filter(|it| !vazio(it))
                .map(|it| {
                    let nome = if it.desc.is_empty() { "sem descrição" } else { &it.desc };
                    format!("Excluir o item “{nome}” ({})?", it.valor)
                })
        } else {
            None
        };
        let aviso = (acao == "usarSoma").then_some("💾 Valor da nota = soma dos itens");
        let (fraca, est) = (fraca.clone(), est.clone());
        let feito = move || {
            if let Some(ui) = fraca.upgrade() {
                na_aberta(&ui, &est, aviso, |c, _| {
                    acao_item(c, &acao, k);
                    Ok(())
                });
            }
        };
        match pergunta {
            Some(p) => servicos::confirmar(&ui, &p, feito),
            None => feito(),
        }
    });
}

fn ligar_arquivos(ui: &Principal, estado: &Estado) {
    let nt = ui.global::<Nt>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_arq_abrir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            super::comprovante::abrir(&ui, &est, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_arq_nome(move |id, nome| {
        let Some(ui) = fraca.upgrade() else { return };
        na_aberta(&ui, &est, Some("💾 Arquivo renomeado"), |c, _| {
            let nome = nome.trim();
            if nome.is_empty() {
                return Err("O nome do arquivo não pode ficar vazio.".into());
            }
            if let Some(a) = c.anexos.iter_mut().flatten().find(|a| a.id.as_str() == id.as_str()) {
                a.nome = Some(nome.to_owned());
            }
            Ok(())
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_arq_tirar(move |id, nome| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (fraca.clone(), est.clone());
        servicos::confirmar(
            &ui,
            &format!("Excluir o arquivo “{nome}”? Ele é apagado deste aparelho."),
            move || {
                let Some(ui) = fraca.upgrade() else { return };
                na_aberta(&ui, &est, Some("🗑️ Arquivo excluído"), |c, _| {
                    if let Some(a) = c.anexos.as_mut() {
                        a.retain(|a| a.id.as_str() != id.as_str());
                    }
                    Ok(())
                });
            },
        );
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_tirar_nota(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let pergunta = {
            let e = est.borrow();
            let aberto = ui.global::<Nt>().get_aberto();
            let Some(c) = e.dados.contas.iter().find(|c| c.id.as_str() == aberto.as_str()) else { return };
            let mut so_conta = c.clone();
            tirar_nota(&mut so_conta);
            let n = c.anexos.as_ref().map_or(0, Vec::len) - so_conta.anexos.as_ref().map_or(0, Vec::len);
            let arqs = if n > 0 { format!(" {n} arquivo(s) da nota serão apagados.") } else { String::new() };
            format!("Tirar a nota de “{}”?{arqs} A conta a pagar continua.", c.desc)
        };
        let (fraca, est) = (fraca.clone(), est.clone());
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            na_aberta(&ui, &est, Some("🗑️ Nota tirada; a conta continua"), |c, _| {
                tirar_nota(c);
                Ok(())
            });
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    nt.on_excluir(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(ui.global::<Nt>().get_aberto().into());
        let pergunta = {
            let e = est.borrow();
            let Some(c) = e.dados.contas.iter().find(|c| c.id == id) else { return };
            let n = c.anexos.as_ref().map_or(0, Vec::len);
            let arqs = if n > 0 { format!(" Os {n} arquivo(s) também serão apagados.") } else { String::new() };
            format!("Excluir a nota e a conta “{}” ({})?{arqs}", c.desc, c.valor)
        };
        let (fraca, est) = (fraca.clone(), est.clone());
        super::comum::confirmar_exclusao(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            super::contas::excluir(&mut e.dados, &id);
            ui.global::<Nt>().set_aberto(SharedString::new());
            servicos::avisar(&ui, "🗑️ Nota e conta excluídas");
            gravar(&ui, &mut e);
        });
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    ligar_filtros(ui, estado);
    ligar_campos(ui, estado);
    ligar_arquivos(ui, estado);
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::Anexo;

    fn doc(id: &str, venc: &str, modelo: &str, paga: bool) -> Conta {
        let mut c: Conta = serde_json::from_value(serde_json::json!({
            "id": id, "desc": format!("Conta {id}"), "valor": 100, "venc": venc, "paga": paga
        }))
        .unwrap();
        c.nota = Some(Nota { modelo: Some(modelo.into()), loja: Some(format!("Loja {id}")), ..Nota::default() });
        c
    }

    #[test]
    fn modelo_grupo_e_filtros() {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let mut d = Dados::default();
        d.contas.push(doc("a", "2026-12-01", "NFC-e", true));
        d.contas.push(doc("b", "2026-12-10", "NFS-e", false));
        let mut f = doc("c", "2026-12-20", "Boleto", false);
        f.doc_fatura = Some(true);
        d.contas.push(f);
        let mut sem = doc("d", "2026-12-05", "x", false);
        sem.nota = None;
        d.contas.push(sem);
        assert_eq!(modelo_doc(&d.contas[2]), "Fatura", "docFatura manda");
        assert_eq!(modelo_doc(&doc("e", "2026-12-01", "Xis", false)), "Nota");
        let ids = |f: &Filtro| lista(&d, f, hoje).iter().map(|c| c.id.as_str().to_owned()).collect::<Vec<_>>();
        assert_eq!(ids(&Filtro::default()), ["c", "b", "a"], "só documentos, do mais novo");
        assert_eq!(ids(&Filtro { chip: "servico".into(), ..Filtro::default() }), ["b"]);
        assert_eq!(ids(&Filtro { chip: "aberto".into(), ..Filtro::default() }), ["c", "b"]);
        assert_eq!(ids(&Filtro { sit: "vencida".into(), ..Filtro::default() }), ["b"]);
        assert_eq!(
            ids(&Filtro { sit: "aberto".into(), ..Filtro::default() }),
            ["c", "b"],
            "em aberto inclui as vencidas"
        );
        assert_eq!(ids(&Filtro { busca: "LOJA A".into(), ..Filtro::default() }), ["a"]);
        assert_eq!(ids(&Filtro { cat: "-".into(), tipo: "NFC-e".into(), ..Filtro::default() }), ["a"]);
        let c = cards(&d, AnoMes::new(2026, 12));
        let v: Vec<&str> = c.iter().map(|c| c.valor.as_str()).collect();
        assert_eq!(v, ["3", "1", "1", "1"]);
    }

    #[test]
    fn painel_edita_tudo() {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let mut c = doc("a", "2026-12-01", "NFC-e", false);
        assert!(mudar(&mut c, "desc", " ", hoje).is_err());
        assert!(mudar(&mut c, "cnpj", "11.111.111/1111-11", hoje).is_err());
        mudar(&mut c, "cnpj", "11.222.333/0001-81", hoje).unwrap();
        assert_eq!(c.nota.as_ref().unwrap().cnpj.as_deref(), Some("11222333000181"));
        mudar(&mut c, "emissao", "01/12/2026", hoje).unwrap();
        assert_eq!(c.nota.as_ref().unwrap().emissao, None, "emissão igual ao vencimento não é guardada");
        mudar(&mut c, "tipo", "Fatura", hoje).unwrap();
        assert_eq!((c.doc_fatura, modelo_doc(&c)), (Some(true), "Fatura"));
        // pagar com desconto, depois mudar o valor da nota: o desconto continua
        (c.paga, c.paga_em) = (true, Some(hoje));
        assert!(mudar(&mut c, "pagaEm", "16/12/2026", hoje).is_err(), "depois de hoje");
        assert_eq!(c.paga_em, Some(hoje));
        assert!(mudar(&mut c, "desconto", "1,00", hoje).is_err(), "desconto do tamanho da nota");
        mudar(&mut c, "desconto", "0,10", hoje).unwrap();
        assert_eq!((c.valor, c.valor_original), (Centavos(90), Some(Centavos(100))));
        mudar(&mut c, "valor", "2,00", hoje).unwrap();
        assert_eq!((c.valor, c.valor_original), (Centavos(190), Some(Centavos(200))));
        mudar(&mut c, "desconto", "", hoje).unwrap();
        assert_eq!((c.valor, c.valor_original), (Centavos(200), None));
        // paga com juros: passar pelo campo do desconto vazio não tira os juros, e o valor novo os mantém
        (c.valor, c.valor_original) = (Centavos(220), Some(Centavos(200)));
        mudar(&mut c, "desconto", "", hoje).unwrap();
        assert_eq!((c.valor, c.valor_original), (Centavos(220), Some(Centavos(200))));
        mudar(&mut c, "valor", "3,00", hoje).unwrap();
        assert_eq!((c.valor, c.valor_original), (Centavos(320), Some(Centavos(300))));
        (c.valor, c.valor_original) = (Centavos(200), None);
        // itens
        acao_item(&mut c, "novo", 0);
        acao_item(&mut c, "novo", 0);
        mudar_item(&mut c, 0, "desc", "Arroz").unwrap();
        mudar_item(&mut c, 0, "unit", "1,50").unwrap();
        mudar_item(&mut c, 0, "qtd", "2").unwrap();
        assert!(mudar_item(&mut c, 0, "qtd", "0").is_err());
        let it = &c.nota.as_ref().unwrap().itens.as_ref().unwrap()[0];
        assert_eq!((it.qtd, it.valor), (Some(2.0), Centavos(300)));
        assert_eq!(soma(&c), ("Soma dos itens: R$\u{a0}3,00 · passa R$\u{a0}1,00 do valor da nota".into(), true));
        acao_item(&mut c, "descer", 0);
        assert_eq!(c.nota.as_ref().unwrap().itens.as_ref().unwrap()[1].desc, "Arroz");
        acao_item(&mut c, "usarSoma", 0);
        assert_eq!(c.valor, Centavos(300));
        let mut d = Dados::default();
        d.contas.push(c);
        assert!(limpar_itens(&mut d, &Id("a".into())), "o item em branco sai");
        assert_eq!(d.contas[0].nota.as_ref().unwrap().itens.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn tirar_a_nota_mantem_a_conta_e_os_comprovantes() {
        let mut c = doc("a", "2026-12-01", "NF-e", true);
        let anexo = |id: &str, tipo: &str, doc: Option<&str>| Anexo {
            id: Id(id.into()),
            nome: Some(id.into()),
            tipo: Some(tipo.into()),
            doc: doc.map(Into::into),
            extras: fc_core::entidades::Extras::default(),
        };
        c.anexos = Some(vec![anexo("xml", "text/xml", Some("produto")), anexo("txt", "text/plain", None)]);
        tirar_nota(&mut c);
        assert!(c.nota.is_none() && !eh_doc(&c));
        assert_eq!(c.anexos.unwrap().len(), 1, "o comprovante que não é da nota fica");
    }
}
