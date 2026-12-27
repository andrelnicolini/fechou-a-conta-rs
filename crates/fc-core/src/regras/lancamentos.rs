//! Regras de lançamentos: situação de contas e entradas, contas fixas, comissões e banco padrão.

use chrono::NaiveDate;
use serde::Serialize;

use crate::config::Config;
use crate::data::{AnoMes, add_meses, dia_no_mes, dias};
use crate::dinheiro::Centavos;
use crate::entidades::{Banco, Conta, Dados, Recebimento};
use crate::id::Id;
use crate::regras::categorizacao::sem_acento;

/// Os cadastros em ordem alfabética: todas as listas e menus do app seguem a ordem deles.
pub fn em_ordem(d: &mut Dados) {
    d.bancos.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.aplic.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.pix.sort_by_cached_key(|x| sem_acento(x.nome.as_deref().unwrap_or_default()));
    d.cats.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.plats.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.cartoes.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.lojas.sort_by_cached_key(|x| sem_acento(&x.nome));
    d.favs.sort_by_cached_key(|x| sem_acento(&x.nome));
    if let Some(l) = d.cfg.extras.get_mut("motivos").and_then(serde_json::Value::as_array_mut) {
        l.sort_by_cached_key(|x| sem_acento(x.as_str().unwrap_or_default()));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusConta {
    Paga,
    Vencida,
    Vence,
    Aberta,
}

impl StatusConta {
    /// `ICO_SIT` + `ROTULO` do original, como aparece na etiqueta de situação.
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Paga => "Paga",
            Self::Aberta => "Em aberto",
            Self::Vence => "Vence logo",
            Self::Vencida => "Vencida",
        }
    }

    #[must_use]
    pub fn icone(self) -> &'static str {
        match self {
            Self::Paga => "✅",
            Self::Aberta => "📅",
            Self::Vence => "⏳",
            Self::Vencida => "⚠️",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusReceb {
    Recebido,
    Atrasado,
    Previsto,
}

impl StatusReceb {
    #[must_use]
    pub fn rotulo(self) -> &'static str {
        match self {
            Self::Recebido => "Recebido",
            Self::Previsto => "Previsto",
            Self::Atrasado => "Atrasado",
        }
    }

    #[must_use]
    pub fn icone(self) -> &'static str {
        match self {
            Self::Recebido => "✅",
            Self::Previsto => "📅",
            Self::Atrasado => "⚠️",
        }
    }
}

/// `statusConta`: vence em até `alerta` dias = "vence".
#[must_use]
pub fn status_conta(c: &Conta, hoje: NaiveDate, alerta: u32) -> StatusConta {
    if c.paga {
        return StatusConta::Paga;
    }
    match dias(hoje, c.venc) {
        d if d < 0 => StatusConta::Vencida,
        d if d <= i64::from(alerta) => StatusConta::Vence,
        _ => StatusConta::Aberta,
    }
}

#[must_use]
pub fn status_receb(r: &Recebimento, hoje: NaiveDate) -> StatusReceb {
    if r.recebido {
        StatusReceb::Recebido
    } else if r.data < hoje {
        StatusReceb::Atrasado
    } else {
        StatusReceb::Previsto
    }
}

/// Quanto uma conta já paga saiu mais barata que o valor dela. Paga com juros não é economia negativa.
#[must_use]
pub fn economia(c: &Conta) -> Centavos {
    match (c.paga, c.valor_original) {
        (true, Some(o)) => (o - c.valor).max(Centavos::ZERO),
        _ => Centavos::ZERO,
    }
}

/// `gerarFixas`: cria as contas das fixas ativas até o mês seguinte ao de `hoje`, avançando `gerado_ate`
/// (um mês apagado de propósito não volta). No original só roda no celular desde a v1.36; quem chama decide.
pub fn gerar_fixas(d: &mut Dados, hoje: NaiveDate, novo_id: &mut dyn FnMut() -> Id) -> usize {
    let ate = AnoMes::de(add_meses(AnoMes::de(hoje).primeiro_dia(), 1));
    let mut novas = Vec::new();
    for f in d.fixas.iter_mut().filter(|f| f.ativo) {
        while f.gerado_ate < ate {
            f.gerado_ate = f.gerado_ate.somar(1);
            let mut c = Conta::nova(novo_id(), f.desc.clone(), f.valor, dia_no_mes(f.gerado_ate, f.dia));
            c.cat_id.clone_from(&f.cat_id);
            c.banco_id.clone_from(&f.banco_id);
            c.fixa_id = Some(f.id.clone());
            novas.push(c);
        }
    }
    let n = novas.len();
    d.contas.extend(novas);
    n
}

/// Comissão de uma venda: `round2(venda × pct / 100)`.
#[must_use]
pub fn valor_comissao(venda: Centavos, pct: f64) -> Centavos {
    venda.pct(pct)
}

fn texto_cfg<'a>(cfg: &'a Config, chave: &str) -> Option<&'a serde_json::Value> {
    cfg.extras.get(chave)
}

/// Banco que vem escolhido numa conta nova: o da categoria (`cfg.bancoCat`, se o banco ainda está ativo)
/// ou o banco padrão (`cfg.bancoPadrao`, também só se ativo).
#[must_use]
pub fn banco_padrao(cfg: &Config, bancos: &[Banco], cat_id: Option<&Id>) -> Option<Id> {
    let ativo = |id: &str| bancos.iter().any(|b| b.id.as_str() == id && b.encerrado != Some(true));
    let da_cat = cat_id.and_then(|c| texto_cfg(cfg, "bancoCat")?.get(c.as_str())?.as_str()).filter(|b| ativo(b));
    da_cat.or_else(|| texto_cfg(cfg, "bancoPadrao")?.as_str().filter(|b| ativo(b))).map(|b| Id(b.to_owned()))
}

#[cfg(test)]
mod testes_ordem {
    use super::*;

    #[test]
    fn cadastros_em_ordem_alfabetica() {
        let mut d: Dados = serde_json::from_value(serde_json::json!({
            "cats": [{ "id": "1", "nome": "Saúde" }, { "id": "2", "nome": "água" }, { "id": "3", "nome": "Lazer" }],
            "cfg": { "motivos": ["Negociação", "À vista"] }
        }))
        .expect("dados");
        em_ordem(&mut d);
        assert_eq!(d.cats.iter().map(|c| c.nome.as_str()).collect::<Vec<_>>(), ["água", "Lazer", "Saúde"]);
        assert_eq!(d.cfg.extras["motivos"], serde_json::json!(["À vista", "Negociação"]));
    }
}
