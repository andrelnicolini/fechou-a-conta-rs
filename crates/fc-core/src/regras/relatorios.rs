//! Números das telas de análise: relatório do mês, ano, projeção, comparar meses, fechamento e motivos de desconto.

use chrono::NaiveDate;

use crate::data::{AnoMes, add_dias};
use crate::dinheiro::Centavos;
use crate::entidades::Dados;
use crate::regras::analises::{
    Grupo, agrupar, bancos_ativos, contas_do_mes, gastos_por_loja, nome_cat, nome_cats, orcamentos, partes, por_parte,
    receb_do_mes, saidas_por_categoria,
};
use crate::regras::categorizacao::sem_acento;
use crate::regras::conciliacao::saldo_real;
use crate::regras::lancamentos::{StatusConta, StatusReceb, economia, status_conta, status_receb};

/// `SUFIXO_PARCELA` (`/\s*\((\d+)\/(\d+)\)\s*$/`): a descrição termina em "(3/10)".
#[must_use]
pub fn tem_sufixo_parcela(desc: &str) -> bool {
    let Some(sem) = desc.trim_end().strip_suffix(')') else { return false };
    let Some((_, dentro)) = sem.rsplit_once('(') else { return false };
    let Some((a, b)) = dentro.split_once('/') else { return false };
    let num = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    num(a) && num(b)
}

/// Situação de um lançamento da lista do mês.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Situacao {
    Conta(StatusConta),
    Receb(StatusReceb),
}

/// Linha de "Todos os lançamentos do mês" (`lancamentosMes`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lancamento {
    pub data: NaiveDate,
    /// "Saída" ou "Entrada".
    pub tipo: &'static str,
    pub desc: String,
    /// Categoria (saída) ou fonte (entrada).
    pub grupo: String,
    pub banco: String,
    /// Negativo nas saídas.
    pub valor: Centavos,
    pub sit: Situacao,
}

fn nome_banco(d: &Dados, id: Option<&crate::id::Id>) -> String {
    id.and_then(|id| d.bancos.iter().find(|b| b.id == *id)).map_or_else(|| "—".into(), |b| b.nome.clone())
}

#[must_use]
pub fn lancamentos_mes(d: &Dados, m: AnoMes, hoje: NaiveDate) -> Vec<Lancamento> {
    let mut v: Vec<Lancamento> = contas_do_mes(d, m)
        .into_iter()
        .map(|c| Lancamento {
            data: c.venc,
            tipo: "Saída",
            desc: c.desc.clone(),
            grupo: nome_cats(d, c),
            banco: nome_banco(d, c.banco_id.as_ref()),
            valor: -c.valor,
            sit: Situacao::Conta(status_conta(c, hoje, d.cfg.alerta)),
        })
        .chain(receb_do_mes(d, m).into_iter().map(|r| {
            let origem = r.origem.clone().unwrap_or_default();
            Lancamento {
                data: r.data,
                tipo: "Entrada",
                desc: r.desc.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| origem.clone()),
                grupo: origem,
                banco: nome_banco(d, r.banco_id.as_ref()),
                valor: r.valor,
                sit: Situacao::Receb(status_receb(r, hoje)),
            }
        }))
        .collect();
    // "Entrada" < "Saída" no localeCompare, como no original
    v.sort_by(|a, b| a.data.cmp(&b.data).then(a.tipo.cmp(b.tipo)));
    v
}

/// Item das notas fiscais somado por produto (`itensComprados`).
#[derive(Clone, Debug, PartialEq)]
pub struct ItemComprado {
    pub desc: String,
    /// Lojas onde apareceu, separadas por ", ".
    pub lojas: String,
    pub qtd: f64,
    pub valor: Centavos,
}

/// `prefixo`: "2026-12" (mês) ou "2026" (ano), comparado com o vencimento da conta.
#[must_use]
pub fn itens_comprados(d: &Dados, prefixo: &str) -> Vec<ItemComprado> {
    let mut g: Vec<(String, ItemComprado, Vec<String>)> = Vec::new();
    for c in d.contas.iter().filter(|c| c.venc.to_string().starts_with(prefixo)) {
        let Some(nota) = &c.nota else { continue };
        let loja = nota.loja.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| "—".into());
        for i in nota.itens.iter().flatten() {
            let k = sem_acento(&i.desc);
            let pos = g.iter().position(|x| x.0 == k).unwrap_or_else(|| {
                g.push((
                    k,
                    ItemComprado { desc: i.desc.clone(), lojas: String::new(), qtd: 0.0, valor: Centavos::ZERO },
                    Vec::new(),
                ));
                g.len() - 1
            });
            let x = &mut g[pos];
            x.1.qtd += i.qtd.filter(|q| *q != 0.0).unwrap_or(1.0);
            x.1.valor += i.valor;
            if !x.2.contains(&loja) {
                x.2.push(loja.clone());
            }
        }
    }
    let mut v: Vec<ItemComprado> = g
        .into_iter()
        .map(|(_, mut it, lojas)| {
            it.qtd = (it.qtd * 100.0).round() / 100.0;
            it.lojas = lojas.join(", ");
            it
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.valor));
    v
}

/// Números do relatório do mês (cards + tabelas; a rosca é `cada_100`).
#[derive(Clone, Debug, PartialEq)]
pub struct Relatorio {
    pub entradas: Centavos,
    pub recebido: Centavos,
    pub saidas: Centavos,
    pub pago: Centavos,
    pub economia: Centavos,
    pub com_desconto: usize,
    pub por_fonte: Vec<Grupo>,
    /// Categoria com a fatia das saídas em % (sem arredondar).
    pub por_categoria: Vec<(Grupo, f64)>,
}

#[must_use]
pub fn relatorio(d: &Dados, m: AnoMes) -> Relatorio {
    let cm = contas_do_mes(d, m);
    let rm = receb_do_mes(d, m);
    let saidas: Centavos = cm.iter().map(|c| c.valor).sum();
    let economias: Vec<Centavos> = cm.iter().map(|c| economia(c)).filter(|e| e.0 > 0).collect();
    Relatorio {
        entradas: rm.iter().map(|r| r.valor).sum(),
        recebido: rm.iter().filter(|r| r.recebido).map(|r| r.valor).sum(),
        saidas,
        pago: cm.iter().filter(|c| c.paga).map(|c| c.valor).sum(),
        economia: economias.iter().copied().sum(),
        com_desconto: economias.len(),
        por_fonte: agrupar(&rm, |r| r.origem.clone().unwrap_or_default(), |r| r.valor, |r| r.recebido),
        por_categoria: saidas_por_categoria(d, m)
            .into_iter()
            .map(|g| {
                let p = if saidas.0 == 0 { 0.0 } else { g.previsto.reais() / saidas.reais() * 100.0 };
                (g, p)
            })
            .collect(),
    }
}

/// Um mês do resumo anual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MesAno {
    pub mes: AnoMes,
    pub entradas: Centavos,
    pub saidas: Centavos,
    pub acumulado: Centavos,
}

/// Tela "Ano".
#[derive(Clone, Debug, PartialEq)]
pub struct Anual {
    pub meses: Vec<MesAno>,
    pub entradas: Centavos,
    pub saidas: Centavos,
    /// Meses com alguma entrada ou saída (no mínimo 1, para a média).
    pub com_movimento: i64,
    pub media_saidas: Centavos,
    /// Índices (0 = janeiro) do melhor e do pior resultado; só com 2+ meses com movimento.
    pub melhor: Option<usize>,
    pub pior: Option<usize>,
    /// Categoria (nome completo, com subcategoria) → valor de cada mês e total.
    pub categorias: Vec<(String, [Centavos; 12], Centavos)>,
    pub fontes: Vec<Grupo>,
    pub lojas: Vec<(String, Centavos, usize)>,
}

#[must_use]
pub fn anual(d: &Dados, ano: i32) -> Anual {
    let mut acc = Centavos::ZERO;
    let meses: Vec<MesAno> = (1..=12)
        .map(|i| {
            let mes = AnoMes::new(ano, i);
            let entradas: Centavos = receb_do_mes(d, mes).iter().map(|r| r.valor).sum();
            let saidas: Centavos = contas_do_mes(d, mes).iter().map(|c| c.valor).sum();
            acc += entradas - saidas;
            MesAno { mes, entradas, saidas, acumulado: acc }
        })
        .collect();
    let entradas: Centavos = meses.iter().map(|x| x.entradas).sum();
    let saidas: Centavos = meses.iter().map(|x| x.saidas).sum();
    let mov: Vec<usize> = (0..12).filter(|&i| meses[i].entradas.0 != 0 || meses[i].saidas.0 != 0).collect();
    let com_movimento = i64::try_from(mov.len()).unwrap_or(12).max(1);
    let res = |i: usize| meses[i].entradas - meses[i].saidas;
    let (melhor, pior) = if mov.len() > 1 {
        // reduce do original: o primeiro que ganha fica (desigualdade estrita)
        let melhor = mov.iter().copied().reduce(|a, b| if res(b) > res(a) { b } else { a });
        let pior = mov.iter().copied().reduce(|a, b| if res(b) < res(a) { b } else { a });
        (melhor, pior)
    } else {
        (None, None)
    };
    let pref = ano.to_string();
    let contas_ano: Vec<_> = d.contas.iter().filter(|c| c.venc.to_string().starts_with(&pref)).collect();
    let contas_partes = por_parte(&contas_ano);
    let categorias =
        agrupar(&contas_partes.iter().collect::<Vec<_>>(), |p| nome_cat(d, p.0.as_ref()), |p| p.1, |_| false)
            .into_iter()
            .map(|g| {
                let mut por_mes = [Centavos::ZERO; 12];
                for c in &contas_ano {
                    let mes = c.venc.format("%m").to_string().parse::<usize>().unwrap_or(1) - 1;
                    por_mes[mes] +=
                        partes(c).iter().filter(|p| nome_cat(d, p.0.as_ref()) == g.nome).map(|p| p.1).sum::<Centavos>();
                }
                (g.nome, por_mes, g.previsto)
            })
            .collect();
    let receb_ano: Vec<_> = d.receb.iter().filter(|r| r.data.to_string().starts_with(&pref)).collect();
    Anual {
        meses,
        entradas,
        saidas,
        com_movimento,
        media_saidas: Centavos::de_reais(saidas.reais() / f64::from(u8::try_from(com_movimento).unwrap_or(12))),
        melhor,
        pior,
        categorias,
        fontes: agrupar(&receb_ano, |r| r.origem.clone().unwrap_or_default(), |r| r.valor, |r| r.recebido),
        lojas: gastos_por_loja(d, &pref).into_iter().take(12).collect(),
    }
}

/// Um mês da projeção.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MesProjecao {
    pub mes: AnoMes,
    pub entradas: Centavos,
    /// Entradas pela média dos 3 meses anteriores (nada lançado no mês).
    pub estimada: bool,
    pub fixas: Centavos,
    pub parcelas: Centavos,
    pub outras: Centavos,
    pub saidas: Centavos,
    pub sobra: Centavos,
    pub saldo: Centavos,
}

/// Saída prevista dos próximos meses ("Maiores saídas previstas").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaidaPrevista {
    pub mes: AnoMes,
    pub desc: String,
    /// "Fixa", "Cartão", "Parcela" ou "Conta".
    pub tipo: &'static str,
    pub valor: Centavos,
}

/// Tela "Projeção": os próximos 3 meses a partir do saldo de hoje (versão notebook: sem fixas ainda não lançadas).
#[must_use]
pub fn projecao(d: &Dados, hoje: NaiveDate) -> (Centavos, Vec<MesProjecao>, Vec<SaidaPrevista>) {
    let mh = AnoMes::de(hoje);
    let fim_mes = add_dias(mh.somar(1).primeiro_dia(), -1);
    let bancos: Centavos = bancos_ativos(d).map(|b| saldo_real(d, b, hoje, hoje)).sum();
    let a_receber: Centavos = d.receb.iter().filter(|r| !r.recebido && r.data <= fim_mes).map(|r| r.valor).sum();
    let a_pagar: Centavos = d.contas.iter().filter(|c| !c.paga && c.venc <= fim_mes).map(|c| c.valor).sum();
    let mut saldo = bancos + a_receber - a_pagar;
    // dos três meses anteriores, só os que têm entrada: quem começou a usar o app há um mês não recebe um terço
    let tres: Vec<Centavos> = (1..=3)
        .map(|i| receb_do_mes(d, mh.somar(-i)).iter().map(|r| r.valor).sum())
        .filter(|v: &Centavos| v.0 > 0)
        .collect();
    let media = Centavos::de_reais(
        tres.iter().copied().sum::<Centavos>().reais() / f64::from(u8::try_from(tres.len().max(1)).unwrap_or(1)),
    );
    let mut linhas = Vec::new();
    let mut maiores = Vec::new();
    for i in 1..=3 {
        let k = mh.somar(i);
        let cm = contas_do_mes(d, k);
        let lanc: Centavos = receb_do_mes(d, k).iter().map(|r| r.valor).sum();
        let tipo = |c: &crate::entidades::Conta| {
            if c.fixa_id.is_some() {
                "Fixa"
            } else if c.cartao_id.is_some() {
                "Cartão"
            } else if tem_sufixo_parcela(&c.desc) {
                "Parcela"
            } else {
                "Conta"
            }
        };
        let soma_tipo = |t: &[&str]| cm.iter().filter(|c| t.contains(&tipo(c))).map(|c| c.valor).sum::<Centavos>();
        let (fixas, parcelas, outras) =
            (soma_tipo(&["Fixa"]), soma_tipo(&["Cartão", "Parcela"]), soma_tipo(&["Conta"]));
        let entradas = if lanc.0 == 0 { media } else { lanc };
        let saidas = fixas + parcelas + outras;
        saldo += entradas - saidas;
        linhas.push(MesProjecao {
            mes: k,
            entradas,
            estimada: lanc.0 == 0,
            fixas,
            parcelas,
            outras,
            saidas,
            sobra: entradas - saidas,
            saldo,
        });
        maiores.extend(cm.iter().map(|c| SaidaPrevista {
            mes: k,
            desc: c.desc.clone(),
            tipo: tipo(c),
            valor: c.valor,
        }));
    }
    maiores.sort_by_key(|x| std::cmp::Reverse(x.valor));
    (bancos, linhas, maiores.into_iter().take(10).collect())
}

/// Linha de "Comparar meses": nome, valor no mês A e no mês B.
pub type LinhaComparada = (String, Centavos, Centavos);

/// `linhas` do original: junta as duas listas e ordena pelo maior dos dois valores.
fn juntar(a: Vec<(String, Centavos)>, b: Vec<(String, Centavos)>) -> Vec<LinhaComparada> {
    let mut v: Vec<LinhaComparada> = a.into_iter().map(|(k, x)| (k, x, Centavos::ZERO)).collect();
    for (k, x) in b {
        match v.iter_mut().find(|l| l.0 == k) {
            Some(l) => l.2 = x,
            None => v.push((k, Centavos::ZERO, x)),
        }
    }
    v.sort_by_key(|l| std::cmp::Reverse(l.1.max(l.2)));
    v
}

/// Variação de A para B como o original mostra: `Some(%)` (sem arredondar); `None` = "novo" (A zero, B não) ou "—".
#[must_use]
pub fn variacao_pct(a: Centavos, b: Centavos) -> Option<f64> {
    (a.0 != 0).then(|| ((b - a).reais() / a.reais() * 100.0).abs())
}

/// Tela "Comparar meses": por categoria e por loja.
#[must_use]
pub fn comparar(d: &Dados, a: AnoMes, b: AnoMes) -> (Vec<LinhaComparada>, Vec<LinhaComparada>) {
    let cats = |m| saidas_por_categoria(d, m).into_iter().map(|g| (g.nome, g.previsto)).collect();
    let lojas = |m: AnoMes| gastos_por_loja(d, &m.to_string()).into_iter().map(|(k, v, _)| (k, v)).collect();
    (juntar(cats(a), cats(b)), juntar(lojas(a), lojas(b)))
}

/// Tela "Fechamento do mês": o que falta em cada passo.
#[derive(Clone, Debug, PartialEq)]
pub struct Fechamento {
    /// Bancos ativos e aplicações sem o saldo do último dia.
    pub falta_saldo: Vec<String>,
    pub extrato_sem_par: usize,
    pub extrato_no_mes: bool,
    pub contas_abertas: usize,
    pub valor_aberto: Centavos,
    pub nao_recebidas: usize,
    pub valor_nao_recebido: Centavos,
    /// Orçamentos estourados (nome, %).
    pub estourados: Vec<(String, f64)>,
    /// Dia em que o mês foi marcado como fechado (`cfg.fechados`).
    pub fechado: Option<String>,
}

impl Fechamento {
    /// Passos em dia, de 6.
    #[must_use]
    pub fn passos_ok(&self) -> usize {
        [
            self.falta_saldo.is_empty(),
            self.extrato_sem_par == 0,
            self.contas_abertas == 0,
            self.nao_recebidas == 0,
            self.estourados.is_empty(),
            self.fechado.is_some(),
        ]
        .iter()
        .filter(|x| **x)
        .count()
    }
}

#[must_use]
pub fn fechamento(d: &Dados, m: AnoMes) -> Fechamento {
    let tem_fim = |id: &crate::id::Id| d.saldos.iter().any(|s| s.referencia == *id && s.mes == m && s.fim.is_some());
    let falta_saldo = bancos_ativos(d)
        .filter(|b| !tem_fim(&b.id))
        .map(|b| b.nome.clone())
        .chain(
            // a aplicação aberta depois do mês não tem saldo nele
            d.aplic
                .iter()
                .filter(|a| !tem_fim(&a.id) && a.abertura().is_none_or(|x| AnoMes::de(x) <= m))
                .map(|a| a.nome.clone()),
        )
        .collect();
    let no_mes = |x: NaiveDate| AnoMes::de(x) == m;
    let abertas: Vec<_> = contas_do_mes(d, m).into_iter().filter(|c| !c.paga).collect();
    let nao_rec: Vec<_> = receb_do_mes(d, m).into_iter().filter(|r| !r.recebido).collect();
    Fechamento {
        falta_saldo,
        extrato_sem_par: d.extrato.iter().filter(|l| l.conc.is_none() && no_mes(l.data)).count(),
        extrato_no_mes: d.extrato.iter().any(|l| no_mes(l.data)),
        contas_abertas: abertas.len(),
        valor_aberto: abertas.iter().map(|c| c.valor).sum(),
        nao_recebidas: nao_rec.len(),
        valor_nao_recebido: nao_rec.iter().map(|r| r.valor).sum(),
        estourados: orcamentos(d, m)
            .into_iter()
            .filter(|o| o.pct >= 100.0)
            .map(|o| (o.cat.nome.clone(), o.pct))
            .collect(),
        fechado: d
            .cfg
            .extras
            .get("fechados")
            .and_then(|f| f.get(m.to_string()))
            .and_then(|v| v.as_str())
            .map(str::to_owned),
    }
}

/// Motivos de desconto padrão (`MOTIVOS_PADRAO`).
pub const MOTIVOS_PADRAO: [&str; 4] = ["Cupom / promoção", "Desconto à vista", "Negociação", "Pagamento antecipado"];

/// `motivos()` com quantas contas usam cada um.
#[must_use]
pub fn motivos(d: &Dados) -> Vec<(String, usize)> {
    let lista: Vec<String> =
        d.cfg.extras.get("motivos").and_then(|v| v.as_array()).filter(|a| !a.is_empty()).map_or_else(
            || MOTIVOS_PADRAO.iter().map(|s| (*s).to_owned()).collect(),
            |a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
        );
    lista
        .into_iter()
        .map(|m| {
            let n = d.contas.iter().filter(|c| c.motivo_desc.as_deref() == Some(m.as_str())).count();
            (m, n)
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::tem_sufixo_parcela;

    #[test]
    fn sufixo_de_parcela() {
        assert!(tem_sufixo_parcela("TV (3/10)"));
        assert!(tem_sufixo_parcela("TV(3/10)  "));
        assert!(!tem_sufixo_parcela("TV (3/)"));
        assert!(!tem_sufixo_parcela("TV (a/10)"));
        assert!(!tem_sufixo_parcela("Fatura (dez/26)"));
    }
}
