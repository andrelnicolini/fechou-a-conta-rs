//! Valor em dólar nas entradas e comissões: o valor em US$ × a cotação do Banco Central, que se pode ajustar. Fica em
//! `extras.moeda`; o lançamento continua em reais.

use fc_core::dinheiro::Centavos;
use fc_core::entidades::Extras;
use serde_json::json;
use slint::{ComponentHandle, SharedString};

use super::contas::ler_data;
use crate::estado::Estado;
use crate::{Cm, Form, Principal, Rb, Us};

/// O valor em centavos de dólar e quantos reais vale cada dólar.
pub type Dolar = (Centavos, f64);

/// "5,6772" → 5.6772.
fn ler_cotacao(t: &str) -> Option<f64> {
    t.trim().replace(',', ".").parse::<f64>().ok().filter(|c| c.is_finite() && *c > 0.0 && *c < 1000.0)
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "o valor de um lançamento")]
fn reais((usd, cotacao): Dolar) -> Centavos {
    Centavos((usd.0 as f64 * cotacao).round() as i64)
}

pub fn guardar(extras: &mut Extras, dolar: Option<Dolar>) {
    match dolar {
        Some((v, c)) => extras.insert("moeda".into(), json!({ "nome": "USD", "valor": v.0, "cotacao": c })),
        None => extras.remove("moeda"),
    };
}

#[must_use]
pub fn ler(extras: &Extras) -> Option<Dolar> {
    let m = extras.get("moeda")?;
    Some((Centavos(m.get("valor")?.as_i64()?), m.get("cotacao")?.as_f64()?))
}

/// O que está escrito no formulário aberto.
#[must_use]
pub fn da_tela(ui: &Principal) -> Option<Dolar> {
    let us = ui.global::<Us>();
    let v = Centavos::ler(&us.get_valor()).filter(|v| v.0 > 0 && us.get_ligado())?;
    Some((v, ler_cotacao(&us.get_cotacao())?))
}

/// Preenche os campos com o que o lançamento tem (`None`: limpa).
pub fn preencher(ui: &Principal, dolar: Option<Dolar>) {
    let us = ui.global::<Us>();
    us.set_ligado(dolar.is_some());
    us.set_valor(dolar.map_or_default(|d| d.0.numero().into()));
    us.set_cotacao(dolar.map_or_default(|d| d.1.to_string().replace('.', ",").into()));
    us.set_info(SharedString::new());
}

fn calcular(ui: &Principal) {
    let Some(d) = da_tela(ui) else { return };
    let v = SharedString::from(reais(d).numero());
    if ui.global::<Form>().get_aberto() == "comissoes" {
        let cm = ui.global::<Cm>();
        cm.set_valor(v);
        cm.invoke_calcular("valor".into());
    } else {
        ui.global::<Rb>().set_valor(v);
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let us = ui.global::<Us>();
    let fraca = ui.as_weak();
    us.on_calcular(move || {
        if let Some(ui) = fraca.upgrade() {
            calcular(&ui);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    us.on_buscar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let form = ui.global::<Form>().get_aberto();
        let data = if form == "comissoes" { ui.global::<Cm>().get_data() } else { ui.global::<Rb>().get_data() };
        let hoje = est.borrow().hoje;
        let dia = ler_data(&data).unwrap_or(hoje).min(hoje);
        ui.global::<Us>().set_info("Buscando a cotação no Banco Central…".into());
        let fraca = ui.as_weak();
        crate::trabalho::em_segundo_plano(
            move || fc_import::cambio::dolar(dia),
            move |r| {
                let Some(ui) = fraca.upgrade() else { return };
                let us = ui.global::<Us>();
                // fechou a janela ou voltou para reais enquanto buscava
                if ui.global::<Form>().get_aberto() != form || !us.get_ligado() {
                    return;
                }
                let info = match r {
                    Ok(Some((c, dia))) => {
                        us.set_cotacao(c.to_string().replace('.', ",").into());
                        calcular(&ui);
                        format!("✅ Cotação de {} (Banco Central, compra). Pode ajustar.", super::comum::dia(dia))
                    }
                    Ok(None) => "O Banco Central não tem cotação para essa data: escreva à mão.".into(),
                    Err(_) => "Sem internet agora: escreva a cotação à mão.".into(),
                };
                us.set_info(info.into());
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dolar_vira_real_e_volta_do_cadastro() {
        let d = (Centavos(1_250), ler_cotacao("5,6772").unwrap());
        assert_eq!(reais(d).0, 7_097, "12,50 × 5,6772 = 70,965");
        let mut x = Extras::new();
        guardar(&mut x, Some(d));
        assert_eq!(ler(&x), Some(d));
        guardar(&mut x, None);
        assert_eq!(ler(&x), None);
        assert!(["", "0", "-5", "abc", "1.234,5"].iter().all(|t| ler_cotacao(t).is_none()));
    }
}
