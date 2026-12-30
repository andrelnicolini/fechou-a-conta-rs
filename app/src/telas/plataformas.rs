//! Comparar plataformas: as comissões de cada uma nos 12 meses até o do topo, e quantos dias levam para pagar.

use fc_core::data::{AnoMes, MESES, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises::mes_de;
use slint::{ComponentHandle, SharedString};

use super::comissoes::{recebimento, validada_em};
use super::comum::modelo;
use super::detalhe::chave;
use super::painel::{curto, teto_bonito};
use super::receb::rotulo_fonte;
use crate::estado::AppEstado;
use crate::{ColunaPt, LinhaPt, Marca, PedacoPt, Principal, Pt, Resumo};

#[derive(Clone, Debug, PartialEq)]
pub struct Plataforma {
    pub nome: String,
    pub vendas: usize,
    pub por_mes: [Centavos; 12],
    pub recebido: Centavos,
    /// Média de dias entre a validação e o dia em que caiu.
    pub dias: Option<i64>,
}

impl Plataforma {
    fn total(&self) -> Centavos {
        self.por_mes.iter().copied().sum()
    }
}

/// Da que rendeu mais para a que rendeu menos, nos 12 meses que terminam em `fim`.
#[must_use]
pub fn lista(d: &Dados, fim: AnoMes) -> Vec<Plataforma> {
    let mut l: Vec<(Plataforma, Vec<i64>)> = Vec::new();
    for r in d.receb.iter().filter(|r| r.comissao == Some(true)) {
        let mes = mes_de(&d.cfg, recebimento(r));
        let Some(i) = (0..12).find(|i| fim.somar(*i - 11) == mes) else { continue };
        let nome = r.origem.clone().unwrap_or_default();
        let k = l.iter().position(|x| x.0.nome == nome).unwrap_or_else(|| {
            let nova =
                Plataforma { nome, vendas: 0, por_mes: [Centavos::ZERO; 12], recebido: Centavos::ZERO, dias: None };
            l.push((nova, Vec::new()));
            l.len() - 1
        });
        let (p, prazos) = &mut l[k];
        p.vendas += 1;
        p.por_mes[usize::try_from(i).unwrap_or(0)] += r.valor;
        if r.recebido {
            p.recebido += r.valor;
            prazos.extend(validada_em(r).zip(r.recebido_em()).map(|(v, c)| dias(v, c)));
        }
    }
    let mut l: Vec<Plataforma> = l
        .into_iter()
        .map(|(mut p, z)| {
            let n = i64::try_from(z.len()).unwrap_or(0);
            p.dias = (n > 0).then(|| (z.iter().sum::<i64>() + n / 2) / n);
            p
        })
        .collect();
    l.sort_by(|a, b| b.total().cmp(&a.total()).then_with(|| a.nome.cmp(&b.nome)));
    l
}

#[allow(clippy::cast_possible_truncation, reason = "frações para a tela")]
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let l = lista(d, e.mes);
    let pt = ui.global::<Pt>();
    let soma_mes = |i: usize| l.iter().map(|p| p.por_mes[i]).sum::<Centavos>();
    let teto = teto_bonito((0..12).map(|i| soma_mes(i).reais()).fold(0.0, f64::max));
    let rotulo = |p: &Plataforma| {
        if p.nome.is_empty() {
            ("Sem plataforma".to_owned(), rotulo_fonte(d, None).1)
        } else {
            rotulo_fonte(d, Some(&p.nome))
        }
    };
    pt.set_colunas(modelo(
        (0..12_usize)
            .map(|i| {
                let m = e.mes.somar(i32::try_from(i).unwrap_or(0) - 11);
                let mut base = 0.0;
                let pedacos = l
                    .iter()
                    .filter(|p| p.por_mes[i].0 > 0)
                    .map(|p| {
                        let h = p.por_mes[i].reais() / teto;
                        base += h;
                        PedacoPt { y: (1.0 - base) as f32, h: h as f32, cor: rotulo(p).1 }
                    })
                    .collect();
                ColunaPt {
                    rot: format!("{}/{:02}", MESES[m.mes as usize - 1], m.ano % 100).into(),
                    total: if soma_mes(i).0 == 0 { SharedString::new() } else { curto(soma_mes(i).reais()).into() },
                    pedacos: modelo(pedacos),
                    chave: if soma_mes(i).0 == 0 { SharedString::new() } else { chave("comissoes", m, "") },
                }
            })
            .collect(),
    ));
    let marca = |v: f64| Marca { pos: (1.0 - v / teto) as f32, texto: curto(v).into() };
    pt.set_eixo(modelo([teto, teto / 2.0, 0.0].map(marca).to_vec()));
    let total: Centavos = l.iter().map(Plataforma::total).sum();
    let card = |rot: &str, valor: String, det: String, dinheiro| Resumo {
        rotulo: rot.into(),
        valor: valor.into(),
        detalhe: det.into(),
        dinheiro,
        tom: 0,
        ..Resumo::default()
    };
    let rapida = l.iter().filter_map(|p| Some((p.dias?, p))).min_by_key(|x| x.0);
    let mut cards = vec![
        Resumo { tom: 1, ..card("🤝 Comissões em 12 meses", total.to_string(), String::new(), true) },
        Resumo { tom: 1, ..card("📅 Média por mês", Centavos(total.0 / 12).to_string(), String::new(), true) },
    ];
    if let Some(p) = l.first() {
        cards.push(card("🏆 A que mais rendeu", rotulo(p).0, p.total().to_string(), false));
    }
    if let Some((n, p)) = rapida {
        cards.push(card("⚡ A que paga mais rápido", rotulo(p).0, format!("{n} dia(s) depois de validar"), false));
    }
    pt.set_cards(modelo(cards));
    let ano = (0..12).map(|i| e.mes.somar(i - 11).to_string()).collect::<Vec<_>>().join(",");
    pt.set_linhas(modelo(
        l.iter()
            .map(|p| {
                let (nome, cor) = rotulo(p);
                let t = p.total();
                LinhaPt {
                    chave: chave("comissao", &ano, &p.nome),
                    nome: nome.into(),
                    cor,
                    vendas: p.vendas.to_string().into(),
                    total: t.to_string().into(),
                    media: Centavos(t.0 / 12).to_string().into(),
                    recebido: p.recebido.to_string().into(),
                    falta: (t - p.recebido).to_string().into(),
                    dias: p.dias.map_or_else(|| "—".into(), |n| format!("{n} dia(s)").into()),
                }
            })
            .collect(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doze_meses_e_dias_ate_pagar() {
        let d: Dados = serde_json::from_value(serde_json::json!({ "receb": [
            { "id": "1", "valor": 5_000, "data": "2026-12-10", "comissao": true, "origem": "A", "recebido": true,
              "recebidoEm": "2026-12-11", "validadaEm": "2026-12-01" },
            { "id": "2", "valor": 1_000, "data": "2026-01-10", "comissao": true, "origem": "A", "recebido": true,
              "recebidoEm": "2026-01-10", "validadaEm": "2026-01-05" },
            { "id": "3", "valor": 9_000, "data": "2026-11-20", "comissao": true, "origem": "B" },
            { "id": "4", "valor": 9_000, "data": "2025-12-20", "comissao": true, "origem": "B" },
            { "id": "5", "valor": 99_000, "data": "2026-12-05", "origem": "A" }
        ]}))
        .unwrap();
        let l = lista(&d, AnoMes { ano: 2026, mes: 12 });
        let v: Vec<_> = l.iter().map(|p| (p.nome.as_str(), p.vendas, p.total().0, p.recebido.0, p.dias)).collect();
        assert_eq!(v, [("B", 1, 9_000, 0, None), ("A", 2, 6_000, 6_000, Some(8))]);
        assert_eq!((l[1].por_mes[0].0, l[1].por_mes[11].0), (1_000, 5_000));
    }
}
