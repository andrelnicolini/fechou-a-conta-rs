//! Tela "Faturas dos cartões" (`renderCartoes`, `cartoesDesenhados`): compras parceladas nas faturas do mês, o
//! cadastro dos cartões e as faturas como contas a pagar (`sincronizar_faturas`).

use fc_core::data::{AnoMes, MESES, MESES_LONGOS, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Cartao, Compra, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::{bancos_ativos, mes_de};
use fc_core::regras::cartao::{
    fatura_inicial, fatura_paga, limite_usado, parcelas, sincronizar_faturas, totais, venc_fatura,
};
use fc_core::regras::categorizacao::aprender;
use fc_core::regras::compras::{etiquetas, guardar_etiquetas};
use slint::{Color, ComponentHandle, SharedString};

use super::comum::{self, BANDEIRAS, com, com_id, conhecido, cor, gravar, modelo, opcoes, rotulo_cat, selo};
use super::contas::{cats_em_ordem, ler_data};
use crate::estado::{AppEstado, Estado};
use crate::{CartaoDes, Cc, LinhaCompra, Principal, servicos};

fn nome_mes(m: AnoMes) -> String {
    format!("{}/{}", MESES_LONGOS[m.mes as usize - 1], m.ano)
}

/// `corCartao`: o ícone do banco conhecido pelo nome do cartão; senão, o do banco que paga a fatura. A cor escolhida
/// para o cartão vale por cima, e depois dela a do banco que paga.
#[must_use]
pub fn selo_cartao(d: &Dados, c: &Cartao) -> (Color, Color, String) {
    let b = c.banco_id.as_ref().and_then(|id| d.bancos.iter().find(|b| b.id == *id));
    let nome = b.filter(|_| conhecido(&c.nome).is_none()).map_or(&c.nome, |b| &b.nome);
    // o símbolo escolhido para o cartão vale antes: ele pode não ser de conta nenhuma
    let simbolo = c.extras.get("simbolo").or(b.and_then(|b| b.extras.get("simbolo")));
    selo(nome, c.cor.as_deref().or(b.and_then(|b| b.cor.as_deref())), simbolo.and_then(serde_json::Value::as_str))
}

/// O apelido (`apelido`) ou os 4 últimos números (`final4`) do cartão, se foram preenchidos.
pub fn campo<'a>(c: &'a Cartao, k: &str) -> &'a str {
    c.extras.get(k).and_then(serde_json::Value::as_str).unwrap_or("")
}

/// Guarda o apelido ou os 4 últimos números (vazio tira). O número inteiro do cartão nunca é guardado.
///
/// # Errors
/// `final4` que não tem 4 números.
pub fn por_campo(c: &mut Cartao, k: &str, t: &str) -> Result<bool, String> {
    let t = t.trim();
    if k == "final4" && !t.is_empty() && (t.len() != 4 || !t.bytes().all(|b| b.is_ascii_digit())) {
        return Err("Escreva só os 4 últimos números do cartão.".into());
    }
    let mudou = campo(c, k) != t;
    if t.is_empty() {
        c.extras.remove(k);
    } else {
        c.extras.insert(k.into(), t.into());
    }
    Ok(mudou)
}

/// Posição em `BANDEIRAS` da bandeira escolhida para o cartão.
pub fn bandeira(c: &Cartao) -> Option<usize> {
    let chave = c.extras.get("bandeira")?.as_str()?;
    BANDEIRAS.iter().position(|b| b.0 == chave)
}

/// Guarda a bandeira (posição em `BANDEIRAS`; `None` tira).
pub fn por_bandeira(c: &mut Cartao, qual: Option<usize>) {
    match qual.and_then(|i| BANDEIRAS.get(i)) {
        Some(b) => c.extras.insert("bandeira".into(), b.0.into()),
        None => c.extras.remove("bandeira"),
    };
}

#[derive(Clone, Debug, Default)]
pub struct NovoCartao {
    pub nome: String,
    pub limite: String,
    pub fecha: String,
    pub vence: String,
    pub banco_id: Option<Id>,
    /// Posição em `BANDEIRAS`.
    pub bandeira: Option<usize>,
    pub apelido: String,
    pub final4: String,
}

/// `aoEnviar("fCartao")`.
///
/// # Errors
/// Nome vazio, dia fora de 1 a 31 ou limite ilegível.
pub fn adicionar_cartao(d: &mut Dados, f: &NovoCartao, id: Id) -> Result<(), String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome do cartão.".into());
    }
    let (Some(fecha), Some(vence)) = (ler_dia(&f.fecha), ler_dia(&f.vence)) else {
        return Err("Dias de fechamento e vencimento vão de 1 a 31.".into());
    };
    let limite = if f.limite.trim().is_empty() {
        None
    } else {
        Some(Centavos::ler(&f.limite).ok_or("Escreva o limite como valor (ex.: 1.234,56).")?).filter(|v| v.0 > 0)
    };
    let mut c = Cartao {
        id,
        nome: nome.to_owned(),
        fecha,
        vence,
        limite,
        banco_id: f.banco_id.clone(),
        cor: None,
        extras: Extras::default(),
    };
    por_bandeira(&mut c, f.bandeira);
    por_campo(&mut c, "apelido", &f.apelido)?;
    por_campo(&mut c, "final4", &f.final4)?;
    d.cartoes.push(c);
    Ok(())
}

fn ler_dia(t: &str) -> Option<u32> {
    t.trim().parse().ok().filter(|d| (1..=31).contains(d))
}

/// Muda o dia do fechamento ou do vencimento; quem chama atualiza as faturas.
///
/// # Errors
/// Dia fora de 1 a 31.
pub fn mudar_dia(d: &mut Dados, id: &Id, fecha: bool, t: &str) -> Result<bool, String> {
    let dia = ler_dia(t).ok_or("O dia vai de 1 a 31.")?;
    let Some(c) = d.cartoes.iter_mut().find(|c| c.id == *id) else { return Ok(false) };
    let alvo = if fecha { &mut c.fecha } else { &mut c.vence };
    let mudou = *alvo != dia;
    *alvo = dia;
    Ok(mudou)
}

/// Fechar no dia `t` passa alguma compra para outra fatura, num cartão que já tem fatura paga?
#[must_use]
pub fn mexe_em_fatura_paga(d: &Dados, id: &Id, t: &str) -> bool {
    let (Some(fecha), Some(c)) = (ler_dia(t), d.cartoes.iter().find(|c| c.id == *id)) else { return false };
    let novo = Cartao { fecha, ..c.clone() };
    d.contas.iter().any(|f| f.paga && f.cartao_id.as_ref() == Some(id))
        && d.compras.iter().any(|cp| cp.cartao_id == *id && fatura_inicial(c, cp) != fatura_inicial(&novo, cp))
}

/// Troca a conta que paga a fatura; as faturas em aberto que saíam da antiga acompanham.
pub fn mudar_banco(d: &mut Dados, id: &Id, banco: Option<&Id>) -> bool {
    let Some(c) = d.cartoes.iter_mut().find(|c| c.id == *id) else { return false };
    if c.banco_id.as_ref() == banco {
        return false;
    }
    let antigo = std::mem::replace(&mut c.banco_id, banco.cloned());
    for f in d.contas.iter_mut().filter(|f| !f.paga && f.cartao_id.as_ref() == Some(id) && f.banco_id == antigo) {
        f.banco_id = banco.cloned();
    }
    true
}

#[derive(Clone, Debug, Default)]
pub struct NovaCompra {
    pub cartao_id: Option<Id>,
    pub desc: String,
    pub cat_id: Option<Id>,
    pub valor: String,
    pub data: String,
    pub parcelas: String,
    /// Dinheiro de volta: entra na fatura com sinal de menos.
    pub estorno: bool,
    pub tags: String,
}

/// `aoEnviar("fCompra")`: confere o que foi escrito. `antes` é a compra que está sendo editada.
///
/// # Errors
/// Sem cartão, sem descrição, ou valor, data ou parcelas que não dá para ler.
pub fn ler_compra(d: &Dados, f: &NovaCompra, antes: Option<&Compra>, novo: Id) -> Result<Compra, String> {
    let Some(cartao) = f.cartao_id.clone().filter(|id| d.cartoes.iter().any(|c| c.id == *id)) else {
        return Err("Cadastre um cartão primeiro (em Cadastros › Cartões).".into());
    };
    let desc = f.desc.trim();
    if desc.is_empty() {
        return Err("Escreva a descrição da compra.".into());
    }
    let valor = Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Informe o valor da compra.")?;
    let data = ler_data(&f.data).ok_or("Escreva a data da compra no formato dd/mm/aaaa.")?;
    let parcelas = match f.parcelas.trim() {
        _ if f.estorno => 1,
        "" => 1,
        t => t.parse().ok().filter(|n| (1..=99).contains(n)).ok_or("Escreva as parcelas: de 1 a 99.")?,
    };
    let mut extras = antes.map_or_else(Extras::default, |a| a.extras.clone());
    if antes.is_some_and(|a| a.data != data || a.cartao_id != cartao) {
        // a fatura volta a ser a da data
        extras.remove("fatura");
    }
    guardar_etiquetas(&mut extras, &f.tags);
    Ok(Compra {
        id: antes.map_or(novo, |a| a.id.clone()),
        cartao_id: cartao,
        desc: desc.to_owned(),
        cat_id: f.cat_id.clone(),
        valor: if f.estorno { -valor } else { valor },
        data,
        parcelas,
        extras,
    })
}

/// A primeira fatura já paga em que a compra cairia. `None`: nenhuma, ou a edição não mudou o valor nem as faturas.
#[must_use]
pub fn cai_em_paga(d: &Dados, cp: &Compra, antes: Option<&Compra>) -> Option<AnoMes> {
    let ps = parcelas(cp, &d.cartoes);
    if antes.is_some_and(|a| a.cartao_id == cp.cartao_id && parcelas(a, &d.cartoes) == ps) {
        return None;
    }
    ps.into_iter().map(|p| p.ym).find(|m| fatura_paga(d, &cp.cartao_id, *m))
}

/// A primeira fatura do cartão ainda não paga, a partir desta.
fn proxima_aberta(d: &Dados, cartao: &Id, mut m: AnoMes) -> AnoMes {
    while fatura_paga(d, cartao, m) {
        m = m.somar(1);
    }
    m
}

/// Guarda a compra, nova ou editada, e atualiza as faturas. Devolve a fatura em que ela começa.
pub fn guardar_compra(d: &mut Dados, cp: Compra, mut novo_id: impl FnMut() -> Id) -> AnoMes {
    if let Some(cat) = cp.cat_id.clone().filter(|_| cp.valor.0 > 0) {
        aprender(d, &cp.desc, &cat);
    }
    let cartao = d.cartoes.iter().find(|c| c.id == cp.cartao_id);
    let fatura = cartao.map_or_else(|| AnoMes::de(cp.data), |c| fatura_inicial(c, &cp));
    match d.compras.iter_mut().find(|x| x.id == cp.id) {
        Some(x) => *x = cp,
        None => d.compras.push(cp),
    }
    sincronizar_faturas(d, &mut novo_id);
    fatura
}

/// `excluirCartao` antes da confirmação.
#[must_use]
pub fn impedimento_cartao(d: &Dados, id: &Id) -> Option<String> {
    let n = d.compras.iter().filter(|cp| cp.cartao_id == *id).count();
    (n > 0).then(|| format!("Este cartão tem {n} compra(s). Exclua as compras antes."))
}

/// `excluirCompra` depois do "sim": as parcelas saem das faturas.
pub fn excluir_compra(d: &mut Dados, id: &Id, mut novo_id: impl FnMut() -> Id) {
    d.compras.retain(|cp| cp.id != *id);
    sincronizar_faturas(d, &mut novo_id);
}

fn cartoes_ids(d: &Dados) -> Vec<Id> {
    d.cartoes.iter().map(|c| c.id.clone()).collect()
}

/// `cartoesDesenhados`: um cartão por cartão, com a fatura do mês e o limite.
fn desenhos(d: &Dados, m: AnoMes, do_mes: &[(&Compra, u32, Centavos)]) -> Vec<CartaoDes> {
    let faturas = totais(d);
    let do_cartao = |id: &Id| {
        // com o estorno que sobrou da fatura anterior, como na conta a pagar
        faturas.iter().find(|((c, ym), _)| c == id && *ym == m).map_or_else(
            || do_mes.iter().filter(|(cp, ..)| cp.cartao_id == *id).map(|(.., v)| *v).sum::<Centavos>(),
            |x| x.1,
        )
    };
    d.cartoes
        .iter()
        .map(|c| {
            let (fundo, letra, inicial) = selo_cartao(d, c);
            let marca = bandeira(c).map(|i| BANDEIRAS[i]);
            let usado = limite_usado(d, c);
            let pct = c.limite.map(|l| (usado.0.saturating_mul(100) / l.0.max(1)).clamp(0, 100));
            CartaoDes {
                id: c.id.as_str().into(),
                nome: c.nome.as_str().into(),
                apelido: campo(c, "apelido").into(),
                final4: campo(c, "final4").into(),
                cor: fundo,
                tinta: letra,
                inicial: inicial.into(),
                bandeira: marca.map_or_default(|b| b.1.into()),
                cor_bandeira: marca.map_or_default(|b| cor(b.2)),
                rotulo: format!("Fatura de {}", MESES[m.mes as usize - 1]).into(),
                valor: do_cartao(&c.id).to_string().into(),
                venc: format!("vence {} · fecha dia {}", comum::dia(venc_fatura(c, m)), c.fecha).into(),
                pct: pct.map_or(-1.0, |p| f32::from(u8::try_from(p).unwrap_or(100))),
                limite: match (c.limite, pct) {
                    (Some(lim), Some(pc)) => format!("{pc}% do limite · disponível {}", lim - usado),
                    _ => "sem limite cadastrado".into(),
                }
                .into(),
            }
        })
        .collect()
}

/// As parcelas que caem na fatura do mês, pela data da compra.
fn do_mes(d: &Dados, m: AnoMes) -> Vec<(&Compra, u32, Centavos)> {
    let mut l: Vec<_> = d
        .compras
        .iter()
        .flat_map(|cp| parcelas(cp, &d.cartoes).into_iter().filter(|p| p.ym == m).map(move |p| (cp, p.n, p.valor)))
        .collect();
    l.sort_by_key(|(cp, ..)| cp.data);
    l
}

/// Os cartões com a fatura do mês e quanto do limite já foi usado.
pub fn faturas(d: &Dados, m: AnoMes) -> Vec<CartaoDes> {
    desenhos(d, m, &do_mes(d, m))
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, m) = (&e.dados, e.mes);
    let cc = ui.global::<Cc>();
    if !cc.get_filtro().is_empty() && !d.cartoes.iter().any(|c| c.id.as_str() == cc.get_filtro().as_str()) {
        cc.set_filtro(SharedString::new());
    }
    let filtro = cc.get_filtro();
    if cc.get_data().is_empty() {
        cc.set_data(data_br(e.hoje).into());
    }
    let do_mes = do_mes(d, m);
    cc.set_desenhos(modelo(desenhos(d, m, &do_mes)));
    let filtradas: Vec<&(&Compra, u32, Centavos)> =
        do_mes.iter().filter(|(cp, ..)| filtro.is_empty() || cp.cartao_id.as_str() == filtro.as_str()).collect();
    let nome_cartao = |id: &Id| d.cartoes.iter().find(|c| c.id == *id).map_or("", |c| c.nome.as_str());
    let filtro_nome = d.cartoes.iter().find(|c| c.id.as_str() == filtro.as_str()).map(|c| c.nome.as_str());
    cc.set_titulo(
        format!("Compras nas faturas de {}{}", nome_mes(m), filtro_nome.map_or_default(|n| format!(" · {n}"))).into(),
    );
    cc.set_vazio(
        if d.cartoes.is_empty() {
            "Cadastre seu cartão em Cadastros › Cartões."
        } else {
            "Nenhuma compra nas faturas deste mês. Use as setas do alto para ver outros meses."
        }
        .into(),
    );
    cc.set_compras(modelo(
        filtradas
            .iter()
            .map(|(cp, n, v)| {
                let (cat, cat_cor) = rotulo_cat(d, cp.cat_id.as_ref());
                LinhaCompra {
                    id: cp.id.as_str().into(),
                    data: comum::dia(cp.data).into(),
                    cartao: nome_cartao(&cp.cartao_id).into(),
                    desc: cp.desc.as_str().into(),
                    cat: cat.into(),
                    cat_cor,
                    parcela: if cp.parcelas > 1 { format!("{n}/{}", cp.parcelas) } else { "à vista".into() }.into(),
                    valor: v.to_string().into(),
                    estorno: v.0 < 0,
                }
            })
            .collect(),
    ));
    cc.set_total(filtradas.iter().map(|(.., v)| *v).sum::<Centavos>().to_string().into());
    cc.set_largo_cartao(comum::maior_palavra(
        filtradas.iter().map(|(cp, ..)| nome_cartao(&cp.cartao_id)).chain(["Cartão"]),
    ));
    cc.set_largo_desc(comum::maior_palavra(filtradas.iter().map(|(cp, ..)| cp.desc.as_str()).chain(["Descrição"])));
    let cats: Vec<String> = filtradas.iter().map(|(cp, ..)| rotulo_cat(d, cp.cat_id.as_ref()).0).collect();
    cc.set_largo_cat(comum::maior_palavra(cats.iter().map(String::as_str).chain(["Categoria"])));
    let nomes = |primeiro: Option<&str>, resto: Vec<String>| {
        opcoes(primeiro.into_iter().map(SharedString::from).chain(resto.into_iter().map(SharedString::from)).collect())
    };
    cc.set_cartoes_form(nomes(None, d.cartoes.iter().map(|c| c.nome.clone()).collect()));
    if cc.get_cartao() >= i32::try_from(d.cartoes.len()).unwrap_or(0) {
        cc.set_cartao(0);
    }
    cc.set_cats_form(nomes(Some("— sem categoria —"), cats_em_ordem(d).into_iter().map(|(_, n)| n).collect()));
    cc.set_bandeiras_form(nomes(Some("— escolher —"), BANDEIRAS.iter().map(|b| b.1.to_owned()).collect()));
    cc.set_bancos_form(nomes(Some("— sem conta bancária —"), bancos_ativos(d).map(|b| b.nome.clone()).collect()));
}

/// "Adicionar" ou "Salvar alteração" da compra. Se ela cairia numa fatura já paga, pergunta antes o que fazer.
fn ao_salvar_compra(ui: &Principal, estado: &Estado) {
    let cc = ui.global::<Cc>();
    let e = estado.borrow();
    let d = &e.dados;
    let cat = usize::try_from(cc.get_cat()).unwrap_or(0);
    let f = NovaCompra {
        cartao_id: cartoes_ids(d).get(usize::try_from(cc.get_cartao()).unwrap_or(0)).cloned(),
        desc: cc.get_desc().into(),
        cat_id: cat.checked_sub(1).and_then(|i| cats_em_ordem(d).into_iter().nth(i)).map(|(id, _)| id),
        valor: cc.get_valor().into(),
        data: cc.get_data().into(),
        parcelas: cc.get_parcelas().into(),
        estorno: cc.get_estorno(),
        tags: cc.get_tags().into(),
    };
    let antes = d.compras.iter().find(|cp| cp.id.as_str() == cc.get_editando().as_str());
    let cp = match ler_compra(d, &f, antes, crate::acesso::novo_id()) {
        Ok(cp) => cp,
        Err(erro) => return servicos::erro_form(ui, &erro),
    };
    let antes = antes.cloned();
    drop(e);
    lancar(ui, estado, cp, antes.as_ref());
}

/// Guarda a compra; se cair numa fatura já paga, pergunta antes em qual ela fica.
pub fn lancar(ui: &Principal, estado: &Estado, mut cp: Compra, antes: Option<&Compra>) {
    let e = estado.borrow();
    let d = &e.dados;
    let paga = cai_em_paga(d, &cp, antes);
    let prox = paga.map(|m| proxima_aberta(d, &cp.cartao_id, m));
    drop(e);
    let (Some(paga), Some(prox)) = (paga, prox) else { return terminar_compra(ui, estado, cp) };
    let o_que = if cp.valor.0 < 0 { "Este estorno já estava descontado no" } else { "Esta compra já estava no" };
    let pergunta = format!("A fatura de {} já está paga. {o_que} valor que você pagou?", nome_mes(paga));
    let (fraca, est, como_esta) = (ui.as_weak(), estado.clone(), cp.clone());
    cp.extras.insert("fatura".into(), prox.to_string().into());
    let (fraca2, est2) = (fraca.clone(), est.clone());
    servicos::escolher(
        ui,
        &pergunta,
        ("Sim, já estava", move || {
            if let Some(ui) = fraca.upgrade() {
                terminar_compra(&ui, &est, como_esta);
            }
        }),
        (&format!("Não: vai para a de {}", nome_mes(prox)), move || {
            if let Some(ui) = fraca2.upgrade() {
                terminar_compra(&ui, &est2, cp);
            }
        }),
    );
}

fn terminar_compra(ui: &Principal, estado: &Estado, cp: Compra) {
    let cc = ui.global::<Cc>();
    let feito = match (cc.get_editando().is_empty(), cp.valor.0 < 0) {
        (false, _) => "✏️ Compra atualizada: está",
        (true, true) => "↩️ Estorno lançado",
        (true, false) => "💳 Compra lançada",
    };
    let data = cp.data;
    let mut e = estado.borrow_mut();
    let fatura = guardar_compra(&mut e.dados, cp, crate::acesso::novo_id);
    // continua no mesmo cartão e na mesma data; mostra o mês da fatura em que a compra caiu
    limpar_compra(&cc);
    // na aba Marketplace o mês é o da compra
    e.mes = if e.vis == "marketplace" { mes_de(&e.dados.cfg, data) } else { fatura };
    servicos::fechar_form(ui);
    servicos::avisar(ui, &format!("{feito} na fatura de {}", nome_mes(fatura)));
    gravar(ui, &mut e);
}

/// O formulário de compra em branco, menos o cartão e a data.
pub fn limpar_compra(cc: &Cc) {
    cc.set_desc(SharedString::new());
    cc.set_tags(SharedString::new());
    cc.set_valor(SharedString::new());
    cc.set_parcelas("1".into());
    cc.set_cat(0);
    cc.set_editando(SharedString::new());
    cc.set_estorno(false);
}

/// A compra nova já preenchida (o lançamento de uma assinatura), por cima da tela que estiver aberta.
pub fn abrir_nova(ui: &Principal, e: &AppEstado, cp: &Compra) {
    mostrar(ui, e);
    preencher(ui, e, cp, false);
    ui.global::<Cc>().set_editando(SharedString::new());
}

/// Abre o formulário com uma compra: para editar, ou para lançar o estorno dela.
fn abrir_compra(ui: &Principal, e: &AppEstado, id: &Id, estornar: bool) {
    if let Some(cp) = e.dados.compras.iter().find(|cp| cp.id == *id) {
        preencher(ui, e, cp, estornar);
    }
}

fn preencher(ui: &Principal, e: &AppEstado, cp: &Compra, estornar: bool) {
    let d = &e.dados;
    let pos = |p: Option<usize>| p.and_then(|i| i32::try_from(i).ok());
    let cc = ui.global::<Cc>();
    cc.set_cartao(pos(cartoes_ids(d).iter().position(|c| *c == cp.cartao_id)).unwrap_or(0));
    let cat = cats_em_ordem(d).iter().position(|(c, _)| Some(c) == cp.cat_id.as_ref());
    cc.set_cat(pos(cat).map_or(0, |i| i + 1));
    cc.set_desc(if estornar { format!("Estorno · {}", cp.desc) } else { cp.desc.clone() }.into());
    cc.set_valor(cp.valor.abs().numero().into());
    cc.set_tags(etiquetas(&cp.extras).join(", ").into());
    cc.set_data(data_br(if estornar { e.hoje } else { cp.data }).into());
    cc.set_parcelas(if estornar { 1 } else { cp.parcelas }.to_string().into());
    cc.set_estorno(estornar || cp.valor.0 < 0);
    cc.set_editando(if estornar { SharedString::new() } else { cp.id.as_str().into() });
    ui.global::<crate::Form>().set_aberto("cartoes".into());
}

fn ao_adicionar_cartao(ui: &Principal, e: &mut AppEstado) {
    let cc = ui.global::<Cc>();
    let banco = usize::try_from(cc.get_banco()).unwrap_or(0);
    let f = NovoCartao {
        nome: cc.get_nome().into(),
        limite: cc.get_limite().into(),
        fecha: cc.get_fecha().into(),
        vence: cc.get_vence().into(),
        banco_id: banco.checked_sub(1).and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone()),
        bandeira: usize::try_from(cc.get_bandeira()).ok().and_then(|i| i.checked_sub(1)),
        apelido: cc.get_apelido().into(),
        final4: cc.get_final4().into(),
    };
    match adicionar_cartao(&mut e.dados, &f, crate::acesso::novo_id()) {
        Ok(()) => {
            for set in [Cc::set_nome, Cc::set_limite, Cc::set_fecha, Cc::set_vence, Cc::set_apelido, Cc::set_final4] {
                set(&cc, SharedString::new());
            }
            cc.set_banco(0);
            cc.set_bandeira(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, "💳 Cartão adicionado");
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cc = ui.global::<Cc>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_salvar_compra(move || {
        if let Some(ui) = fraca.upgrade() {
            ao_salvar_compra(&ui, &est);
        }
    });
    cc.on_editar_compra(com_id(ui, estado, |ui, e, id| abrir_compra(ui, e, &id, false)));
    cc.on_estornar(com_id(ui, estado, |ui, e, id| abrir_compra(ui, e, &id, true)));
    cc.on_adicionar_cartao(com(ui, estado, ao_adicionar_cartao));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_filtrar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let cc = ui.global::<Cc>();
        cc.set_filtro(if cc.get_filtro() == id { SharedString::new() } else { id });
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_excluir_compra(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let pergunta = {
            let e = est.borrow();
            let Some(cp) = e.dados.compras.iter().find(|cp| cp.id == id) else { return };
            let vezes = if cp.parcelas > 1 { format!(" em {}x", cp.parcelas) } else { String::new() };
            format!("Excluir a compra “{}” ({}{vezes})? Todas as parcelas saem das faturas.", cp.desc, cp.valor)
        };
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            excluir_compra(&mut e.dados, &id, crate::acesso::novo_id);
            gravar(&ui, &mut e);
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_excluir_cartao(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        if let Some(motivo) = impedimento_cartao(&est.borrow().dados, &id) {
            servicos::avisar(&ui, &format!("⚠️ {motivo}"));
            return;
        }
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(&ui, "Excluir este cartão?", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.cartoes.retain(|c| c.id != id);
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn cartao_compra_parcelada_e_fatura() {
        let mut dados = Dados::default();
        let nc = NovoCartao {
            nome: "Nubank".into(),
            fecha: "5".into(),
            vence: "12".into(),
            limite: "1.000".into(),
            ..NovoCartao::default()
        };
        assert!(
            adicionar_cartao(&mut dados, &NovoCartao { vence: "32".into(), ..nc.clone() }, Id("x".into())).is_err()
        );
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        let mut n = 0;
        let mut ids = || {
            n += 1;
            Id(format!("n{n}"))
        };
        let sem = NovaCompra {
            desc: "TV".into(),
            valor: "300".into(),
            data: "10/12/2026".into(),
            parcelas: "3".into(),
            ..NovaCompra::default()
        };
        assert!(ler_compra(&dados, &sem, None, ids()).unwrap_err().starts_with("Cadastre um cartão"));
        let f = NovaCompra { cartao_id: Some(Id("c".into())), ..sem };
        for n in ["0", "100", "x"] {
            let f = NovaCompra { parcelas: n.into(), ..f.clone() };
            assert!(ler_compra(&dados, &f, None, ids()).unwrap_err().starts_with("Escreva as parcelas"), "{n}");
        }
        // dia 10 é depois do fechamento (5): cai na fatura de janeiro
        let cp = ler_compra(&dados, &f, None, ids()).unwrap();
        assert_eq!(guardar_compra(&mut dados, cp, &mut ids), AnoMes::new(2027, 1));
        let faturas: Vec<&str> = dados.contas.iter().map(|c| c.desc.as_str()).collect();
        assert_eq!(faturas, ["💳 Fatura Nubank (jan/27)", "💳 Fatura Nubank (fev/27)", "💳 Fatura Nubank (mar/27)"]);
        assert_eq!(dados.contas[0].venc, d("2027-01-12"));
        assert_eq!(limite_usado(&dados, &dados.cartoes[0]), Centavos(30_000));
        assert_eq!(
            impedimento_cartao(&dados, &Id("c".into())).unwrap(),
            "Este cartão tem 1 compra(s). Exclua as compras antes."
        );
        let compra = dados.compras[0].id.clone();
        excluir_compra(&mut dados, &compra, &mut ids);
        assert_eq!(dados.contas.len(), 0, "as faturas sem compras saem");
        assert_eq!(impedimento_cartao(&dados, &Id("c".into())), None);
    }

    #[test]
    fn compra_em_fatura_paga_edicao_e_estorno() {
        let mut dados = Dados::default();
        let nc = NovoCartao { nome: "Nubank".into(), fecha: "5".into(), vence: "12".into(), ..NovoCartao::default() };
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        let mut n = 0;
        let mut ids = || {
            n += 1;
            Id(format!("n{n}"))
        };
        let f = |valor: &str, data: &str| NovaCompra {
            cartao_id: Some(Id("c".into())),
            desc: "TV".into(),
            valor: valor.into(),
            data: data.into(),
            ..NovaCompra::default()
        };
        let valores = |d: &Dados| d.contas.iter().map(|c| (c.fatura.unwrap().mes, c.valor.0)).collect::<Vec<_>>();
        let cp = ler_compra(&dados, &f("100", "10/11/2026"), None, ids()).unwrap();
        assert_eq!(cai_em_paga(&dados, &cp, None), None);
        guardar_compra(&mut dados, cp, &mut ids);
        dados.contas[0].paga = true;
        // outra compra na fatura já paga: a pessoa diz que não estava no valor
        let mut cp = ler_compra(&dados, &f("50", "12/11/2026"), None, ids()).unwrap();
        let dez = AnoMes::new(2026, 12);
        assert_eq!(cai_em_paga(&dados, &cp, None), Some(dez));
        assert_eq!(proxima_aberta(&dados, &cp.cartao_id, dez), AnoMes::new(2027, 1));
        cp.extras.insert("fatura".into(), "2027-01".into());
        assert_eq!(guardar_compra(&mut dados, cp.clone(), &mut ids), AnoMes::new(2027, 1));
        assert_eq!(valores(&dados), [(12, 10_000), (1, 5_000)], "a fatura paga não muda");
        // mudar só a descrição não pergunta de novo; mudar a data volta à fatura dela
        let igual = NovaCompra { desc: "TV nova".into(), ..f("50", "12/11/2026") };
        let editada = ler_compra(&dados, &igual, Some(&cp), ids()).unwrap();
        assert_eq!((cai_em_paga(&dados, &editada, Some(&cp)), &editada.id), (None, &cp.id));
        let outra = ler_compra(&dados, &f("80", "10/12/2026"), Some(&cp), ids()).unwrap();
        guardar_compra(&mut dados, outra, &mut ids);
        assert_eq!((dados.compras.len(), valores(&dados)), (2, vec![(12, 10_000), (1, 8_000)]));
        // estorno maior que a fatura: ela some, e a sobra desconta da seguinte
        let estorno = NovaCompra { estorno: true, parcelas: "3".into(), ..f("100", "11/12/2026") };
        let cp = ler_compra(&dados, &estorno, None, ids()).unwrap();
        assert_eq!((cp.valor, cp.parcelas), (Centavos(-10_000), 1));
        guardar_compra(&mut dados, cp, &mut ids);
        assert_eq!(valores(&dados), [(12, 10_000)]);
        let cp = ler_compra(&dados, &f("70", "10/01/2027"), None, ids()).unwrap();
        guardar_compra(&mut dados, cp, &mut ids);
        assert_eq!(valores(&dados), [(12, 10_000), (2, 5_000)]);
        assert_eq!(limite_usado(&dados, &dados.cartoes[0]), Centavos(5_000));
    }

    #[test]
    fn bandeira_do_cartao() {
        let mut dados = Dados::default();
        let nc = NovoCartao {
            nome: "Itaú Black".into(),
            fecha: "1".into(),
            vence: "8".into(),
            bandeira: Some(5),
            ..NovoCartao::default()
        };
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        // guardada pelo nome, e volta igual do arquivo
        let json = serde_json::to_value(&dados.cartoes[0]).unwrap();
        assert_eq!(json["bandeira"], "mastercard");
        dados.cartoes[0] = serde_json::from_value(json).unwrap();
        assert_eq!(bandeira(&dados.cartoes[0]), Some(5));
        por_bandeira(&mut dados.cartoes[0], None);
        assert_eq!(bandeira(&dados.cartoes[0]), None);
    }

    #[test]
    fn cor_do_cartao() {
        let mut dados = Dados::default();
        let nc =
            NovoCartao { nome: "Nubank Roxinho".into(), fecha: "1".into(), vence: "8".into(), ..NovoCartao::default() };
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        assert_eq!(selo_cartao(&dados, &dados.cartoes[0]), selo("Nubank", None, None), "o do Nubank pelo nome");
        dados.cartoes[0].nome = "Black".into();
        assert_eq!(selo_cartao(&dados, &dados.cartoes[0]).0, cor(0x64_748b), "desconhecido e sem banco: cinza");
        dados.cartoes[0].extras.insert("simbolo".into(), "🛒".into());
        assert_eq!(selo_cartao(&dados, &dados.cartoes[0]).2, "🛒", "sem conta: o símbolo escolhido para ele");
        dados.cartoes[0].extras.remove("simbolo");
        let bb = serde_json::from_value(serde_json::json!({ "id": "b", "nome": "BB", "cor": "#00b894" })).unwrap();
        dados.bancos.push(bb);
        dados.cartoes[0].banco_id = Some(Id("b".into()));
        assert_eq!(selo_cartao(&dados, &dados.cartoes[0]), selo("BB", Some("#00b894"), None), "o do banco que paga");
        dados.cartoes[0].cor = Some("#123456".into());
        assert_eq!(selo_cartao(&dados, &dados.cartoes[0]).0, cor(0x12_3456), "a escolhida para o cartão");
        let c = &mut dados.cartoes[0];
        assert!(por_campo(c, "final4", "1234567890123456").is_err() && por_campo(c, "final4", "12a4").is_err());
        assert_eq!((por_campo(c, "final4", " 1234 "), campo(c, "final4")), (Ok(true), "1234"));
        assert_eq!((por_campo(c, "final4", ""), c.extras.contains_key("final4")), (Ok(true), false));
    }
}
