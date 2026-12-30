//! Dívidas e empréstimos. Uma dívida é o conjunto das parcelas dela: contas a pagar (ou entradas, quando me devem) com
//! `extras.divida`. Pagar uma parcela em qualquer tela já diminui o que falta.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados, Extras, Recebimento};
use fc_core::id::Id;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, SharedString};

use crate::acesso::novo_id;
use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{com, com_id, confirmar_exclusao, gravar, modelo, opcoes, pegar};
use crate::telas::contas::{cats_em_ordem, previa_lote};
use crate::{LadoDivida, LinhaDivida, Pl, Principal, servicos};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marca {
    pub id: String,
    pub nome: String,
    /// O dia em que foi cadastrada.
    pub em: NaiveDate,
}

#[must_use]
pub fn da_divida(extras: &Extras) -> Option<Marca> {
    serde_json::from_value(extras.get("divida")?.clone()).ok()
}

fn e_dela(extras: &Extras, id: &str) -> bool {
    extras.get("divida").and_then(|m| m.get("id")).and_then(serde_json::Value::as_str) == Some(id)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Divida {
    pub marca: Marca,
    pub devo: bool,
    /// (vencimento, valor, quitada), por data.
    pub parcelas: Vec<(NaiveDate, Centavos, bool)>,
}

impl Divida {
    fn soma(&self, quitada: bool) -> Centavos {
        self.parcelas.iter().filter(|p| p.2 == quitada).map(|p| p.1).sum()
    }
    #[must_use]
    pub fn falta(&self) -> Centavos {
        self.soma(false)
    }
}

/// As dívidas; as quitadas por último.
#[must_use]
pub fn lista(d: &Dados) -> Vec<Divida> {
    let mut m: BTreeMap<String, Divida> = BTreeMap::new();
    let contas = d.contas.iter().filter_map(|c| Some((da_divida(&c.extras)?, true, (c.venc, c.valor, c.paga))));
    let receb = d.receb.iter().filter_map(|r| Some((da_divida(&r.extras)?, false, (r.data, r.valor, r.recebido))));
    for (marca, devo, p) in contas.chain(receb) {
        let nova = || Divida { marca: marca.clone(), devo, parcelas: Vec::new() };
        m.entry(marca.id.clone()).or_insert_with(nova).parcelas.push(p);
    }
    let mut l: Vec<Divida> = m.into_values().collect();
    for x in &mut l {
        x.parcelas.sort_by_key(|p| p.0);
    }
    l.sort_by_key(|x| (x.falta().0 == 0, !x.devo, x.marca.nome.to_lowercase()));
    l
}

#[derive(Clone, Debug, Default)]
pub struct Formulario {
    pub nome: String,
    pub devo: bool,
    pub valor: String,
    pub parcelas: String,
    pub primeira: String,
    pub cat: Option<Id>,
}

/// Cria a dívida com todas as parcelas, uma por mês. Devolve quantas.
///
/// # Errors
/// O campo que falta.
pub fn criar(d: &mut Dados, f: &Formulario, hoje: NaiveDate, mut id: impl FnMut() -> Id) -> Result<usize, String> {
    if f.nome.trim().is_empty() {
        return Err("Escreva o nome da dívida.".into());
    }
    let l = previa_lote(&f.nome, &f.valor, &f.primeira, 0, "1", &f.parcelas)?;
    let marca = Marca { id: id().0, nome: f.nome.trim().to_owned(), em: hoje };
    let marca = serde_json::to_value(marca).map_err(|e| e.to_string())?;
    for p in &l {
        let extras: Extras = [("divida".to_owned(), marca.clone())].into_iter().collect();
        if f.devo {
            let mut c = Conta::nova(id(), p.desc.clone(), p.valor, p.venc);
            c.cat_id.clone_from(&f.cat);
            c.extras = extras;
            d.contas.push(c);
        } else {
            d.receb.push(Recebimento {
                id: id(),
                desc: Some(p.desc.clone()),
                valor: p.valor,
                data: p.venc,
                recebido: false,
                origem: None,
                banco_id: None,
                cat_id: None,
                obs: None,
                comissao: None,
                produto: None,
                venda: None,
                pct: None,
                extras,
            });
        }
    }
    Ok(l.len())
}

/// Muda o nome (em todas as parcelas) e o valor das que faltam.
///
/// # Errors
/// Nome vazio ou valor que não dá para ler.
pub fn mudar(d: &mut Dados, id: &str, nome: &str, valor: &str) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome da dívida.".into());
    }
    let valor = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    let renomear = |extras: &mut Extras, desc: &mut String| {
        let antigo = da_divida(extras).map_or_default(|m| m.nome);
        if let Some(resto) = desc.strip_prefix(antigo.as_str()) {
            *desc = format!("{nome}{resto}");
        }
        if let Some(m) = extras.get_mut("divida") {
            m["nome"] = nome.into();
        }
    };
    for c in d.contas.iter_mut().filter(|c| e_dela(&c.extras, id)) {
        renomear(&mut c.extras, &mut c.desc);
        if !c.paga {
            c.valor = valor;
        }
    }
    for r in d.receb.iter_mut().filter(|r| e_dela(&r.extras, id)) {
        renomear(&mut r.extras, r.desc.get_or_insert_default());
        if !r.recebido {
            r.valor = valor;
        }
    }
    Ok(())
}

/// Quanto dela estava em aberto no fim do dia `x`.
#[must_use]
pub fn aberto_em(d: &Dados, id: &str, x: NaiveDate) -> Centavos {
    let contas = d.contas.iter().map(|c| (&c.extras, c.valor, c.paga.then(|| c.paga_em.unwrap_or(c.venc))));
    let receb = d.receb.iter().map(|r| (&r.extras, r.valor, r.recebido.then(|| r.recebido_em().unwrap_or(r.data))));
    contas
        .chain(receb)
        .filter(|(e, _, fim)| e_dela(e, id) && da_divida(e).is_some_and(|m| m.em <= x) && fim.is_none_or(|f| f > x))
        .map(|p| p.1)
        .sum()
}

/// Tira as parcelas em aberto; as quitadas continuam no histórico, sem a dívida.
pub fn excluir(d: &mut Dados, id: &str) {
    d.contas.retain(|c| c.paga || !e_dela(&c.extras, id));
    d.receb.retain(|r| r.recebido || !e_dela(&r.extras, id));
    let extras = d.contas.iter_mut().map(|c| &mut c.extras).chain(d.receb.iter_mut().map(|r| &mut r.extras));
    for x in extras.filter(|x| e_dela(x, id)) {
        x.remove("divida");
    }
}

fn detalhe(x: &Divida, hoje: NaiveDate) -> String {
    let feitas = x.parcelas.iter().filter(|p| p.2).count();
    let t = format!("{feitas} de {} {}", x.parcelas.len(), if x.devo { "pagas" } else { "recebidas" });
    let abertas: Vec<_> = x.parcelas.iter().filter(|p| !p.2).collect();
    let (Some(a), Some(z)) = (abertas.first(), abertas.last()) else { return t };
    let atraso = if a.0 < hoje { " (atrasada)" } else { "" };
    format!("{t} · próxima em {}{atraso} · termina em {}", data_br(a.0), data_br(z.0))
}

/// A próxima parcela em aberto: o lançamento e o valor.
fn proxima(d: &Dados, id: &str) -> Option<(Id, Centavos)> {
    let contas = d.contas.iter().filter(|c| !c.paga && e_dela(&c.extras, id)).map(|c| (c.venc, &c.id, c.valor));
    let receb = d.receb.iter().filter(|r| !r.recebido && e_dela(&r.extras, id)).map(|r| (r.data, &r.id, r.valor));
    contas.chain(receb).min_by_key(|p| p.0).map(|p| (p.1.clone(), p.2))
}

#[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let l = lista(&e.dados);
    let pl = ui.global::<Pl>();
    let fim = l.iter().filter(|x| x.devo).flat_map(|x| x.parcelas.iter().filter(|p| !p.2)).map(|p| p.0).max();
    let uma = |x: &Divida| {
        let (falta, pago) = (x.falta(), x.soma(true));
        let prox = proxima(&e.dados, &x.marca.id);
        LinhaDivida {
            id: x.marca.id.as_str().into(),
            nome: x.marca.nome.as_str().into(),
            falta: falta.to_string().into(),
            det: detalhe(x, e.hoje).into(),
            frac: (pago.reais() / (falta + pago).reais().max(0.01)) as f32,
            parcelas: modelo(
                x.parcelas
                    .iter()
                    .map(|p| {
                        if p.2 {
                            1
                        } else if p.0 < e.hoje {
                            2
                        } else {
                            0
                        }
                    })
                    .collect(),
            ),
            sit: if x.parcelas.iter().all(|p| p.2) {
                1
            } else if x.parcelas.iter().any(|p| !p.2 && p.0 < e.hoje) {
                2
            } else {
                0
            },
            prox_valor: prox.as_ref().map_or_default(|p| p.1.to_string().into()),
            prox: prox.map_or_default(|p| p.0.0.into()),
        }
    };
    let lado = |devo: bool, fim: Option<NaiveDate>| LadoDivida {
        total: l.iter().filter(|x| x.devo == devo).map(Divida::falta).sum::<Centavos>().to_string().into(),
        fim: fim.map_or_default(|x| format!("Livre das dívidas em {}", data_br(x)).into()),
        linhas: modelo(l.iter().filter(|x| x.devo == devo).map(uma).collect()),
    };
    pl.set_eu_devo(lado(true, fim));
    pl.set_me_devem(lado(false, None));
    let nenhuma = std::iter::once(SharedString::from("— Sem categoria —"));
    pl.set_div_cats(opcoes(nenhuma.chain(cats_em_ordem(&e.dados).into_iter().map(|c| c.1.into())).collect()));
}

pub fn limpar(pl: &Pl) {
    for f in [Pl::set_div_id, Pl::set_div_nome, Pl::set_div_valor, Pl::set_div_parcelas, Pl::set_div_primeira] {
        f(pl, SharedString::new());
    }
    pl.set_div_tipo(0);
    pl.set_div_cat(0);
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let pl = ui.global::<Pl>();
    let id = pl.get_div_id();
    let r = if id.is_empty() {
        let cats: Vec<Option<Id>> =
            std::iter::once(None).chain(cats_em_ordem(&e.dados).into_iter().map(|c| Some(c.0))).collect();
        let f = Formulario {
            nome: pl.get_div_nome().into(),
            devo: pl.get_div_tipo() == 0,
            valor: pl.get_div_valor().into(),
            parcelas: pl.get_div_parcelas().into(),
            primeira: pl.get_div_primeira().into(),
            cat: pegar(&cats, pl.get_div_cat()),
        };
        criar(&mut e.dados, &f, e.hoje, novo_id).map(|n| format!("🧾 Dívida criada com {n} parcela(s)"))
    } else {
        mudar(&mut e.dados, &id, &pl.get_div_nome(), &pl.get_div_valor()).map(|()| "🧾 Dívida alterada".to_owned())
    };
    match r {
        Ok(aviso) => {
            limpar(&pl);
            servicos::fechar_form(ui);
            gravar(ui, e);
            servicos::avisar(ui, &aviso);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

fn editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(x) = lista(&e.dados).into_iter().find(|x| x.marca.id == id.0) else { return };
    let pl = ui.global::<Pl>();
    let p = x.parcelas.iter().find(|p| !p.2).or(x.parcelas.last());
    pl.set_div_id(id.0.into());
    pl.set_div_nome(x.marca.nome.into());
    pl.set_div_valor(p.map_or_default(|p| p.1.numero().into()));
    ui.global::<crate::Form>().set_aberto("divida".into());
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pl = ui.global::<Pl>();
    pl.on_salvar_divida(com(ui, estado, ao_salvar));
    pl.on_editar_divida(com_id(ui, estado, editar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pl.on_excluir_divida(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(x) = lista(&est.borrow().dados).into_iter().find(|x| x.marca.id == id.as_str()) else { return };
        let abertas = x.parcelas.iter().filter(|p| !p.2).count();
        let texto = format!(
            "Excluir a dívida “{}”? {abertas} parcela(s) em aberto também saem de Meu Movimento. As quitadas ficam no histórico.",
            x.marca.nome
        );
        let (fraca, est) = (ui.as_weak(), est.clone());
        confirmar_exclusao(&ui, &texto, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            excluir(&mut e.dados, &x.marca.id);
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "🗑️ Dívida excluída");
        });
    });
}

#[cfg(test)]
mod tests {
    use fc_core::regras::pagamento::{Diferenca, Lugar, pagar};

    use super::*;

    #[test]
    fn cria_paga_uma_parte_muda_e_exclui() {
        let hoje: NaiveDate = "2026-12-27".parse().unwrap();
        let mut d = crate::acesso::dados_novos();
        let mut n = 0;
        let mut id = || {
            n += 1;
            Id(format!("n{n}"))
        };
        let mut f = Formulario {
            nome: "Carro".into(),
            devo: true,
            valor: "300,00".into(),
            parcelas: "3".into(),
            primeira: "31/01/2027".into(),
            cat: None,
        };
        assert_eq!(criar(&mut d, &f, hoje, &mut id), Ok(3));
        f.devo = false;
        f.nome = "João".into();
        assert_eq!(criar(&mut d, &f, hoje, &mut id), Ok(3));
        let l = lista(&d);
        assert_eq!(l.iter().map(|x| (x.devo, x.falta().0)).collect::<Vec<_>>(), [(true, 90_000), (false, 90_000)]);
        assert_eq!(l[0].parcelas[1].0.to_string(), "2027-02-28", "31 de janeiro + 1 mês");
        // paga 100 da primeira: os 200 que faltam continuam na dívida
        let primeira = d.contas.iter().find(|c| c.desc == "Carro (01/03)").unwrap().id.clone();
        assert!(pagar(&mut d, &primeira, (Centavos(10_000), hoje), &Lugar::Dinheiro, Diferenca::FaltaPagar, &mut id));
        let x = lista(&d).remove(0);
        assert_eq!((x.falta().0, x.soma(true).0), (80_000, 10_000));
        mudar(&mut d, &x.marca.id, "Moto", "250").unwrap();
        assert!(d.contas.iter().any(|c| c.desc == "Moto (02/03)" && c.valor.0 == 25_000));
        excluir(&mut d, &x.marca.id);
        assert_eq!((d.contas.len(), lista(&d).len()), (1, 1), "fica a paga, sem a dívida");
    }
}
