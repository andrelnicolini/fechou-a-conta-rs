//! Análises que só leem os dados: mês financeiro, gasto por categoria, orçamentos e previsão de saldo negativo.

use chrono::{Datelike, NaiveDate};

use crate::config::Config;
use crate::data::{AnoMes, add_dias, add_meses};
use crate::dinheiro::Centavos;
use crate::entidades::{Banco, Categoria, Conta, Dados, Recebimento};
use crate::id::Id;
use crate::regras::cartao::{Parcela, parcelas};
use crate::regras::conciliacao::saldo_real;
use crate::regras::lancamentos::economia;

/// `toFixed(0)` do JS: o inteiro mais perto; no empate, o maior.
#[must_use]
pub fn to_fixed0(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

// ---- mês financeiro: com início no dia D, o "mês 2026-12" vai de D/12 até D−1/01 ----

fn dia_ini(cfg: &Config) -> u32 {
    cfg.dia_inicio.clamp(1, 28)
}

/// `faixaMes`: primeiro e último dia do mês financeiro.
#[must_use]
pub fn faixa_mes(cfg: &Config, m: AnoMes) -> (NaiveDate, NaiveDate) {
    let ini = m.primeiro_dia().with_day(dia_ini(cfg)).unwrap_or_else(|| m.primeiro_dia());
    (ini, add_dias(add_meses(ini, 1), -1))
}

/// `noMes`: a data cai no mês financeiro `m`.
#[must_use]
pub fn no_mes(cfg: &Config, data: NaiveDate, m: AnoMes) -> bool {
    if dia_ini(cfg) == 1 {
        return AnoMes::de(data) == m;
    }
    let (a, b) = faixa_mes(cfg, m);
    data >= a && data <= b
}

/// `mesDe`: mês financeiro de uma data.
#[must_use]
pub fn mes_de(cfg: &Config, data: NaiveDate) -> AnoMes {
    if dia_ini(cfg) > 1 && data.day() < dia_ini(cfg) { AnoMes::de(data).somar(-1) } else { AnoMes::de(data) }
}

/// `contasDoMes`, por vencimento.
#[must_use]
pub fn contas_do_mes(d: &Dados, m: AnoMes) -> Vec<&Conta> {
    let mut v: Vec<&Conta> = d.contas.iter().filter(|c| no_mes(&d.cfg, c.venc, m)).collect();
    v.sort_by_key(|c| c.venc);
    v
}

/// `recebDoMes`, por data.
#[must_use]
pub fn receb_do_mes(d: &Dados, m: AnoMes) -> Vec<&Recebimento> {
    let mut v: Vec<&Recebimento> = d.receb.iter().filter(|r| no_mes(&d.cfg, r.data, m)).collect();
    v.sort_by_key(|r| r.data);
    v
}

/// `mesParcela`: a parcela conta no mês da fatura (padrão) ou no mês da compra (`cfg.cartaoMes = "compra"`).
fn mes_parcela(cfg: &Config, compra: NaiveDate, p: &Parcela) -> AnoMes {
    if cfg.cartao_mes == "compra" { AnoMes::de(compra).somar(i32::try_from(p.n).unwrap_or(1) - 1) } else { p.ym }
}

/// As categorias de uma conta, com quanto vai em cada uma. Dividida, `extras.partes` guarda `[{catId, valor}]`, e o que
/// sobra fica na categoria da conta. Partes maiores que o total (a conta mudou de valor depois): valem até ele acabar.
#[must_use]
pub fn partes(c: &Conta) -> Vec<(Option<Id>, Centavos)> {
    let mut resta = c.valor;
    let mut l = Vec::new();
    for p in c.extras.get("partes").and_then(serde_json::Value::as_array).into_iter().flatten() {
        let cat = p.get("catId").and_then(serde_json::Value::as_str).map(|t| Id(t.to_owned()));
        let v = p.get("valor").and_then(serde_json::Value::as_i64).unwrap_or(0).clamp(0, resta.0.max(0));
        if v > 0 {
            l.push((cat, Centavos(v)));
            resta -= Centavos(v);
        }
    }
    if resta.0 != 0 || l.is_empty() {
        l.push((c.cat_id.clone(), resta));
    }
    l
}

/// A categoria da conta para as listas; dividida, todas: "Mercado + Lazer".
#[must_use]
pub fn nome_cats(d: &Dados, c: &Conta) -> String {
    let mut l: Vec<String> = Vec::new();
    for (cat, _) in partes(c).iter().rev() {
        let nome = nome_cat(d, cat.as_ref());
        if !l.contains(&nome) {
            l.push(nome);
        }
    }
    l.join(" + ")
}

/// As partes das contas, como (categoria, valor, paga), para agrupar por categoria.
pub(crate) fn por_parte(contas: &[&Conta]) -> Vec<(Option<Id>, Centavos, bool)> {
    contas.iter().flat_map(|c| partes(c).into_iter().map(|(cat, v)| (cat, v, c.paga))).collect()
}

/// `gastoCat`: contas da categoria no mês (menos as faturas) + parcelas de compras no cartão que caem no mês. Com "somar
/// as subcategorias" (padrão), o que está nelas também conta.
#[must_use]
pub fn gasto_cat(d: &Dados, cat: &Categoria, m: AnoMes) -> Centavos {
    let da_cat = |x: &&Categoria| x.id == cat.id || (d.cfg.agrupar_sub && x.pai_id.as_ref() == Some(&cat.id));
    let ids: Vec<&Id> = d.cats.iter().filter(da_cat).map(|x| &x.id).collect();
    let conta = |id: &Option<Id>| id.as_ref().is_some_and(|id| ids.contains(&id));
    let contas: Centavos = contas_do_mes(d, m)
        .iter()
        .filter(|c| c.cartao_id.is_none())
        .flat_map(|c| partes(c))
        .filter(|p| conta(&p.0))
        .map(|p| p.1)
        .sum();
    let cartao: Centavos = d
        .compras
        .iter()
        .filter(|cp| conta(&cp.cat_id))
        .flat_map(|cp| parcelas(cp, &d.cartoes).into_iter().map(move |p| (cp.data, p)))
        .filter(|(data, p)| mes_parcela(&d.cfg, *data, p) == m)
        .map(|(_, p)| p.valor)
        .sum();
    contas + cartao
}

#[derive(Clone, Debug, PartialEq)]
pub struct Orcamento<'a> {
    pub cat: &'a Categoria,
    pub gasto: Centavos,
    /// Porcentagem do limite, sem arredondar (como o original).
    pub pct: f64,
}

/// `orcamentos(m)`: categorias com limite.
#[must_use]
pub fn orcamentos(d: &Dados, m: AnoMes) -> Vec<Orcamento<'_>> {
    d.cats
        .iter()
        .filter_map(|c| c.limite.filter(|l| l.0 > 0).map(|l| (c, l)))
        .map(|(c, l)| {
            let gasto = gasto_cat(d, c, m);
            Orcamento { cat: c, gasto, pct: gasto.reais() / l.reais() * 100.0 }
        })
        .collect()
}

pub fn bancos_ativos(d: &Dados) -> impl Iterator<Item = &Banco> {
    d.bancos.iter().filter(|b| b.encerrado != Some(true))
}

#[derive(Clone, Debug, PartialEq)]
pub struct SaldoNegativo<'a> {
    pub banco: &'a Banco,
    pub data: NaiveDate,
    pub saldo: Centavos,
}

/// `previsaoNegativa`: dia em que cada banco fica abaixo de `cfg.limiteNeg` (ou negativo), pelas contas em aberto
/// e entradas previstas dos próximos 45 dias. Atrasados contam como hoje; no mesmo dia, entradas antes.
#[must_use]
pub fn previsao_negativa(d: &Dados, hoje: NaiveDate) -> Vec<SaldoNegativo<'_>> {
    let fim = add_dias(hoje, 45);
    let mut r = Vec::new();
    for b in bancos_ativos(d) {
        let meu = |id: &Option<Id>| id.as_ref() == Some(&b.id);
        let mut ev: Vec<(NaiveDate, Centavos)> = d
            .contas
            .iter()
            .filter(|c| !c.paga && meu(&c.banco_id) && c.venc <= fim)
            .map(|c| (c.venc.max(hoje), -c.valor))
            .chain(
                d.receb
                    .iter()
                    .filter(|x| !x.recebido && x.comissao != Some(true) && meu(&x.banco_id) && x.data <= fim)
                    .map(|x| (x.data.max(hoje), x.valor)),
            )
            .collect();
        ev.sort_by(|a, z| a.0.cmp(&z.0).then(z.1.cmp(&a.1)));
        let mut saldo = saldo_real(d, b, hoje, hoje);
        for (data, v) in ev {
            saldo += v;
            if saldo < d.cfg.limite_neg {
                r.push(SaldoNegativo { banco: b, data, saldo });
                break;
            }
        }
    }
    r
}

// ---- dashboard: um cálculo por bloco (no original, dentro de `renderPainel2`) ----

/// `nomeCat`: "Moradia › Aluguel" para subcategoria; "Sem categoria" se não existe.
#[must_use]
pub fn nome_cat(d: &Dados, id: Option<&Id>) -> String {
    let Some(c) = id.and_then(|id| d.cats.iter().find(|c| c.id == *id)) else { return "Sem categoria".into() };
    match c.pai_id.as_ref().and_then(|p| d.cats.iter().find(|x| x.id == *p)) {
        Some(pai) => format!("{} › {}", pai.nome, c.nome),
        None => c.nome.clone(),
    }
}

/// `grupoCat`: com "somar as subcategorias" (padrão), a subcategoria conta como a categoria de cima.
#[must_use]
pub fn grupo_cat(d: &Dados, id: Option<&Id>) -> String {
    let Some(c) = id.and_then(|id| d.cats.iter().find(|c| c.id == *id)) else { return "Sem categoria".into() };
    match c.pai_id.as_ref().and_then(|p| d.cats.iter().find(|x| x.id == *p)) {
        Some(pai) if d.cfg.agrupar_sub => pai.nome.clone(),
        _ => nome_cat(d, id),
    }
}

/// Grupo de lançamentos: total previsto e quanto já foi pago/recebido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grupo {
    pub nome: String,
    pub previsto: Centavos,
    pub realizado: Centavos,
}

/// `agrupar`: do maior previsto para o menor (empate: na ordem em que apareceram).
pub(crate) fn agrupar<T>(
    lista: &[&T],
    chave: impl Fn(&T) -> String,
    valor: impl Fn(&T) -> Centavos,
    real: impl Fn(&T) -> bool,
) -> Vec<Grupo> {
    let mut g: Vec<Grupo> = Vec::new();
    for x in lista {
        let k = chave(x);
        let i = g.iter().position(|y| y.nome == k).unwrap_or_else(|| {
            g.push(Grupo { nome: k, previsto: Centavos::ZERO, realizado: Centavos::ZERO });
            g.len() - 1
        });
        g[i].previsto += valor(x);
        if real(x) {
            g[i].realizado += valor(x);
        }
    }
    g.sort_by_key(|x| std::cmp::Reverse(x.previsto));
    g
}

/// Saídas do mês por categoria (bloco "categorias").
#[must_use]
pub fn saidas_por_categoria(d: &Dados, m: AnoMes) -> Vec<Grupo> {
    let l = por_parte(&contas_do_mes(d, m));
    agrupar(&l.iter().collect::<Vec<_>>(), |p| grupo_cat(d, p.0.as_ref()), |p| p.1, |p| p.2)
}

/// Entradas do mês por fonte (bloco "plataformas").
#[must_use]
pub fn entradas_por_fonte(d: &Dados, m: AnoMes) -> Vec<Grupo> {
    agrupar(&receb_do_mes(d, m), |r| r.origem.clone().unwrap_or_default(), |r| r.valor, |r| r.recebido)
}

/// As 5 maiores contas do mês (bloco "maiores").
#[must_use]
pub fn maiores_do_mes(d: &Dados, m: AnoMes) -> Vec<&Conta> {
    let mut v = contas_do_mes(d, m);
    v.sort_by_key(|c| std::cmp::Reverse(c.valor));
    v.into_iter().take(5).collect()
}

/// `nomeProd`: nome todo em maiúsculas vira "Primeira maiúscula".
#[must_use]
pub fn nome_prod(s: &str) -> String {
    if s.chars().any(char::is_lowercase) {
        return s.to_owned();
    }
    let mut c = s.chars();
    c.next().map_or_else(String::new, |p| p.to_string() + &c.as_str().to_lowercase())
}

/// `gastosPorLoja(prefixo)`: contas com loja (nota fiscal ou digitada) + compras no cartão; `prefixo` é "2026-12" ou
/// "2026". A conta da fatura fica de fora: o que está nela já conta pelas compras.
#[must_use]
pub fn gastos_por_loja(d: &Dados, prefixo: &str) -> Vec<(String, Centavos, usize)> {
    let mut g: Vec<(String, Centavos, usize)> = Vec::new();
    let mut add = |loja: String, v: Centavos| match g.iter_mut().find(|x| x.0 == loja) {
        Some(x) => {
            x.1 += v;
            x.2 += 1;
        }
        None => g.push((loja, v, 1)),
    };
    for c in d.contas.iter().filter(|c| c.cartao_id.is_none()) {
        if let Some(loja) = c.nota.as_ref().and_then(|n| n.loja.as_deref()).filter(|l| !l.is_empty())
            && c.venc.to_string().starts_with(prefixo)
        {
            add(nome_prod(loja), c.valor);
        }
    }
    for cp in d.compras.iter().filter(|cp| cp.data.to_string().starts_with(prefixo)) {
        add(cp.desc.clone(), cp.valor);
    }
    g.sort_by_key(|x| std::cmp::Reverse(x.1));
    g
}

/// Números dos blocos "cards" e "andamento".
#[derive(Clone, Debug, PartialEq)]
pub struct ResumoMes {
    pub saidas: Centavos,
    pub pago: Centavos,
    pub entradas: Centavos,
    pub recebido: Centavos,
    /// Economizado pagando com desconto.
    pub economia: Centavos,
    pub contas: usize,
    pub contas_pagas: usize,
    pub entradas_n: usize,
    pub entradas_recebidas: usize,
    pub bancos: usize,
    pub aplicado: Centavos,
    pub aplicacoes: usize,
    /// % pago e % recebido (em valor).
    pub pct_pago: f64,
    pub pct_recebido: f64,
}

#[must_use]
pub fn resumo_mes(d: &Dados, m: AnoMes) -> ResumoMes {
    let cm = contas_do_mes(d, m);
    let rm = receb_do_mes(d, m);
    let saidas: Centavos = cm.iter().map(|c| c.valor).sum();
    let pago: Centavos = cm.iter().filter(|c| c.paga).map(|c| c.valor).sum();
    let entradas: Centavos = rm.iter().map(|r| r.valor).sum();
    let recebido: Centavos = rm.iter().filter(|r| r.recebido).map(|r| r.valor).sum();
    let economia: Centavos = cm.iter().map(|c| economia(c)).sum();
    let pct = |a: Centavos, b: Centavos| if b.0 == 0 { 0.0 } else { a.reais() / b.reais() * 100.0 };
    ResumoMes {
        saidas,
        pago,
        entradas,
        recebido,
        economia,
        contas: cm.len(),
        contas_pagas: cm.iter().filter(|c| c.paga).count(),
        entradas_n: rm.len(),
        entradas_recebidas: rm.iter().filter(|r| r.recebido).count(),
        bancos: d.bancos.len(),
        aplicado: d.aplic.iter().flat_map(|a| a.movs.iter()).map(|x| x.valor).sum(),
        aplicacoes: d.aplic.len(),
        pct_pago: pct(pago, saidas),
        pct_recebido: pct(recebido, entradas),
    }
}

/// Um mês da série dos indicadores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PontoMes {
    pub mes: AnoMes,
    pub entradas: Centavos,
    pub saidas: Centavos,
    pub sobra: Centavos,
    /// Renda comprometida: saídas ÷ entradas (ou ÷ renda do perfil, sem entradas). `None` sem base.
    pub pct: Option<f64>,
}

/// `serieMeses`: os `n` meses até `m`.
#[must_use]
pub fn serie_meses(d: &Dados, m: AnoMes, n: i32) -> Vec<PontoMes> {
    let renda = d.eu.first().and_then(|e| e.renda).unwrap_or_default();
    (0..n)
        .map(|i| {
            let mes = m.somar(i - n + 1);
            let entradas: Centavos = receb_do_mes(d, mes).iter().map(|r| r.valor).sum();
            let saidas: Centavos = contas_do_mes(d, mes).iter().map(|c| c.valor).sum();
            let base = if entradas.0 == 0 { renda } else { entradas };
            let pct = (base.0 != 0).then(|| saidas.reais() / base.reais() * 100.0);
            PontoMes { mes, entradas, saidas, sobra: entradas - saidas, pct }
        })
        .collect()
}

/// `variacao`: diferença em % do mês anterior (ou em pontos); `None` = sem mês anterior.
#[must_use]
pub fn variacao(atual: f64, antes: Option<f64>, pontos: bool) -> Option<f64> {
    let antes = antes.filter(|a| pontos || *a != 0.0)?;
    Some(if pontos { atual - antes } else { (atual - antes) / antes.abs() * 100.0 })
}

/// Bloco "bi" (indicadores do mês).
#[derive(Clone, Debug, PartialEq)]
pub struct Indicadores {
    pub atual: PontoMes,
    pub anterior: PontoMes,
    pub var_entradas: Option<f64>,
    pub var_saidas: Option<f64>,
    pub var_sobra: Option<f64>,
    pub var_renda: Option<f64>,
    /// Faixas da renda comprometida: saudável até `limite`, atenção até `limite2`.
    pub limite: u32,
    pub limite2: u32,
    /// "bom", "atencao" ou "ruim"; `None` sem entradas.
    pub zona: Option<&'static str>,
    /// Meta de sobra do mês (`cfg.metaMes`, valor ou % das entradas).
    pub meta: Option<Centavos>,
}

#[must_use]
pub fn indicadores(d: &Dados, m: AnoMes) -> Indicadores {
    let sr = serie_meses(d, m, 6);
    let (a, b) = (sr[5], sr[4]);
    let limite = if d.cfg.renda_limite == 0 { 70 } else { d.cfg.renda_limite };
    let limite2 = (limite + 20).min(100);
    let zona = a.pct.map(|p| {
        if p > f64::from(limite2) {
            "ruim"
        } else if p > f64::from(limite) {
            "atencao"
        } else {
            "bom"
        }
    });
    let meta_mes = d.cfg.extras.get("metaMes").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    let pct_meta = d.cfg.extras.get("metaTipo").and_then(serde_json::Value::as_str) == Some("pct");
    let meta = (meta_mes > 0.0).then(|| if pct_meta { a.entradas.pct(meta_mes) } else { Centavos::de_reais(meta_mes) });
    let anterior_tem = b.entradas.0 != 0 || b.saidas.0 != 0;
    Indicadores {
        atual: a,
        anterior: b,
        var_entradas: variacao(a.entradas.reais(), Some(b.entradas.reais()), false),
        var_saidas: variacao(a.saidas.reais(), Some(b.saidas.reais()), false),
        var_sobra: variacao(a.sobra.reais(), anterior_tem.then(|| b.sobra.reais()), false),
        var_renda: a.pct.and_then(|p| variacao(p, b.pct, true)),
        limite,
        limite2,
        zona,
        meta,
    }
}

/// Bloco "medidor" (notebook: rosca): para onde vai cada R$ 100 que entra.
/// As 5 maiores categorias, "Outras" e "Sobra"; o número é `R$ x` de cada R$ 100 (inteiro).
#[must_use]
pub fn cada_100(d: &Dados, m: AnoMes) -> Vec<(String, Centavos, f64)> {
    let ent: Centavos = receb_do_mes(d, m).iter().map(|r| r.valor).sum();
    let g = saidas_por_categoria(d, m);
    let mut top: Vec<(String, Centavos)> = g.iter().take(5).map(|x| (x.nome.clone(), x.previsto)).collect();
    let resto: Centavos = g.iter().skip(5).map(|x| x.previsto).sum();
    if resto.0 != 0 {
        top.push(("Outras".into(), resto));
    }
    let sai: Centavos = top.iter().map(|x| x.1).sum();
    let sobra = ent - sai;
    let base = if ent.0 != 0 { ent } else { sai.max(ent) };
    if sobra.0 > 0 {
        top.push(("Sobra".into(), sobra));
    }
    let base = if base.0 == 0 { Centavos(100) } else { base };
    top.into_iter().map(|(k, v)| (k, v, (v.reais() / base.reais() * 100.0).round())).collect()
}

/// Item de "Próximos vencimentos": contas em aberto (valor negativo) e entradas a receber, por data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proximo {
    pub data: NaiveDate,
    pub texto: String,
    pub valor: Centavos,
}

#[must_use]
pub fn proximos(d: &Dados) -> Vec<Proximo> {
    let mut v: Vec<Proximo> = d
        .contas
        .iter()
        .filter(|c| !c.paga)
        .map(|c| Proximo { data: c.venc, texto: c.desc.clone(), valor: -c.valor })
        .chain(d.receb.iter().filter(|r| !r.recebido).map(|r| {
            let origem = r.origem.clone().unwrap_or_else(|| "undefined".into());
            let texto = match r.desc.as_deref().filter(|s| !s.is_empty()) {
                Some(desc) => format!("{origem} · {desc}"),
                None => origem,
            };
            Proximo { data: r.data, texto, valor: r.valor }
        }))
        .collect();
    v.sort_by_key(|p| p.data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conta_dividida_mostra_cada_categoria_uma_vez_com_a_principal_na_frente() {
        let d: Dados = serde_json::from_value(serde_json::json!({
            "cats": [{ "id": "m", "nome": "Mercado" }, { "id": "l", "nome": "Lazer" }],
            "contas": [
                { "id": "1", "desc": "Compras", "valor": 900, "venc": "2026-12-21", "catId": "m",
                  "partes": [{ "catId": "l", "valor": 100 }, { "catId": "m", "valor": 50 }, { "catId": "l", "valor": 80 }] },
                { "id": "2", "desc": "Luz", "valor": 100, "venc": "2026-12-21", "catId": "m" }
            ]
        }))
        .unwrap();
        assert_eq!(nome_cats(&d, &d.contas[0]), "Mercado + Lazer");
        assert_eq!(nome_cats(&d, &d.contas[1]), "Mercado");
    }
}
