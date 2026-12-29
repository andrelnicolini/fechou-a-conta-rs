//! O calendário do mês e o saldo previsto dia a dia. As comissões a receber ficam à parte: o banco só vê o saque delas.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{add_dias, data_br, dias as entre};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{self, gravar, modelo};
use crate::telas::detalhe::chave;
use crate::telas::painel::{caminho, curto, saldo_no_dia, teto_bonito};
use crate::{DiaCal, ItemCal, LinhaRl, Marca, Pl, Principal, Resumo, servicos};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub texto: String,
    pub valor: Centavos,
    /// 0 sai, 1 entra, 2 comissão.
    pub tipo: i32,
    /// "paga", "a receber"…
    pub sit: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dia {
    pub data: NaiveDate,
    pub itens: Vec<Item>,
    /// O saldo no fim do dia: o que há mesmo até ontem; de hoje em diante, com o que falta pagar e receber.
    pub certo: Centavos,
    /// O mesmo, somando as comissões que ainda vão cair.
    pub com_comissoes: Centavos,
    /// Só em hoje: o que está em atraso, por tipo, e por isso conta no saldo deste dia.
    pub atraso: [Centavos; 3],
}

impl Dia {
    fn soma(&self, tipo: i32) -> Centavos {
        self.itens.iter().filter(|i| i.tipo == tipo).map(|i| i.valor).sum()
    }

    /// O que mexe no saldo do dia: os itens dele e, em hoje, o atrasado.
    fn mexe(&self, tipo: usize) -> Centavos {
        self.soma(i32::try_from(tipo).unwrap_or(0)) + self.atraso[tipo]
    }
}

/// Tudo o que entra e sai: o dia (o do pagamento, no que já foi pago), o que é e se ainda está em aberto.
#[must_use]
pub fn itens(d: &Dados, hoje: NaiveDate) -> Vec<(NaiveDate, Item, bool)> {
    let mut l: Vec<(NaiveDate, Item, bool)> = Vec::new();
    for c in &d.contas {
        let dia = if c.paga { c.paga_em.unwrap_or(c.venc) } else { c.venc };
        let sit = if c.paga {
            "paga"
        } else if c.venc < hoje {
            "atrasada"
        } else {
            "a pagar"
        };
        l.push((dia, Item { texto: c.desc.clone(), valor: c.valor, tipo: 0, sit }, !c.paga));
    }
    for r in &d.receb {
        let comissao = r.comissao == Some(true);
        let texto = r.desc.clone().or_else(|| r.origem.clone()).unwrap_or_else(|| "Entrada".into());
        let sit = if r.recebido { "recebida" } else { "a receber" };
        let item = Item { texto, valor: r.valor, tipo: if comissao { 2 } else { 1 }, sit };
        l.push((r.recebido_em().unwrap_or(r.data), item, !r.recebido));
    }
    l
}

/// Os dias de `de` até `ate`. O que está atrasado aparece no dia dele e pesa no saldo de hoje.
#[must_use]
pub fn dias(d: &Dados, de: NaiveDate, ate: NaiveDate, hoje: NaiveDate) -> Vec<Dia> {
    let l = itens(d, hoje);
    let tenho = saldo_no_dia(d, hoje, hoje);
    let falta = |ate: NaiveDate, tipo: i32| -> Centavos {
        l.iter().filter(|(dia, i, aberto)| *aberto && *dia <= ate && i.tipo == tipo).map(|(_, i, _)| i.valor).sum()
    };
    de.iter_days()
        .take_while(|x| *x <= ate)
        .map(|x| {
            let certo = if x < hoje { saldo_no_dia(d, x, hoje) } else { tenho + falta(x, 1) - falta(x, 0) };
            Dia {
                data: x,
                itens: l.iter().filter(|i| i.0 == x).map(|i| i.1.clone()).collect(),
                certo,
                com_comissoes: if x < hoje { certo } else { certo + falta(x, 2) },
                atraso: if x == hoje { [0, 1, 2].map(|t| falta(add_dias(hoje, -1), t)) } else { [Centavos::ZERO; 3] },
            }
        })
        .collect()
}

/// O primeiro dos próximos 45 dias em que o saldo, sem as comissões, fica abaixo do mínimo (`limiteNeg`).
#[must_use]
pub fn aperto(d: &Dados, hoje: NaiveDate) -> Option<(NaiveDate, Centavos)> {
    dias(d, hoje, add_dias(hoje, 45), hoje).into_iter().find(|x| x.certo < d.cfg.limite_neg).map(|x| (x.data, x.certo))
}

/// O dia no calendário: do maior valor para o menor, com o atrasado que pesa em hoje na frente. A cor não conta as
/// comissões, como o saldo: no banco entra o saque delas.
fn celula(x: &Dia, hoje: NaiveDate, alerta: i64) -> DiaCal {
    let item = |nome: &str, v: Centavos, tipo: i32, sit: i32| ItemCal {
        nome: nome.into(),
        valor: v.to_string().into(),
        entra: tipo != 0,
        sit,
    };
    let mut l: Vec<&Item> = x.itens.iter().collect();
    l.sort_by_key(|i| std::cmp::Reverse(i.valor));
    let atraso = (0..3).filter(|t| x.atraso[*t].0 != 0).map(|t| {
        let nome = if t == 0 { "Contas em atraso" } else { "Entradas em atraso" };
        item(nome, x.atraso[t], i32::try_from(t).unwrap_or(0), 2)
    });
    let itens = l.into_iter().map(|i| {
        let sit = match i.sit {
            "paga" | "recebida" => 1,
            _ if x.data < hoje => 2,
            "a pagar" if entre(hoje, x.data) <= alerta => 3,
            _ => 0,
        };
        item(&i.texto, i.valor, i.tipo, sit)
    });
    DiaCal {
        data: data_br(x.data).into(),
        n: x.data.day().to_string().into(),
        itens: modelo(atraso.chain(itens).collect()),
        saldo: x.certo.to_string().into(),
        tom: match x.mexe(1).cmp(&x.mexe(0)) {
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => 2,
            std::cmp::Ordering::Equal => 0,
        },
        neg: x.certo.0 < 0,
        hoje: x.data == hoje,
        passou: x.data < hoje,
    }
}

const SEMANA: [&str; 7] = ["Domingo", "Segunda", "Terça", "Quarta", "Quinta", "Sexta", "Sábado"];

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, hoje) = (&e.dados, e.hoje);
    let pl = ui.global::<Pl>();
    let (d1, d2) = an::faixa_mes(&d.cfg, e.mes);
    let l = dias(d, d1, d2, hoje);
    let ini = usize::try_from(d.cfg.extras.get("semanaInicio").and_then(Value::as_i64).unwrap_or(1)).unwrap_or(1) % 7;
    pl.set_semana(modelo((0..7).map(|i| SEMANA[(i + ini) % 7].into()).collect()));
    let vazios = (d1.weekday().num_days_from_sunday() as usize + 7 - ini) % 7;
    let mut cels = vec![DiaCal::default(); vazios];
    cels.extend(l.iter().map(|x| celula(x, hoje, i64::from(d.cfg.alerta))));
    cels.resize(cels.len().div_ceil(7) * 7, DiaCal::default());
    pl.set_linhas_cal(modelo(cels.chunks(7).map(|c| modelo(c.to_vec())).collect()));
    let soma = |t| l.iter().map(|x| x.soma(t)).sum::<Centavos>();
    let card = |rot: &str, v: Centavos, tom| Resumo {
        rotulo: rot.into(),
        valor: v.to_string().into(),
        detalhe: SharedString::new(),
        dinheiro: true,
        tom: if v.0 < 0 { 2 } else { tom },
        ..Resumo::default()
    };
    let fim = l.last().map_or(Centavos::ZERO, |x| x.certo);
    pl.set_do_mes(modelo(vec![
        card("Entradas", soma(1), 1),
        card("Saídas", soma(0), 0),
        card("Comissões", soma(2), 1),
        card(if d2 < hoje { "Terminou com" } else { "Deve terminar com" }, fim, 0),
    ]));
}

/// 30, 60 ou 90 dias.
fn alcance(opcao: i32) -> i64 {
    30 * i64::from(opcao.clamp(0, 2) + 1)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "frações para a tela")]
pub fn mostrar_previsao(ui: &Principal, e: &AppEstado) {
    crate::telas::projecao::mostrar(ui, e);
    let (d, hoje) = (&e.dados, e.hoje);
    let pl = ui.global::<Pl>();
    let l = dias(d, hoje, add_dias(hoje, alcance(pl.get_alcance())), hoje);
    let piso = d.cfg.limite_neg;
    pl.set_minimo(if piso.0 == 0 { SharedString::new() } else { piso.numero().into() });
    let todos = || l.iter().flat_map(|x| [x.certo, x.com_comissoes]).chain([piso]).map(Centavos::reais);
    let (alto, menor) = (teto_bonito(todos().fold(0.0, f64::max)), todos().fold(0.0, f64::min));
    let baixo = if menor < 0.0 { -teto_bonito(-menor) } else { 0.0 };
    let y = |v: f64| (alto - v) / (alto - baixo);
    let x = |i: usize| (i as f64 + 0.5) / l.len() as f64;
    let linha =
        |f: fn(&Dia) -> Centavos| caminho(l.iter().enumerate().map(|(i, p)| (x(i) * 1000.0, y(f(p).reais()) * 1000.0)));
    let tem_comissao = l.iter().any(|x| x.com_comissoes != x.certo);
    pl.set_linha(linha(|x| x.certo).into());
    pl.set_linha2(if tem_comissao { linha(|x| x.com_comissoes).into() } else { SharedString::new() });
    pl.set_zero(if baixo < 0.0 { y(0.0) as f32 } else { -1.0 });
    let (x0, xn, base) = (x(0) * 1000.0, x(l.len() - 1) * 1000.0, y(0.0) * 1000.0);
    pl.set_area(format!("{} L {xn:.1} {base:.1} L {x0:.1} {base:.1} Z", linha(|x| x.certo)).into());
    pl.set_piso(if piso.0 > 0 { y(piso.reais()) as f32 } else { -1.0 });
    pl.set_eixo(eixo(alto, baixo));
    let salto = l.len().div_ceil(12).max(1);
    pl.set_marcas(modelo(
        l.iter()
            .enumerate()
            .step_by(salto)
            .map(|(i, p)| Marca { pos: x(i) as f32, texto: data_br(p.data)[..5].into() })
            .collect(),
    ));
    let menor = l.iter().enumerate().min_by_key(|(_, x)| x.certo.0).map(|(i, m)| {
        pl.set_menor(Marca { pos: x(i) as f32, texto: format!("{} em {}", m.certo, comum::dia(m.data)).into() });
        pl.set_menor_y(y(m.certo.reais()) as f32);
        m
    });
    let card = |rot: &str, v: Centavos, det: String| Resumo {
        rotulo: rot.into(),
        valor: v.to_string().into(),
        detalhe: det.into(),
        dinheiro: true,
        tom: if v.0 < 0 { 2 } else { 0 },
        ..Resumo::default()
    };
    let fim = l.last();
    let mut cards = vec![card("💰 Tenho hoje", saldo_no_dia(d, hoje, hoje), String::new())];
    if let (Some(m), Some(f)) = (menor, fim) {
        cards.push(card("📉 Menor saldo", m.certo, format!("em {}", comum::dia(m.data))));
        cards.push(card("🎯 No fim", f.certo, format!("em {}", comum::dia(f.data))));
        if tem_comissao {
            cards.push(card("🤝 Com as comissões", f.com_comissoes, format!("em {}", comum::dia(f.data))));
        }
    }
    pl.set_cards(modelo(cards));
    let aperto = l.iter().find(|x| x.certo < piso);
    pl.set_aperto_dia(aperto.map_or_else(SharedString::new, |x| data_br(x.data).into()));
    pl.set_aperto(aperto.map_or_else(SharedString::new, |x| {
        let n = entre(hoje, x.data);
        let quando = if n == 0 {
            "hoje".into()
        } else {
            format!(
                "em {}, daqui a {}",
                comum::dia(x.data),
                comum::quantas(usize::try_from(n).unwrap_or(0), "dia", "dias")
            )
        };
        format!("O dinheiro aperta {quando}: o saldo previsto fica em {}", x.certo).into()
    }));
    pl.set_movimentos(modelo(
        l.iter()
            .filter(|x| (0..3).any(|t| x.mexe(t).0 != 0))
            .map(|x| {
                let atraso = x.atraso.iter().any(|v| v.0 != 0).then_some("Em atraso");
                let nomes: Vec<&str> = atraso.into_iter().chain(x.itens.iter().map(|i| i.texto.as_str())).collect();
                let v = |t: usize| if x.mexe(t).0 == 0 { "—".to_owned() } else { x.mexe(t).to_string() };
                let c = [data_br(x.data), nomes.join(" · "), v(1), v(0), v(2), x.certo.to_string()];
                LinhaRl {
                    chave: chave("dia", "", &data_br(x.data)),
                    c: modelo(c.into_iter().map(SharedString::from).collect()),
                    neg: x.certo.0 < 0,
                    total: false,
                    tom: 0,
                }
            })
            .collect(),
    ));
}

/// As marcas do eixo dos valores: o teto, zero e o piso.
#[allow(clippy::cast_possible_truncation, reason = "frações para a tela")]
pub(super) fn eixo(alto: f64, baixo: f64) -> slint::ModelRc<Marca> {
    let mut v = vec![alto, alto / 2.0, 0.0];
    if baixo < 0.0 {
        v.push(baixo);
    }
    let marca = |v: f64| Marca { pos: ((alto - v) / (alto - baixo)) as f32, texto: curto(v).into() };
    modelo(v.into_iter().map(marca).collect())
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pl = ui.global::<Pl>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pl.on_redesenhar(move || {
        if let Some(ui) = fraca.upgrade() {
            est.borrow_mut().mexeu();
            super::mostrar(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pl.on_mudar_minimo(move |t| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(v) = (if t.trim().is_empty() { Some(Centavos::ZERO) } else { Centavos::ler(&t) }).filter(|v| v.0 >= 0)
        else {
            servicos::avisar(&ui, "⚠️ Escreva um valor, como 500,00.");
            return;
        };
        e.dados.cfg.limite_neg = v;
        gravar(&ui, &mut e);
    });
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn dia_a_dia_separa_as_comissoes_e_conta_o_atrasado_hoje() {
        let dia = |t: &str| t.parse::<NaiveDate>().unwrap();
        let mut d: Dados = serde_json::from_value(serde_json::json!({
            "bancos": [{ "id": "b", "nome": "Banco", "saldoInicial": 100_000, "dataSaldo": "2027-01-01" }],
            "contas": [
                { "id": "1", "desc": "Atrasada", "valor": 10_000, "venc": "2027-01-05", "bancoId": "b" },
                { "id": "2", "desc": "Luz", "valor": 20_000, "venc": "2027-01-12", "bancoId": "b" }
            ],
            "receb": [
                { "id": "3", "desc": "Salário", "valor": 50_000, "data": "2027-01-13", "bancoId": "b" },
                { "id": "4", "desc": "Venda", "valor": 7_000, "data": "2027-01-12", "comissao": true }
            ]
        }))
        .unwrap();
        let l = dias(&d, dia("2027-01-09"), dia("2027-01-13"), dia("2027-01-10"));
        let certo: Vec<i64> = l.iter().map(|x| x.certo.0).collect();
        assert_eq!(certo, [100_000, 90_000, 90_000, 70_000, 120_000]);
        assert_eq!(l[4].com_comissoes.0, 127_000, "a comissão só na outra linha");
        assert_eq!((l[3].soma(0).0, l[3].soma(1).0, l[3].soma(2).0), (20_000, 0, 7_000));
        assert_eq!(l[1].atraso.map(|v| v.0), [10_000, 0, 0], "o atrasado explica a queda de hoje");
        assert!(l.iter().filter(|x| x.data != dia("2027-01-10")).all(|x| x.atraso == [Centavos::ZERO; 3]));
        // no calendário: hoje abre com o atrasado, e a cor é a do que pesou mais
        let c: Vec<DiaCal> = l.iter().map(|x| celula(x, dia("2027-01-10"), 1)).collect();
        let nomes = |i: usize| c[i].itens.iter().map(|x| (x.nome.to_string(), x.sit)).collect::<Vec<_>>();
        assert_eq!(nomes(1), [("Contas em atraso".to_owned(), 2)]);
        assert_eq!(nomes(3), [("Luz".to_owned(), 0), ("Venda".to_owned(), 0)]);
        assert_eq!(c.iter().map(|x| x.tom).collect::<Vec<_>>(), [0, 2, 0, 2, 1]);
        d.cfg.limite_neg = Centavos(80_000);
        assert_eq!(aperto(&d, dia("2027-01-10")), Some((dia("2027-01-12"), Centavos(70_000))));
    }
}
