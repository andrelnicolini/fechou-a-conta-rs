//! Tela "Com o que gastei" (`renderGastos`, `prodPainel`): os itens das notas somados por produto.

use chrono::NaiveDate;
use fc_core::data::AnoMes;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::id::Id;
use fc_core::regras::categorizacao::sem_acento;
use serde_json::Value;
use slint::{ComponentHandle, Model, SharedString};

use super::comum::{self, gravar, modelo, opcoes};
use crate::estado::{AppEstado, Estado};
use crate::{CompraProd, Gs, LinhaProd, PrecoLoja, Principal, Resumo, servicos};

/// `nomeProd`: o que vem da nota todo em maiúsculas aparece só com a primeira letra maiúscula.
#[must_use]
pub fn nome_prod(s: &str) -> String {
    if s.chars().any(char::is_lowercase) {
        return s.to_owned();
    }
    let mut c = s.chars();
    c.next().map_or_else(String::new, |p| p.to_string() + &c.as_str().to_lowercase())
}

/// `fmtQtd`: até 3 casas, vírgula decimal e ponto nos milhares.
#[must_use]
pub fn fmt_qtd(q: f64) -> String {
    let s = format!("{:.3}", (q * 1000.0).round() / 1000.0);
    let (int, dec) = s.split_once('.').unwrap_or((&s, ""));
    let (sinal, int) = int.strip_prefix('-').map_or(("", int), |i| ("-", i));
    let mut milhar = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            milhar.push('.');
        }
        milhar.push(ch);
    }
    let dec = dec.trim_end_matches('0');
    if dec.is_empty() { format!("{sinal}{milhar}") } else { format!("{sinal}{milhar},{dec}") }
}

pub(super) fn loja_de(c: &Conta) -> &str {
    c.nota.as_ref().and_then(|n| n.loja.as_deref()).unwrap_or("")
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompraItem {
    pub cid: Id,
    pub idx: usize,
    pub data: NaiveDate,
    pub loja: String,
    pub qtd: f64,
    pub un: String,
    pub valor: Centavos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Produto {
    pub k: String,
    pub desc: String,
    pub un: String,
    /// Da mais recente para a mais antiga.
    pub compras: Vec<CompraItem>,
}

impl Produto {
    #[must_use]
    pub fn qtd(&self) -> f64 {
        (self.compras.iter().map(|c| c.qtd).sum::<f64>() * 100.0).round() / 100.0
    }
    #[must_use]
    pub fn valor(&self) -> Centavos {
        self.compras.iter().map(|c| c.valor).sum()
    }
}

/// `itensPorProduto`: na ordem em que aparecem (como o Map do original), cada compra com a posição na nota.
pub fn produtos(d: &Dados, filtro: impl Fn(&Conta) -> bool) -> Vec<Produto> {
    let mut g: Vec<Produto> = Vec::new();
    for c in d.contas.iter().filter(|c| filtro(c)) {
        let Some(itens) = c.nota.as_ref().and_then(|n| n.itens.as_ref()) else { continue };
        for (idx, i) in itens.iter().enumerate() {
            let k = sem_acento(&i.desc);
            let pos = g.iter().position(|x| x.k == k).unwrap_or_else(|| {
                let un = i.un.clone().unwrap_or_default();
                g.push(Produto { k: k.clone(), desc: i.desc.clone(), un, compras: Vec::new() });
                g.len() - 1
            });
            let loja = Some(loja_de(c)).filter(|l| !l.is_empty()).unwrap_or(&c.desc).to_owned();
            g[pos].compras.push(CompraItem {
                cid: c.id.clone(),
                idx,
                data: c.venc,
                loja,
                qtd: i.qtd.filter(|q| *q != 0.0).unwrap_or(1.0),
                un: i.un.clone().unwrap_or_default(),
                valor: i.valor,
            });
        }
    }
    for p in &mut g {
        p.compras.sort_by_key(|c| std::cmp::Reverse(c.data));
    }
    g
}

#[derive(Clone, Debug, Default)]
pub struct Filtro {
    pub busca: String,
    pub loja: String,
    pub de: Option<NaiveDate>,
    pub ate: Option<NaiveDate>,
    /// 0 mais gasto, 1 mais comprado, 2 nome, 3 compra mais recente.
    pub ordem: i32,
}

impl Filtro {
    fn no_periodo(&self, c: &Conta) -> bool {
        self.de.is_none_or(|de| c.venc >= de) && self.ate.is_none_or(|ate| c.venc <= ate)
    }
}

/// Os produtos filtrados e ordenados como o original.
#[must_use]
pub fn filtrados(d: &Dados, f: &Filtro) -> Vec<Produto> {
    let busca = sem_acento(&f.busca);
    let mut l: Vec<Produto> = produtos(d, |c| f.no_periodo(c) && (f.loja.is_empty() || loja_de(c) == f.loja))
        .into_iter()
        .filter(|p| p.k.contains(&busca))
        .collect();
    match f.ordem {
        2 => l.sort_by_key(|a| sem_acento(&a.desc)),
        1 => l.sort_by(|a, b| b.compras.len().cmp(&a.compras.len()).then(b.valor().cmp(&a.valor()))),
        3 => l.sort_by(|a, b| b.compras[0].data.cmp(&a.compras[0].data)),
        _ => l.sort_by_key(|p| std::cmp::Reverse(p.valor())),
    }
    l
}

/// `valor / qtd` em centavos, arredondado.
pub(super) fn dividir(v: Centavos, q: f64) -> Centavos {
    if q == 0.0 {
        return v;
    }
    vezes(v, 1.0 / q)
}

/// `valor × qtd` em centavos, arredondado.
pub(super) fn vezes(v: Centavos, q: f64) -> Centavos {
    // shortcut: preço por unidade em f64, como o original; valores de nota cabem com folga no f64
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "centavos de uma nota fiscal")]
    Centavos((v.0 as f64 * q).round() as i64)
}

/// Quantidade escrita em português ("1.234,5").
pub(super) fn ler_qtd(s: &str) -> Option<f64> {
    s.trim().replace('.', "").replace(',', ".").parse().ok().filter(|q: &f64| q.is_finite())
}

fn linha(p: &Produto) -> LinhaProd {
    let u = &p.compras[0];
    let mut onde: Vec<String> = Vec::new();
    for c in &p.compras {
        let n = nome_prod(&c.loja);
        if !onde.contains(&n) {
            onde.push(n);
        }
    }
    LinhaProd {
        k: p.k.as_str().into(),
        nome: nome_prod(&p.desc).into(),
        compras: p.compras.len().to_string().into(),
        qtd: format!("{} {}", fmt_qtd(p.qtd()), p.un).trim().into(),
        total: p.valor().to_string().into(),
        medio: dividir(p.valor(), p.qtd()).to_string().into(),
        ultimo: dividir(u.valor, u.qtd).to_string().into(),
        ultima: comum::dia(u.data).into(),
        onde: onde.join(", ").into(),
    }
}

fn filtro_da_tela(ui: &Principal, d: &Dados, m: AnoMes) -> Filtro {
    let gs = ui.global::<Gs>();
    let (de, ate) = super::comissoes::periodo(&gs.get_de(), &gs.get_ate(), &gs.get_busca(), m);
    Filtro {
        busca: gs.get_busca().into(),
        loja: super::comum::escolhido(&gs.get_lojas(), gs.get_loja(), 1)
            .and_then(|n| lojas(d).into_iter().find(|l| *l == n))
            .unwrap_or_default(),
        de,
        ate,
        // o menu está em ordem alfabética
        ordem: usize::try_from(gs.get_ordem()).ok().and_then(|i| [3, 1, 0, 2].get(i).copied()).unwrap_or(0),
    }
}

/// As lojas das notas com itens, em ordem.
fn lojas(d: &Dados) -> Vec<String> {
    let mut l: Vec<String> = d
        .contas
        .iter()
        .filter(|c| c.nota.as_ref().is_some_and(|n| n.itens.as_ref().is_some_and(|i| !i.is_empty())))
        .map(|c| loja_de(c).to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    l.sort_by_cached_key(|x| (sem_acento(x), x.clone()));
    l.dedup();
    l
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let gs = ui.global::<Gs>();
    let f = filtro_da_tela(ui, d, e.mes);
    let tem_itens = |c: &Conta| c.nota.as_ref().is_some_and(|n| n.itens.as_ref().is_some_and(|i| !i.is_empty()));
    let notas = d.contas.iter().filter(|c| tem_itens(c) && f.no_periodo(c)).count();
    let nomes = lojas(d);
    let pos = nomes.iter().position(|l| *l == f.loja).map_or(0, |i| i + 1);
    gs.set_lojas(opcoes(std::iter::once("Todos".into()).chain(nomes.into_iter().map(SharedString::from)).collect()));
    gs.set_loja(i32::try_from(pos).unwrap_or(0));
    let lista = filtrados(d, &f);
    let total: Centavos = lista.iter().map(Produto::valor).sum();
    let mut cards = vec![
        Resumo {
            rotulo: "Total em produtos".into(),
            valor: total.to_string().into(),
            detalhe: format!("{notas} nota(s) e cupom(ns)").into(),
            dinheiro: true,
            tom: 2,
            ..Resumo::default()
        },
        Resumo {
            rotulo: "Produtos diferentes".into(),
            valor: lista.len().to_string().into(),
            detalhe: SharedString::new(),
            dinheiro: false,
            ..Resumo::default()
        },
    ];
    let mais_gasto = lista.iter().max_by_key(|p| p.valor());
    // o primeiro com mais compras, como o sort estável do original
    let mais_comprado = lista.iter().rev().max_by_key(|p| p.compras.len());
    if let Some(p) = mais_gasto {
        cards.push(Resumo {
            rotulo: "Onde mais gastei".into(),
            valor: nome_prod(&p.desc).into(),
            detalhe: p.valor().to_string().into(),
            dinheiro: false,
            ..Resumo::default()
        });
    }
    cards.push(Resumo {
        rotulo: "Mais comprado".into(),
        valor: mais_comprado.map_or_else(|| "—".into(), |p| nome_prod(&p.desc)).into(),
        detalhe: mais_comprado.map_or_default(|p| format!("{} compra(s)", p.compras.len())).into(),
        dinheiro: false,
        ..Resumo::default()
    });
    gs.set_cards(modelo(cards));
    gs.set_vazio(
        if d.contas.iter().any(tem_itens) {
            "Nenhum produto neste período. Mude o mês no topo, escreva as datas ou busque o produto."
        } else {
            "Envie notas ou cupons em Notas fiscais: os produtos aparecem aqui, somados."
        }
        .into(),
    );
    let linhas: Vec<LinhaProd> = lista.iter().map(linha).collect();
    gs.set_largo_nome(super::comum::maior_palavra(linhas.iter().map(|l| l.nome.as_str()).chain(["Produto"])));
    gs.set_largo_onde(super::comum::maior_palavra(linhas.iter().map(|l| l.onde.as_str()).chain(["comprei"])));
    gs.set_linhas(modelo(linhas));
    // o painel só é refeito depois de salvar ou excluir, para não perder o que está sendo digitado nele
    let aberto = gs.get_aberto();
    if !aberto.is_empty() && !produtos(d, |_| true).iter().any(|p| p.k == aberto.as_str()) {
        gs.set_aberto(SharedString::new());
    }
}

/// `abrirProdPainel`: o produto `k` com todas as compras (sem os filtros da lista).
fn abrir_painel(ui: &Principal, d: &Dados, k: &str) {
    let gs = ui.global::<Gs>();
    let todos = produtos(d, |_| true);
    let Some(p) = todos.iter().find(|p| p.k == k) else {
        gs.set_aberto(SharedString::new());
        return;
    };
    gs.set_aberto(k.into());
    gs.set_p_titulo(nome_prod(&p.desc).into());
    gs.set_p_nome(nome_prod(&p.desc).into());
    let mut outros: Vec<&Produto> = todos.iter().filter(|x| x.k != k).collect();
    outros.sort_by_key(|x| sem_acento(&x.desc));
    gs.set_p_juntar(opcoes(
        std::iter::once("— não juntar —".into()).chain(outros.iter().map(|x| nome_prod(&x.desc).into())).collect(),
    ));
    gs.set_p_junto(0);
    let precos = preco_por_loja(p);
    // numa loja só não há o que comparar
    gs.set_p_precos(modelo(if precos.len() < 2 {
        Vec::new()
    } else {
        let um = |(loja, v, em): (String, Centavos, NaiveDate)| PrecoLoja {
            loja: loja.into(),
            valor: v.to_string().into(),
            em: comum::dia(em).into(),
        };
        precos.into_iter().map(um).collect()
    }));
    gs.set_p_mudou(mudanca(p).unwrap_or_default().into());
    gs.set_p_compras(modelo(
        p.compras
            .iter()
            .map(|c| CompraProd {
                id: format!("{}:{}", c.cid.as_str(), c.idx).into(),
                data: comum::dia(c.data).into(),
                loja: nome_prod(&c.loja).into(),
                qtd: fmt_qtd(c.qtd).into(),
                un: c.un.as_str().into(),
                valor: c.valor.numero().into(),
                garantia: garantia(d, c).map_or_default(|g| comum::dia(g).into()),
            })
            .collect(),
    ));
}

/// O último preço por unidade em cada loja, do mais barato para o mais caro.
fn preco_por_loja(p: &Produto) -> Vec<(String, Centavos, NaiveDate)> {
    let mut l: Vec<(String, Centavos, NaiveDate)> = Vec::new();
    // as compras vêm da mais recente para a mais antiga
    for c in &p.compras {
        let loja = nome_prod(&c.loja);
        if !l.iter().any(|x| x.0 == loja) {
            l.push((loja, dividir(c.valor, c.qtd), c.data));
        }
    }
    l.sort_by_key(|x| x.1);
    l
}

/// Quanto o preço por unidade mudou da compra de antes para a última.
fn mudanca(p: &Produto) -> Option<String> {
    let [agora, antes, ..] = p.compras.as_slice() else { return None };
    let (antes, agora) = (dividir(antes.valor, antes.qtd), dividir(agora.valor, agora.qtd));
    (antes != agora && antes.0 > 0)
        .then(|| format!("{} na última compra: de {antes} para {agora}", super::compras::variacao(antes, agora)))
}

fn ler_ref(r: &str) -> Option<(Id, usize)> {
    let (cid, idx) = r.split_once(':')?;
    Some((Id(cid.to_owned()), idx.parse().ok()?))
}

/// Uma compra como está escrita no painel.
#[derive(Clone, Debug, Default)]
pub struct Edicao {
    pub id: String,
    pub qtd: String,
    pub un: String,
    pub valor: String,
}

/// O `submit` de `fProd`: renomeia (ou junta) e grava quantidade, unidade e valor de cada compra. Devolve a
/// chave nova do produto.
pub fn salvar_produto(d: &mut Dados, novo: &str, edicoes: &[Edicao]) -> Option<String> {
    let novo = novo.trim();
    if novo.is_empty() {
        return None;
    }
    for ed in edicoes {
        let Some((cid, idx)) = ler_ref(&ed.id) else { continue };
        let Some(it) = d
            .contas
            .iter_mut()
            .find(|c| c.id == cid)
            .and_then(|c| c.nota.as_mut())
            .and_then(|n| n.itens.as_mut())
            .and_then(|i| i.get_mut(idx))
        else {
            continue;
        };
        if !it.extras.contains_key("orig") {
            it.extras.insert("orig".into(), Value::String(it.desc.clone()));
        }
        novo.clone_into(&mut it.desc);
        it.un = Some(ed.un.trim().to_owned()).filter(|u| !u.is_empty());
        if let Some(q) = ler_qtd(&ed.qtd).filter(|q| *q > 0.0) {
            it.qtd = Some(q);
        }
        if let Some(v) = Centavos::ler(&ed.valor).filter(|v| v.0 >= 0) {
            it.valor = v;
        }
    }
    Some(sem_acento(novo))
}

/// Quantidade e valor em branco ficam como estavam; escritos, precisam ser números.
fn edicao_valida(x: &Edicao) -> bool {
    (x.qtd.trim().is_empty() || ler_qtd(&x.qtd).is_some_and(|q| q > 0.0))
        && (x.valor.trim().is_empty() || Centavos::ler(&x.valor).is_some_and(|v| v.0 >= 0))
}

fn garantia(d: &Dados, c: &CompraItem) -> Option<NaiveDate> {
    let nota = d.contas.iter().find(|x| x.id == c.cid)?.nota.as_ref()?;
    nota.itens.as_ref()?.get(c.idx)?.extras.get("garantia")?.as_str()?.parse().ok()
}

/// Dá a garantia de `meses`, contados da emissão da nota. Devolve o último dia dela.
pub fn dar_garantia(d: &mut Dados, r: &str, meses: u32) -> Option<NaiveDate> {
    let (cid, idx) = ler_ref(r)?;
    let c = d.contas.iter_mut().find(|c| c.id == cid)?;
    let compra = c.nota.as_ref()?.emissao.unwrap_or(c.venc);
    let ate = compra.checked_add_months(chrono::Months::new(meses))?;
    let item = c.nota.as_mut()?.itens.as_mut()?.get_mut(idx)?;
    item.extras.insert("garantia".into(), Value::String(ate.to_string()));
    Some(ate)
}

/// Tira o item da nota (o valor da conta não muda).
pub fn excluir_item(d: &mut Dados, r: &str) -> bool {
    let Some((cid, idx)) = ler_ref(r) else { return false };
    let Some(itens) =
        d.contas.iter_mut().find(|c| c.id == cid).and_then(|c| c.nota.as_mut()).and_then(|n| n.itens.as_mut())
    else {
        return false;
    };
    if idx >= itens.len() {
        return false;
    }
    itens.remove(idx);
    true
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let gs = ui.global::<Gs>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_filtrar(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_limpar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let gs = ui.global::<Gs>();
        for set in [Gs::set_busca, Gs::set_de, Gs::set_ate] {
            set(&gs, SharedString::new());
        }
        gs.set_loja(0);
        gs.set_ordem(2);
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_abrir(move |k| {
        if let Some(ui) = fraca.upgrade() {
            abrir_painel(&ui, &est.borrow().dados, &k);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_salvar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let gs = ui.global::<Gs>();
        let mut e = est.borrow_mut();
        // juntar: as compras ficam com o nome do produto escolhido
        let alvo = usize::try_from(gs.get_p_junto()).ok().filter(|i| *i > 0).and_then(|i| {
            let k = gs.get_aberto();
            let mut outros: Vec<Produto> =
                produtos(&e.dados, |_| true).into_iter().filter(|x| x.k != k.as_str()).collect();
            outros.sort_by_key(|x| sem_acento(&x.desc));
            outros.into_iter().nth(i - 1).map(|p| p.desc)
        });
        let novo = alvo.clone().unwrap_or_else(|| gs.get_p_nome().into());
        let edicoes: Vec<Edicao> = gs
            .get_p_compras()
            .iter()
            .map(|c| Edicao { id: c.id.into(), qtd: c.qtd.into(), un: c.un.into(), valor: c.valor.into() })
            .collect();
        if let Some(ruim) = edicoes.iter().find(|x| !edicao_valida(x)) {
            let txt =
                format!("⚠️ Não salvei: “{}” ou “{}” não dá para ler como quantidade e valor.", ruim.qtd, ruim.valor);
            return servicos::avisar(&ui, &txt);
        }
        let Some(k) = salvar_produto(&mut e.dados, &novo, &edicoes) else {
            servicos::avisar(&ui, "⚠️ Escreva o nome do produto.");
            return;
        };
        servicos::avisar(
            &ui,
            &alvo.map_or_else(|| "💾 Produto salvo".into(), |a| format!("🔗 Juntado com “{}”", nome_prod(&a))),
        );
        gs.set_aberto(k.as_str().into());
        gravar(&ui, &mut e);
        abrir_painel(&ui, &e.dados, &k);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_garantia(move |r, meses| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(ate) = dar_garantia(&mut e.dados, &r, meses.unsigned_abs()) else { return };
        // só a linha dela muda: o que está sendo escrito no painel continua
        let compras = ui.global::<Gs>().get_p_compras();
        if let Some((i, mut c)) = compras.iter().enumerate().find(|x| x.1.id == r) {
            c.garantia = comum::dia(ate).into();
            compras.set_row_data(i, c);
        }
        gravar(&ui, &mut e);
        servicos::avisar(&ui, &format!("🛡️ Garantia até {}: aviso 30 dias antes", comum::dia(ate)));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    gs.on_excluir_item(move |r| {
        let Some(ui) = fraca.upgrade() else { return };
        let pergunta = {
            let e = est.borrow();
            let Some((cid, idx)) = ler_ref(&r) else { return };
            let Some(c) = e.dados.contas.iter().find(|c| c.id == cid) else { return };
            let Some(it) = c.nota.as_ref().and_then(|n| n.itens.as_ref()).and_then(|i| i.get(idx)) else { return };
            let onde = Some(loja_de(c)).filter(|l| !l.is_empty()).unwrap_or(&c.desc);
            format!(
                "Tirar “{}” ({}) da nota de {} em {}? O valor da conta não muda.",
                nome_prod(&it.desc),
                it.valor,
                nome_prod(onde),
                comum::dia(c.venc)
            )
        };
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            if excluir_item(&mut e.dados, &r) {
                gravar(&ui, &mut e);
                let k = ui.global::<Gs>().get_aberto();
                abrir_painel(&ui, &e.dados, &k);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::{Extras, ItemNota, Nota};

    fn conta(id: &str, venc: &str, loja: &str, itens: &[(&str, f64, i64)]) -> Conta {
        let mut c: Conta = serde_json::from_value(serde_json::json!({
            "id": id, "desc": "Compra", "valor": 10, "venc": venc, "paga": true
        }))
        .unwrap();
        c.nota = Some(Nota {
            loja: Some(loja.into()),
            cnpj: None,
            cidade: None,
            modelo: None,
            chave: None,
            url: None,
            numero: None,
            emissao: None,
            lida: None,
            total: None,
            itens: Some(
                itens
                    .iter()
                    .map(|(d, q, v)| ItemNota {
                        desc: (*d).into(),
                        qtd: Some(*q),
                        un: Some("UN".into()),
                        valor: Centavos(*v),
                        extras: Extras::default(),
                    })
                    .collect(),
            ),
            extras: Extras::default(),
        });
        c
    }

    #[test]
    fn mais_barato_por_loja_e_quanto_mudou() {
        let nota = |id: &str, loja: &str, venc: &str, itens: serde_json::Value| serde_json::json!({ "id": id, "desc": loja, "valor": 1, "venc": venc, "nota": { "loja": loja, "itens": itens } });
        let d: Dados = serde_json::from_value(serde_json::json!({ "contas": [
            nota("1", "Mercado A", "2026-10-01", serde_json::json!([{ "desc": "Arroz", "qtd": 2, "valor": 4_000 }, { "desc": "Sal", "valor": 300 }])),
            nota("2", "Mercado B", "2026-11-01", serde_json::json!([{ "desc": "ARROZ", "valor": 2_500 }])),
            nota("3", "Mercado A", "2026-12-01", serde_json::json!([{ "desc": "Arroz", "valor": 2_200 }]))
        ]}))
        .unwrap();
        let l = produtos(&d, |_| true);
        let v: Vec<_> = preco_por_loja(&l[0]).into_iter().map(|p| (p.0, p.1.0)).collect();
        assert_eq!(v, [("Mercado A".into(), 2_200), ("Mercado B".into(), 2_500)], "vale o último preço de cada loja");
        assert!(mudanca(&l[0]).unwrap().starts_with("▼ 12%"));
        assert_eq!(mudanca(&l[1]), None, "o sal só foi comprado uma vez");
    }

    #[test]
    fn nome_e_quantidade() {
        assert_eq!(nome_prod("ARROZ TIPO 1"), "Arroz tipo 1");
        assert_eq!(nome_prod("Arroz Tipo 1"), "Arroz Tipo 1");
        assert_eq!(fmt_qtd(2.0), "2");
        assert_eq!(fmt_qtd(1.5), "1,5");
        assert_eq!(fmt_qtd(0.3335), "0,334");
        assert_eq!(fmt_qtd(12345.0), "12.345");
    }

    #[test]
    fn soma_filtra_junta_e_exclui() {
        let mut d = Dados::default();
        d.contas.push(conta("a", "2026-11-10", "Mercado A", &[("ARROZ", 2.0, 2_000), ("FEIJÃO", 1.0, 800)]));
        d.contas.push(conta("b", "2026-12-05", "Mercado B", &[("Arroz", 1.0, 1_100), ("feijao preto", 1.0, 900)]));
        let l = filtrados(&d, &Filtro::default());
        assert_eq!(l.iter().map(|p| p.k.as_str()).collect::<Vec<_>>(), ["arroz", "feijao preto", "feijao"]);
        assert_eq!(l[0].valor(), Centavos(3_100));
        assert_eq!(l[0].qtd(), 3.0);
        assert_eq!(l[0].compras[0].data.to_string(), "2026-12-05", "a mais recente primeiro");
        let so_b = Filtro { loja: "Mercado B".into(), ..Filtro::default() };
        assert_eq!(filtrados(&d, &so_b).len(), 2);
        let dez = Filtro { de: NaiveDate::from_ymd_opt(2026, 12, 1), busca: "FEIJ".into(), ..Filtro::default() };
        assert_eq!(filtrados(&d, &dez).len(), 1);
        // juntar "feijao preto" com "FEIJÃO" e corrigir o valor
        let ed = [Edicao { id: "b:1".into(), qtd: "2".into(), un: "kg".into(), valor: "9,50".into() }];
        assert_eq!(salvar_produto(&mut d, "FEIJÃO", &ed).as_deref(), Some("feijao"));
        let it = &d.contas[1].nota.as_ref().unwrap().itens.as_ref().unwrap()[1];
        assert_eq!(
            (it.desc.as_str(), it.qtd, it.un.as_deref(), it.valor),
            ("FEIJÃO", Some(2.0), Some("kg"), Centavos(950))
        );
        let e =
            |qtd: &str, valor: &str| edicao_valida(&Edicao { qtd: qtd.into(), valor: valor.into(), ..ed[0].clone() });
        assert!(e("", "") && e("1,5", "9,50") && !e("dois", "9,50") && !e("1", "9,5O"));
        assert_eq!(it.extras["orig"], "feijao preto");
        assert_eq!(filtrados(&d, &Filtro::default()).len(), 2);
        assert!(excluir_item(&mut d, "a:0"));
        assert!(!excluir_item(&mut d, "a:9"));
        assert_eq!(d.contas[0].nota.as_ref().unwrap().itens.as_ref().unwrap().len(), 1);
    }
}
