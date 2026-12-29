//! Meta de comissões do mês: a do total (`cfg.metaComissoes`) e a de cada plataforma (`metaComissoes` na fonte), em
//! centavos.

use fc_core::data::{AnoMes, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Extras};
use fc_core::regras::analises as an;
use slint::{ComponentHandle, SharedString};

use crate::estado::{AppEstado, Estado};
use crate::telas::comissoes::recebimento;
use crate::telas::comum::{gravar, modelo};
use crate::{LinhaMeta, Pl, Principal, Resumo, servicos};

const CHAVE: &str = "metaComissoes";

fn meta(extras: &Extras) -> Centavos {
    extras.get(CHAVE).and_then(serde_json::Value::as_i64).map_or(Centavos::ZERO, Centavos)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// Vazio: o total do mês.
    pub fonte: String,
    pub alvo: Centavos,
    pub feito: Centavos,
    pub recebido: Centavos,
}

/// O total e as plataformas que têm meta ou já venderam alguma vez.
#[must_use]
pub fn lista(d: &Dados, m: AnoMes) -> Vec<Meta> {
    let comissoes: Vec<_> = d.receb.iter().filter(|r| r.comissao == Some(true)).collect();
    let uma = |fonte: Option<&str>, meta: Centavos| {
        let minhas = || {
            comissoes.iter().filter(|r| {
                an::no_mes(&d.cfg, recebimento(r), m) && fonte.is_none_or(|f| r.origem.as_deref() == Some(f))
            })
        };
        Meta {
            fonte: fonte.unwrap_or_default().to_owned(),
            alvo: meta,
            feito: minhas().map(|r| r.valor).sum(),
            recebido: minhas().filter(|r| r.recebido).map(|r| r.valor).sum(),
        }
    };
    let vende = |nome: &str| comissoes.iter().any(|r| r.origem.as_deref() == Some(nome));
    let fontes = d.plats.iter().filter(|p| meta(&p.extras).0 > 0 || vende(&p.nome));
    std::iter::once(uma(None, meta(&d.cfg.extras))).chain(fontes.map(|p| uma(Some(&p.nome), meta(&p.extras)))).collect()
}

/// `fonte` vazia: o total. Sem valor, tira a meta.
///
/// # Errors
/// Valor que não dá para ler.
pub fn mudar(d: &mut Dados, fonte: &str, texto: &str) -> Result<(), &'static str> {
    let v = match texto.trim() {
        "" => Centavos::ZERO,
        t => Centavos::ler(t).filter(|v| v.0 >= 0).ok_or("Escreva a meta em reais, como 1.500,00.")?,
    };
    let extras = match fonte {
        "" => Some(&mut d.cfg.extras),
        f => d.plats.iter_mut().find(|p| p.nome == f).map(|p| &mut p.extras),
    };
    if let Some(x) = extras {
        if v.0 == 0 {
            x.remove(CHAVE);
        } else {
            x.insert(CHAVE.into(), v.0.into());
        }
    }
    Ok(())
}

#[allow(clippy::cast_possible_truncation, reason = "fração para a tela")]
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let l = lista(&e.dados, e.mes);
    let pl = ui.global::<Pl>();
    let t = &l[0];
    let falta = Centavos((t.alvo - t.feito).0.max(0));
    let (d1, d2) = an::faixa_mes(&e.dados.cfg, e.mes);
    let card = |rot: &str, valor: Centavos, det: String, tom| Resumo {
        rotulo: rot.into(),
        valor: valor.to_string().into(),
        detalhe: det.into(),
        dinheiro: true,
        tom,
        ..Resumo::default()
    };
    let bateu = t.alvo.0 > 0 && falta.0 == 0;
    let mut cards = vec![
        card("🤝 Comissões do mês", t.feito, format!("{} já recebidas", t.recebido), 1),
        card("🎯 Meta do mês", t.alvo, String::new(), 0),
        card("⏳ Falta para a meta", falta, if bateu { "meta batida! 🎉".into() } else { String::new() }, 0),
    ];
    if falta.0 > 0 && e.hoje >= d1 && e.hoje <= d2 {
        let n = dias(e.hoje, d2) + 1;
        cards.push(card("📅 Por dia até o fim", Centavos((falta.0 + n - 1) / n), format!("em {n} dia(s)"), 0));
    }
    pl.set_cards(modelo(cards));
    pl.set_metas(modelo(
        l.iter()
            .map(|x| {
                let frac = if x.alvo.0 > 0 { x.feito.reais() / x.alvo.reais() } else { 0.0 };
                LinhaMeta {
                    fonte: x.fonte.as_str().into(),
                    meta: if x.alvo.0 > 0 { x.alvo.numero().into() } else { SharedString::new() },
                    feito: x.feito.to_string().into(),
                    recebido: x.recebido.to_string().into(),
                    pct: if x.alvo.0 > 0 { format!("{:.0}%", frac * 100.0).into() } else { "—".into() },
                    frac: frac.clamp(0.0, 1.0) as f32,
                }
            })
            .collect(),
    ));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Pl>().on_mudar_meta(move |fonte, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        match mudar(&mut e.dados, &fonte, &texto) {
            Ok(()) => gravar(&ui, &mut e),
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ {erro}")),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_e_por_plataforma() {
        let mut d: Dados = serde_json::from_value(serde_json::json!({
            "plats": [{ "id": "a", "nome": "Loja A" }, { "id": "b", "nome": "Loja B" }, { "id": "c", "nome": "Salário" }],
            "receb": [
                { "id": "1", "valor": 5_000, "data": "2026-12-10", "comissao": true, "origem": "Loja A", "recebido": true,
                  "recebidoEm": "2026-12-10" },
                { "id": "2", "valor": 3_000, "data": "2026-12-20", "comissao": true, "origem": "Loja B" },
                { "id": "3", "valor": 9_000, "data": "2026-11-20", "comissao": true, "origem": "Loja B" },
                { "id": "4", "valor": 99_000, "data": "2026-12-05", "origem": "Salário" }
            ]
        }))
        .unwrap();
        mudar(&mut d, "", "100,00").unwrap();
        mudar(&mut d, "Loja A", "40").unwrap();
        assert!(mudar(&mut d, "", "abc").is_err());
        let l = lista(&d, AnoMes { ano: 2026, mes: 12 });
        let v: Vec<_> = l.iter().map(|x| (x.fonte.as_str(), x.alvo.0, x.feito.0, x.recebido.0)).collect();
        assert_eq!(v, [("", 10_000, 8_000, 5_000), ("Loja A", 4_000, 5_000, 5_000), ("Loja B", 0, 3_000, 0)]);
        mudar(&mut d, "Loja A", "").unwrap();
        assert_eq!(lista(&d, AnoMes { ano: 2026, mes: 12 })[1].alvo.0, 0);
    }
}
