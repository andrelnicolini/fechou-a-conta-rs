//! O extrato que abre ao lado quando se clica num total: um dia do calendário, uma categoria, uma fonte, uma loja… As
//! linhas somam o total clicado. A chave é "tipo|período|nome"; o período é "2026-12", "2026", vários com vírgula,
//! "tudo" ou vazio (o mês do topo).

use std::cell::RefCell;
use std::fmt::Display;

use chrono::{Datelike, NaiveDate};
use fc_core::config::Config;
use fc_core::data::{AnoMes, add_dias, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Compra, Conta, Dados, Recebimento};
use fc_core::id::Id;
use fc_core::regras::analises as an;
use fc_core::regras::cartao::parcelas;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::compras::etiquetas;
use fc_core::regras::conciliacao::{Origem, movimentos, saldo_real};
use fc_core::regras::lancamentos::economia;
use fc_core::regras::pedidos::compradas;
use fc_core::regras::produtos::produtos;
use slint::{ComponentHandle, SharedString};

use super::comissoes::recebimento;
use super::comum::{self, com_id, mes_maiusculo, modelo, quantas, rotulo_cat};
use super::contas::ler_data;
use super::extratos::{self, textos};
use super::painel::saldo_no_dia;
use super::planejar::{agenda, dividas::da_divida};
use super::produtos::falta_cair;
use super::receb::rotulo_fonte;
use crate::estado::{AppEstado, Estado};
use crate::{Dt, LinhaDt, LinhaRl, NumeroDt, Principal};

/// shortcut: a janela mostra até 300 linhas; passando disso, trocar por uma lista que só desenha o que aparece.
const MAX: usize = 300;

/// Uma linha do extrato.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Linha {
    /// O que abre no clique, "conta:id"; vazio = nada.
    ir: String,
    /// `None`: a data está no título, ou não há.
    dia: Option<NaiveDate>,
    desc: String,
    onde: String,
    /// Com sinal: o que sai é negativo.
    valor: Centavos,
    quando: String,
    atraso: bool,
    /// "Pagar" ou "Receber", no que está em aberto.
    baixar: &'static str,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extrato {
    titulo: String,
    sub: String,
    /// (rótulo, valor, tom: 0 normal, 1 entrou, 2 negativo).
    numeros: Vec<(&'static str, Centavos, i32)>,
    linhas: Vec<Linha>,
}

/// A chave de um total.
pub fn chave(tipo: &str, periodo: impl Display, nome: &str) -> SharedString {
    format!("{tipo}|{periodo}|{nome}").into()
}

/// A linha de uma tabela que abre o extrato dela.
pub fn com_chave(l: LinhaRl, tipo: &str, periodo: impl Display, nome: &str) -> LinhaRl {
    LinhaRl { chave: chave(tipo, periodo, nome), ..l }
}

fn cabe(cfg: &Config, periodo: &str, data: NaiveDate) -> bool {
    periodo == "tudo"
        || periodo.split(',').any(|p| match p.parse::<AnoMes>() {
            Ok(m) => an::no_mes(cfg, data, m),
            Err(_) => p.parse() == Ok(data.year()),
        })
}

fn periodo_txt(periodo: &str) -> String {
    let nome = |p: &str| p.parse::<AnoMes>().map_or(p.to_owned(), |m| format!("{}/{}", mes_maiusculo(m.mes), m.ano));
    let l: Vec<&str> = periodo.split(',').collect();
    match l[..] {
        ["tudo"] => "Todos os meses".into(),
        [p] => nome(p),
        [a, b] => format!("{} e {}", nome(a), nome(b)),
        _ => format!("{} meses, até {}", l.len(), nome(l[l.len() - 1])),
    }
}

fn banco(d: &Dados, id: Option<&Id>) -> Option<String> {
    id.map(|_| comum::nome_banco(d, id)).filter(|n| n != "—")
}

fn juntos(partes: impl IntoIterator<Item = Option<String>>) -> String {
    partes.into_iter().flatten().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn da_conta(d: &Dados, c: &Conta, hoje: NaiveDate) -> Linha {
    let atraso = !c.paga && c.venc < hoje;
    Linha {
        ir: format!("conta:{}", c.id),
        dia: Some(c.venc),
        desc: c.desc.clone(),
        onde: juntos([Some(rotulo_cat(d, c.cat_id.as_ref()).0), banco(d, c.banco_id.as_ref())]),
        valor: -c.valor,
        quando: match (c.paga, c.paga_em) {
            (true, Some(p)) if p != c.venc => format!("paga em {}", data_br(p)),
            (true, _) => "paga".into(),
            _ if atraso => format!("venceu em {}", data_br(c.venc)),
            _ => "a pagar".into(),
        },
        atraso,
        baixar: if c.paga { "" } else { "Pagar" },
    }
}

fn da_entrada(d: &Dados, r: &Recebimento, hoje: NaiveDate) -> Linha {
    let comissao = r.comissao == Some(true);
    let atraso = !r.recebido && r.data < hoje;
    let fonte = rotulo_fonte(d, r.origem.as_deref()).0;
    let nome = [&r.desc, &r.produto, &r.origem].into_iter().flatten().find(|t| !t.is_empty());
    Linha {
        ir: format!("{}:{}", if comissao { "comissao" } else { "receb" }, r.id),
        dia: Some(r.data),
        desc: nome.cloned().unwrap_or_else(|| "Entrada".into()),
        onde: juntos([Some(fonte), comissao.then(|| "comissão".into()), banco(d, r.banco_id.as_ref())]),
        valor: r.valor,
        quando: match (r.recebido, r.recebido_em()) {
            (true, Some(p)) if p != r.data => format!("recebida em {}", data_br(p)),
            (true, _) => "recebida".into(),
            _ if atraso => format!("era para {}", data_br(r.data)),
            _ => "a receber".into(),
        },
        atraso,
        baixar: if r.recebido { "" } else { "Receber" },
    }
}

fn da_compra(d: &Dados, c: &Compra) -> Linha {
    let cartao = d.cartoes.iter().find(|x| x.id == c.cartao_id).map(|x| format!("💳 {}", x.nome));
    Linha {
        ir: format!("compra:{}", c.id),
        dia: Some(c.data),
        desc: c.desc.clone(),
        onde: juntos([Some(rotulo_cat(d, c.cat_id.as_ref()).0), cartao]),
        valor: -c.valor,
        quando: if c.parcelas > 1 { format!("em {} vezes", c.parcelas) } else { "no cartão".into() },
        ..Linha::default()
    }
}

/// Uma linha do extrato da conta no banco: também as transferências, os saques e o que foi guardado.
fn do_banco(d: &Dados, b: &str, l: &extratos::Linha) -> Linha {
    let (tipo, id, desc, onde) = textos(d, l);
    Linha {
        ir: if tipo == "linha" { String::new() } else { format!("{tipo}:{id}") },
        dia: Some(l.dia),
        desc,
        onde: juntos([Some(onde), Some(b.to_owned())]),
        valor: l.valor,
        ..Linha::default()
    }
}

fn por_data(l: &mut [Linha]) {
    l.sort_by_key(|x| x.dia);
}

fn soma<'a>(l: impl IntoIterator<Item = &'a Linha>) -> Centavos {
    l.into_iter().map(|x| x.valor).sum()
}

/// Tudo o que aconteceu ou deve acontecer num dia. Entradas e saídas somam o que o calendário mostra nele.
fn do_dia(d: &Dados, x: NaiveDate, hoje: NaiveDate) -> Extrato {
    // o atrasado pesa em hoje
    let e_dele = |dia: NaiveDate, aberto: bool| dia == x || (aberto && x == hoje && dia < hoje);
    let contas = d.contas.iter().filter(|c| e_dele(if c.paga { c.paga_em.unwrap_or(c.venc) } else { c.venc }, !c.paga));
    let mut sai: Vec<Linha> = contas.map(|c| da_conta(d, c, hoje)).collect();
    por_data(&mut sai);
    let receb = |comissao: bool| -> Vec<Linha> {
        let mut l: Vec<Linha> = d
            .receb
            .iter()
            .filter(|r| (r.comissao == Some(true)) == comissao && e_dele(recebimento(r), !r.recebido))
            .map(|r| da_entrada(d, r, hoje))
            .collect();
        por_data(&mut l);
        l
    };
    let (entra, comissoes) = (receb(false), receb(true));
    // não são entrada nem saída, mas mexem no saldo
    let mut outros: Vec<Linha> = Vec::new();
    let mut mexe = Centavos::ZERO;
    for b in &d.bancos {
        for (dia, valor, de) in movimentos(d, b).filter(|m| m.0 == x) {
            let aplic = matches!(de, Origem::Aplic(..));
            if aplic || matches!(de, Origem::Linha(_)) {
                let l = extratos::Linha { dia, valor, de: Some(de), linha: None, saldo: None };
                outros.push(do_banco(d, &b.nome, &l));
                mexe += if aplic && d.cfg.saldo_com_aplic { Centavos::ZERO } else { valor };
            }
        }
    }
    let compras = d.compras.iter().filter(|c| c.data == x).map(|c| da_compra(d, c));
    let saldo = agenda::dias(d, add_dias(x, -1), x, hoje);
    // num dia que já passou, o que não foi pago não saiu da conta
    let aberto = |l: &&Linha| x < hoje && !l.baixar.is_empty();
    let feito = |l: &[Linha]| soma(l.iter().filter(|l| !aberto(l)));
    let parado = |l: &[Linha]| soma(l.iter().filter(aberto));
    let mut numeros = vec![("Começou o dia com", saldo[0].certo, 0)];
    numeros.extend(
        [
            ("Entradas", feito(&entra), 1),
            ("Saídas", feito(&sai), 2),
            ("Transferências, saques e aplicações", mexe, 0),
            ("Comissões, fora do saldo", soma(&comissoes), 1),
            ("Não foi pago neste dia", parado(&sai), 2),
            ("Não foi recebido neste dia", parado(&entra), 1),
        ]
        .into_iter()
        .filter(|n| n.1.0 != 0),
    );
    numeros.push((if x < hoje { "Terminou o dia com" } else { "Deve terminar o dia com" }, saldo[1].certo, 0));
    let mut linhas: Vec<Linha> = entra.into_iter().chain(sai).chain(comissoes).chain(outros).chain(compras).collect();
    for l in &mut linhas {
        l.dia = None;
    }
    Extrato {
        titulo: comum::dia_da_semana(x),
        sub: if x == hoje { "Hoje".into() } else { String::new() },
        numeros,
        linhas,
    }
}

/// "2026-12-01..2026-12-31"; sem o começo, desde sempre.
fn em_aberto(d: &Dados, tipo: &str, nome: &str, hoje: NaiveDate) -> Option<Extrato> {
    let (de, ate) = nome.split_once("..")?;
    let (de, ate): (Option<NaiveDate>, NaiveDate) = (de.parse().ok(), ate.parse().ok()?);
    let ok = |x: NaiveDate| x <= ate && de.is_none_or(|a| x >= a);
    let mut linhas: Vec<Linha> = Vec::new();
    if tipo != "falta-pagar" {
        // as comissões ficam à parte, como no total clicado
        let falta = |r: &&Recebimento| !r.recebido && r.comissao != Some(true) && ok(r.data);
        linhas.extend(d.receb.iter().filter(falta).map(|r| da_entrada(d, r, hoje)));
    }
    if tipo != "falta-receber" {
        linhas.extend(d.contas.iter().filter(|c| !c.paga && ok(c.venc)).map(|c| da_conta(d, c, hoje)));
    }
    // primeiro o que entra
    linhas.sort_by_key(|l| (l.valor.0 < 0, l.dia));
    let titulo = match tipo {
        "falta-pagar" => "Falta pagar",
        "falta-receber" => "Falta receber",
        _ => "Com quanto fecho o mês",
    };
    let numeros = if tipo == "fecho" {
        let tenho = de.map_or_else(|| saldo_no_dia(d, hoje, hoje), |x| saldo_no_dia(d, add_dias(x, -1), hoje));
        let (entra, sai): (Vec<&Linha>, Vec<&Linha>) = linhas.iter().partition(|l| !l.ir.starts_with("conta:"));
        let (entra, sai) = (soma(entra), soma(sai));
        vec![
            (if de.is_none() { "Tenho hoje" } else { "Devo começar com" }, tenho, 0),
            ("Falta receber", entra, 1),
            ("Falta pagar", sai, 2),
            ("Fecho o mês com", tenho + entra + sai, 0),
        ]
    } else {
        vec![("Total", soma(&linhas).abs(), comum::entra_ou_sai(soma(&linhas)))]
    };
    Some(Extrato {
        titulo: titulo.into(),
        sub: format!(
            "Até {}, com o que está em atraso{}",
            data_br(ate),
            if tipo == "falta-pagar" { "" } else { " e sem as comissões" }
        ),
        numeros,
        linhas,
    })
}

/// Quanto há em cada conta no fim do dia.
fn onde_esta(d: &Dados, x: NaiveDate, hoje: NaiveDate) -> Extrato {
    let mut linhas: Vec<Linha> = an::bancos_ativos(d)
        .map(|b| Linha {
            ir: format!("banco:{}", b.id),
            desc: b.nome.clone(),
            onde: b.tipo.clone().unwrap_or_default(),
            valor: saldo_real(d, b, x.min(hoje), hoje),
            ..Linha::default()
        })
        .collect();
    if d.cfg.saldo_com_aplic {
        linhas.extend(d.aplic.iter().map(|a| Linha {
            ir: "aplic:".into(),
            desc: a.nome.clone(),
            onde: "Aplicação".into(),
            valor: super::aplic::saldo_em(a, x.min(hoje)),
            ..Linha::default()
        }));
    }
    let numeros = vec![("Total", soma(&linhas), 0)];
    Extrato { titulo: "Onde está o dinheiro".into(), sub: data_br(x), numeros, linhas }
}

/// `mes`: o do topo, quando a chave não diz o período. `None`: a chave não é de nada que exista.
#[must_use]
#[allow(clippy::too_many_lines, reason = "um caso por tipo de total")]
pub fn montar(d: &Dados, chave: &str, mes: AnoMes, hoje: NaiveDate) -> Option<Extrato> {
    let mut p = chave.splitn(3, '|');
    let (tipo, periodo, nome) = (p.next()?, p.next()?, p.next()?);
    let do_topo = mes.to_string();
    let periodo = if periodo.is_empty() { do_topo.as_str() } else { periodo };
    let no = |data| cabe(&d.cfg, periodo, data);
    // o relatório anual separa as subcategorias; o do mês soma na de cima
    let por_ano = periodo.parse::<i32>().is_ok();
    let nome_da_cat = |id: Option<&Id>| if por_ano { an::nome_cat(d, id) } else { an::grupo_cat(d, id) };
    let contas = |ok: &dyn Fn(&Conta) -> bool| -> Vec<Linha> {
        d.contas.iter().filter(|c| ok(c)).map(|c| da_conta(d, c, hoje)).collect()
    };
    let receb = |ok: &dyn Fn(&Recebimento) -> bool| -> Vec<Linha> {
        d.receb.iter().filter(|r| ok(r)).map(|r| da_entrada(d, r, hoje)).collect()
    };
    let das_cats = |ok: &dyn Fn(&str) -> bool, sem_fatura: bool| -> Vec<Linha> {
        d.contas
            .iter()
            .filter(|c| no(c.venc) && !(sem_fatura && c.cartao_id.is_some()))
            .filter_map(|c| {
                let v: Centavos = an::partes(c).iter().filter(|p| ok(&nome_da_cat(p.0.as_ref()))).map(|p| p.1).sum();
                (v.0 != 0).then(|| Linha { valor: -v, ..da_conta(d, c, hoje) })
            })
            .collect()
    };
    let fonte = |r: &Recebimento| r.origem.as_deref().unwrap_or_default() == nome;
    let comissao = |r: &Recebimento| r.comissao == Some(true) && no(recebimento(r));
    let mut titulo = nome.to_owned();
    let mut linhas = match tipo {
        "dia" => return Some(do_dia(d, ler_data(nome)?, hoje)),
        "falta-pagar" | "falta-receber" | "fecho" => return em_aberto(d, tipo, nome, hoje),
        "tenho" => return Some(onde_esta(d, nome.parse().ok()?, hoje)),
        "saidas" => contas(&|c| no(c.venc)),
        "pago" => contas(&|c| c.paga && no(c.venc)),
        "entradas" => receb(&|r| no(r.data)),
        "recebido" => receb(&|r| r.recebido && no(r.data)),
        // no Dashboard, sem as comissões
        "recebi" => receb(&|r| r.recebido && r.comissao != Some(true) && no(r.data)),
        "mes" => [receb(&|r| no(r.data)), contas(&|c| no(c.venc))].concat(),
        "realizado" => [receb(&|r| r.recebido && no(r.data)), contas(&|c| c.paga && no(c.venc))].concat(),
        "economia" => d
            .contas
            .iter()
            .filter(|c| no(c.venc) && economia(c).0 > 0)
            .map(|c| Linha { valor: economia(c), ..da_conta(d, c, hoje) })
            .collect(),
        "cat" => das_cats(&|n| n == nome, false),
        "outras" => {
            let m = periodo.parse().ok()?;
            let maiores: Vec<String> = an::saidas_por_categoria(d, m).into_iter().take(5).map(|g| g.nome).collect();
            das_cats(&|n| !maiores.iter().any(|x| x == n), false)
        }
        "fonte" => receb(&|r| fonte(r) && no(r.data)),
        "rendimento" => receb(&|r| {
            let origem = r.origem.as_deref().filter(|o| !o.is_empty()).unwrap_or("Sem fonte");
            origem == nome && r.recebido && da_divida(&r.extras).is_none() && no(recebimento(r))
        }),
        "comissoes" => receb(&comissao),
        "comissao" => receb(&|r| comissao(r) && fonte(r)),
        "loja" => {
            let na_loja = |c: &Conta| {
                let loja = c.nota.as_ref().and_then(|n| n.loja.as_deref()).filter(|l| !l.is_empty());
                c.cartao_id.is_none() && loja.is_some_and(|l| an::nome_prod(l) == nome) && no(c.venc)
            };
            let compras = d.compras.iter().filter(|c| c.desc == nome && no(c.data)).map(|c| da_compra(d, c));
            contas(&na_loja).into_iter().chain(compras).collect()
        }
        "vendas" | "vendas-sobrou" | "vendas-falta" => produtos(d)
            .iter()
            .flat_map(|p| p.vendas.iter().map(move |v| (p, v)))
            .filter(|(_, v)| no(v.data) && (tipo != "vendas-falta" || falta_cair(d, v)))
            .map(|(p, v)| Linha {
                ir: format!("produto:{}", p.id),
                dia: Some(v.data),
                desc: p.nome.clone(),
                onde: rotulo_fonte(d, Some(&v.onde)).0,
                valor: match tipo {
                    "vendas" => v.valor,
                    "vendas-sobrou" => v.sobrou(),
                    _ => v.liquido(),
                },
                ..Linha::default()
            })
            .collect(),
        "marketplace" => compradas(d)
            .into_iter()
            .filter(|c| (nome.is_empty() || c.pedido.loja == nome) && no(c.data) && c.pedido.reembolso.is_none())
            .filter_map(|c| {
                let l = match c.cartao_id {
                    Some(_) => da_compra(d, d.compras.iter().find(|x| x.id == c.id)?),
                    None => da_conta(d, d.contas.iter().find(|x| x.id == c.id)?, hoje),
                };
                Some(Linha { dia: Some(c.data), valor: -c.valor, ..l })
            })
            .collect(),
        "etiqueta" => {
            let tem = |x: &_| etiquetas(x).iter().any(|t| sem_acento(t) == sem_acento(nome));
            let compras = d.compras.iter().filter(|c| tem(&c.extras) && no(c.data)).map(|c| da_compra(d, c));
            contas(&|c| tem(&c.extras) && no(c.venc)).into_iter().chain(compras).collect()
        }
        "orcamento" => {
            let cat = d.cats.iter().find(|c| c.id.as_str() == nome)?;
            titulo.clone_from(&cat.nome);
            let m: AnoMes = periodo.parse().ok()?;
            let e_dela = |id: Option<&Id>| {
                id == Some(&cat.id)
                    || d.cfg.agrupar_sub
                        && d.cats.iter().any(|x| Some(&x.id) == id && x.pai_id.as_ref() == Some(&cat.id))
            };
            let contas = d.contas.iter().filter(|c| c.cartao_id.is_none() && no(c.venc)).filter_map(|c| {
                let v: Centavos = an::partes(c).iter().filter(|p| e_dela(p.0.as_ref())).map(|p| p.1).sum();
                (v.0 != 0).then(|| Linha { valor: -v, ..da_conta(d, c, hoje) })
            });
            let compras = d.compras.iter().filter(|c| e_dela(c.cat_id.as_ref())).flat_map(|c| {
                parcelas(c, &d.cartoes).into_iter().filter(|p| an::mes_parcela(&d.cfg, c.data, p) == m).map(|p| Linha {
                    valor: -p.valor,
                    quando: if c.parcelas > 1 {
                        format!("parcela {} de {}", p.n, c.parcelas)
                    } else {
                        "no cartão".into()
                    },
                    ..da_compra(d, c)
                })
            });
            contas.chain(compras).collect()
        }
        "entrou" | "saiu" => {
            let b = d.bancos.iter().find(|b| b.id.as_str() == nome)?;
            titulo = format!("{}: {}", b.nome, if tipo == "entrou" { "entrou no mês" } else { "saiu no mês" });
            let sinal = if tipo == "entrou" { 1 } else { -1 };
            let (_, l, _) = extratos::do_mes(d, b, periodo.parse().ok()?, hoje);
            l.iter().filter(|l| l.de.is_some() && l.valor.0 * sinal > 0).map(|l| do_banco(d, "", l)).collect()
        }
        "divida" => {
            let marca = |x: &_| da_divida(x).filter(|m| m.id == nome);
            let mut extras = d.contas.iter().map(|c| &c.extras).chain(d.receb.iter().map(|r| &r.extras));
            titulo = extras.find_map(marca)?.nome;
            let mut l = receb(&|r| marca(&r.extras).is_some());
            l.extend(contas(&|c| marca(&c.extras).is_some()));
            l
        }
        _ => return None,
    };
    linhas.sort_by_key(|l| l.dia);
    let titulo = match tipo {
        "saidas" => "Saídas".into(),
        "pago" => "Saídas já pagas".into(),
        "entradas" => "Entradas".into(),
        "recebido" => "Entradas já recebidas".into(),
        "recebi" => "Entradas já recebidas, sem as comissões".into(),
        "mes" => "Entradas e saídas".into(),
        "realizado" => "O que de fato entrou e saiu".into(),
        "economia" => "Economizei com descontos".into(),
        "outras" => "Outras categorias".into(),
        "comissoes" => "Comissões".into(),
        "marketplace" if nome.is_empty() => "Compras em marketplace".into(),
        "vendas" => "Meus produtos vendidos".into(),
        "vendas-sobrou" => "Quanto sobrou nas vendas".into(),
        "vendas-falta" => "Vendas que faltam cair no banco".into(),
        "etiqueta" => format!("🏷️ {nome}"),
        "fonte" | "comissao" if nome.is_empty() => "Sem fonte".into(),
        _ => titulo,
    };
    let numeros = if matches!(tipo, "mes" | "realizado") {
        let (entra, sai): (Vec<&Linha>, Vec<&Linha>) = linhas.iter().partition(|l| !l.ir.starts_with("conta:"));
        let (entra, sai) = (soma(entra), soma(sai));
        vec![("Entradas", entra, 1), ("Saídas", sai, 2), ("Resultado", entra + sai, 0)]
    } else if tipo == "vendas-sobrou" {
        // aqui o sinal conta: uma venda pode dar prejuízo
        vec![("Total", soma(&linhas), comum::entra_ou_sai(soma(&linhas)))]
    } else {
        vec![("Total", soma(&linhas).abs(), comum::entra_ou_sai(soma(&linhas)))]
    };
    Some(Extrato { titulo, sub: periodo_txt(periodo), numeros, linhas })
}

thread_local! {
    /// O que está aberto, e em que tela: ao sair dela, fecha.
    static ABERTO: RefCell<Option<(String, &'static str, String)>> = const { RefCell::new(None) };
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let aberto = ABERTO.with_borrow(Clone::clone).filter(|a| a.1 == e.tela && a.2 == e.vis);
    let x = aberto.and_then(|a| montar(&e.dados, &a.0, e.mes, e.hoje));
    let dt = ui.global::<Dt>();
    let Some(x) = x else { return fechar(ui) };
    dt.set_titulo(x.titulo.into());
    dt.set_sub(juntos([Some(x.sub), Some(quantas(x.linhas.len(), "lançamento", "lançamentos"))]).into());
    let numero = |(rot, v, tom): (&str, Centavos, i32)| NumeroDt {
        rot: rot.into(),
        valor: v.to_string().into(),
        tom: if v.0 < 0 && (rot.ends_with(" com") || rot == "Resultado") { 2 } else { tom },
    };
    dt.set_numeros(modelo(x.numeros.into_iter().map(numero).collect()));
    let resto = x.linhas.len().saturating_sub(MAX);
    dt.set_resto(if resto > 0 { format!("E mais {resto}, em Meu Movimento.").into() } else { SharedString::new() });
    dt.set_linhas(modelo(x.linhas.into_iter().take(MAX).map(para_a_tela).collect()));
    dt.set_visivel(true);
}

fn para_a_tela(l: Linha) -> LinhaDt {
    LinhaDt {
        ir: l.ir.into(),
        dia: l.dia.map_or_else(String::new, data_br).into(),
        desc: l.desc.into(),
        onde: l.onde.into(),
        valor: l.valor.to_string().into(),
        entra: l.valor.0 > 0,
        quando: l.quando.into(),
        atraso: l.atraso,
        baixar: l.baixar.into(),
    }
}

/// As `n` últimas coisas pagas, recebidas ou compradas no cartão até o dia `ate`, da mais nova para a mais antiga.
#[must_use]
pub fn ultimos(d: &Dados, ate: NaiveDate, hoje: NaiveDate, n: usize) -> Vec<LinhaDt> {
    let pagas = d.contas.iter().filter(|c| c.paga).map(|c| (c.paga_em.unwrap_or(c.venc), da_conta(d, c, hoje)));
    let entradas = d.receb.iter().filter(|r| r.recebido);
    let entradas = entradas.map(|r| (r.recebido_em().unwrap_or(r.data), da_entrada(d, r, hoje)));
    let compras = d.compras.iter().map(|c| (c.data, da_compra(d, c)));
    let mut l: Vec<_> = pagas.chain(entradas).chain(compras).filter(|x| x.0 <= ate).collect();
    l.sort_by_key(|x| std::cmp::Reverse(x.0));
    l.truncate(n);
    l.into_iter().map(|(dia, l)| LinhaDt { dia: data_br(dia)[..5].into(), ..para_a_tela(l) }).collect()
}

/// Fecha e esquece o que estava escrito.
pub fn fechar(ui: &Principal) {
    ABERTO.with_borrow_mut(|a| *a = None);
    let dt = ui.global::<Dt>();
    if dt.get_visivel() {
        dt.set_visivel(false);
        dt.set_linhas(modelo(Vec::new()));
        dt.set_numeros(modelo(Vec::new()));
    }
}

pub(super) fn ao_clicar(ui: &Principal, estado: &Estado, ir: &str) {
    let Some((tipo, id)) = ir.split_once(':') else { return };
    let com_id = Id(id.to_owned());
    match tipo {
        "conta" => super::contas::ao_editar(ui, &mut estado.borrow_mut(), com_id),
        "receb" => super::receb::ao_editar(ui, &mut estado.borrow_mut(), com_id),
        "comissao" => super::comissoes::editar(ui, &estado.borrow(), com_id),
        "compra" => {
            super::cartoes::mostrar(ui, &estado.borrow());
            ui.global::<crate::Cc>().invoke_editar_compra(id.into());
        }
        "produto" => super::produtos::ao_editar(ui, &mut estado.borrow_mut(), com_id),
        "banco" => ui.global::<crate::Bc>().invoke_extrato(id.into()),
        "aplic" => ui.invoke_ir_para("aplic".into(), "con".into()),
        _ => {}
    }
}

fn ao_baixar(ui: &Principal, ir: &str) {
    match ir.split_once(':') {
        Some(("conta", id)) => ui.global::<crate::Ct>().invoke_pagar(id.into()),
        Some(("receb", id)) => ui.global::<crate::Rb>().invoke_receber(id.into()),
        Some(("comissao", id)) => ui.global::<crate::Cm>().invoke_receber(id.into()),
        _ => {}
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let dt = ui.global::<Dt>();
    dt.on_abrir(com_id(ui, estado, |ui, e, chave| {
        e.mexeu();
        ABERTO.with_borrow_mut(|a| *a = Some((chave.0, e.tela, e.vis.clone())));
        mostrar(ui, e);
    }));
    let fraca = ui.as_weak();
    dt.on_fechar(move || {
        if let Some(ui) = fraca.upgrade() {
            fechar(&ui);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    dt.on_clicar(move |ir| {
        if let Some(ui) = fraca.upgrade() {
            ao_clicar(&ui, &est, &ir);
        }
    });
    let fraca = ui.as_weak();
    dt.on_baixar(move |ir| {
        if let Some(ui) = fraca.upgrade() {
            ao_baixar(&ui, &ir);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::regras::compras::por_etiqueta;
    use serde_json::{from_value, json};

    fn dados() -> Dados {
        from_value(json!({
            "bancos": [
                { "id": "b", "nome": "Banco", "saldoInicial": 100_000, "dataSaldo": "2026-12-01" },
                { "id": "c", "nome": "Outro", "saldoInicial": 0, "dataSaldo": "2026-12-01" }
            ],
            "cats": [
                { "id": "m", "nome": "Mercado", "limite": 50_000 }, { "id": "f", "nome": "Feira", "paiId": "m" },
                { "id": "l", "nome": "Lazer" }
            ],
            "cartoes": [{ "id": "k", "nome": "Cartão", "fecha": 5, "vence": 12 }],
            "compras": [
                { "id": "x", "cartaoId": "k", "desc": "Loja A", "valor": 9_000, "data": "2026-12-02", "parcelas": 3, "catId": "f",
                  "tags": ["viagem"] }
            ],
            "contas": [
                { "id": "1", "desc": "Compras", "valor": 900, "venc": "2026-12-21", "catId": "m", "paga": true, "pagaEm": "2026-12-20",
                  "bancoId": "b", "valorOriginal": 1_000, "partes": [{ "catId": "l", "valor": 100 }], "nota": { "loja": "Loja A" } },
                { "id": "2", "desc": "Cinema", "valor": 5_000, "venc": "2026-12-20", "catId": "l", "tags": ["Viagem"] },
                { "id": "3", "desc": "Feira", "valor": 700, "venc": "2026-12-28", "catId": "f", "bancoId": "b" },
                { "id": "4", "desc": "Sem nada", "valor": 300, "venc": "2026-11-28", "paga": true }
            ],
            "receb": [
                { "id": "5", "desc": "Salário", "valor": 50_000, "data": "2026-12-20", "origem": "Trabalho", "recebido": true,
                  "recebidoEm": "2026-12-20", "bancoId": "b" },
                { "id": "6", "valor": 7_000, "data": "2026-12-28", "comissao": true, "origem": "Natura" },
                { "id": "7", "desc": "Aluguel", "valor": 2_000, "data": "2026-12-30", "origem": "Trabalho" }
            ],
            "aplic": [{ "id": "a", "nome": "Reserva", "bancoId": "b", "movs": [{ "data": "2026-12-20", "valor": 4_000 }] }]
        }))
        .unwrap()
    }

    /// O que a janela diz que as linhas somam.
    fn total(d: &Dados, chave: &str) -> Centavos {
        let hoje = "2026-12-28".parse().unwrap();
        let x = montar(d, chave, AnoMes::new(2026, 12), hoje).unwrap_or_else(|| panic!("{chave}"));
        assert!(!x.linhas.is_empty(), "{chave}");
        soma(&x.linhas).abs()
    }

    #[test]
    fn as_linhas_somam_o_total_clicado() {
        let d = dados();
        let m = AnoMes::new(2026, 12);
        let r = an::resumo_mes(&d, m);
        for (tipo, v) in [("saidas", r.saidas), ("pago", r.pago), ("entradas", r.entradas), ("recebido", r.recebido)] {
            assert_eq!(total(&d, &chave(tipo, m, "")), v, "{tipo}");
        }
        assert_eq!(total(&d, "mes||"), (r.entradas - r.saidas).abs());
        assert_eq!(total(&d, "realizado||"), (r.recebido - r.pago).abs());
        assert_eq!(total(&d, "economia||"), r.economia);
        for g in an::saidas_por_categoria(&d, m) {
            assert_eq!(total(&d, &chave("cat", m, &g.nome)), g.previsto, "{}", g.nome);
        }
        for g in an::entradas_por_fonte(&d, m) {
            assert_eq!(total(&d, &chave("fonte", m, &g.nome)), g.previsto, "{}", g.nome);
        }
        for (loja, v, n) in an::gastos_por_loja(&d, "2026-12") {
            assert_eq!(total(&d, &chave("loja", m, &loja)), v, "{loja}, {n}");
        }
        for (nome, v, _) in fc_core::regras::relatorios::anual(&d, 2026).categorias.iter().map(|c| (&c.0, c.2, c.1)) {
            assert_eq!(total(&d, &chave("cat", 2026, nome)), v, "{nome} no ano");
        }
        for (nome, _, v) in por_etiqueta(&d, |_| true) {
            assert_eq!(total(&d, &chave("etiqueta", "tudo", &nome)), v, "{nome}");
        }
        for o in an::orcamentos(&d, m) {
            assert_eq!(total(&d, &chave("orcamento", m, o.cat.id.as_str())), o.gasto, "{}", o.cat.nome);
        }
        assert_eq!(total(&d, "comissao||Natura"), Centavos(7_000));
        assert_eq!(total(&d, "entrou||b"), Centavos(50_000));
        assert_eq!(total(&d, "saiu||b"), Centavos(4_900));
        assert_eq!(total(&d, "falta-pagar||..2026-12-31"), Centavos(5_700));
        assert_eq!(total(&d, "tenho||2026-12-28"), Centavos(145_100));
        assert!(montar(&d, "nada||", m, d.contas[0].venc).is_none() && montar(&d, "", m, d.contas[0].venc).is_none());
    }

    #[test]
    fn o_dia_vai_do_saldo_da_vespera_ao_do_fim() {
        let (d, hoje) = (dados(), "2026-12-28".parse().unwrap());
        let dia = |t: &str| {
            let x = montar(&d, &chave("dia", "", t), AnoMes::new(2026, 12), hoje).unwrap();
            let v = |r: &str| x.numeros.iter().find(|n| n.0.contains(r)).map_or(0, |n| n.1.0);
            let conta = v("Começou") + v("Entradas") + v("Saídas") + v("aplicações");
            assert_eq!(conta, v("erminar") + v("erminou"), "{t}: {:?}", x.numeros);
            x
        };
        let x = dia("20/12/2026");
        let nomes: Vec<&str> = x.linhas.iter().map(|l| l.desc.as_str()).collect();
        assert_eq!(nomes, ["Salário", "Cinema", "Compras", "Guardado em Reserva"], "pela data do vencimento");
        assert!(x.numeros.contains(&("Não foi pago neste dia", Centavos(-5_000), 2)), "venceu e não saiu da conta");
        // hoje: o que vence hoje e o que está em atraso; a comissão fica fora do saldo
        let x = dia("28/12/2026");
        assert_eq!(x.linhas.iter().map(|l| l.ir.as_str()).collect::<Vec<_>>(), ["conta:2", "conta:3", "comissao:6"]);
        assert!(x.linhas[0].atraso && x.linhas[0].baixar == "Pagar");
        assert_eq!(dia("30/12/2026").linhas[0].desc, "Aluguel");
        assert_eq!(dia("02/12/2026").linhas[0].ir, "compra:x", "a compra no cartão aparece, sem mexer no saldo");
        assert_eq!(dia("29/12/2026").linhas.len(), 0);
    }
}
