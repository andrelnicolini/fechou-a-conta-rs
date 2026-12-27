//! Corrigir um pagamento já feito, no painel ao lado de "Minhas contas": o dia e de onde saiu o dinheiro.

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::entidades::Conta;
use fc_core::id::Id;
use fc_core::regras::pagamento::{guardar_lugar, lugar};
use slint::ComponentHandle;

use super::comum::gravar;
use super::contas::{ler_data, mostrar_painel};
use super::pagar::lugares;
use crate::estado::AppEstado;
use crate::{Ct, Principal, servicos};

/// Troca o dia do pagamento (vazio = sem data); `false` se já era esse.
///
/// # Errors
/// Texto para mostrar quando a data não existe ou é depois de hoje.
pub(super) fn mudar_data(c: &mut Conta, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
    let nova = if texto.trim().is_empty() { None } else { Some(ler_pago_em(texto, hoje)?) };
    let mudou = c.paga_em != nova;
    c.paga_em = nova;
    Ok(mudou)
}

/// A data de um pagamento já feito.
///
/// # Errors
/// Texto para mostrar quando a data não existe ou é depois de hoje.
pub fn ler_pago_em(texto: &str, hoje: NaiveDate) -> Result<NaiveDate, String> {
    let data = ler_data(texto).ok_or("A data tem de ser dd/mm/aaaa.")?;
    if data > hoje { Err("A data não pode ser depois de hoje.".into()) } else { Ok(data) }
}

pub fn ao_mudar_data(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    let id = Id(ct.get_painel_id().to_string());
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id == id && c.paga) else { return };
    match mudar_data(c, &ct.get_painel_pago_em(), e.hoje) {
        Ok(false) => {}
        Ok(true) => {
            let dia = c.paga_em.map_or_else(|| "sem data".into(), |p| data_br(p, "%d/%m/%Y"));
            servicos::avisar(ui, &format!("📅 {}: pago em {dia}", c.desc));
            gravar(ui, e);
        }
        Err(erro) => {
            servicos::avisar(ui, &format!("⚠️ {erro}"));
            mostrar_painel(ui, e);
        }
    }
}

/// O campo "De onde saiu o dinheiro" do painel.
pub fn ao_mudar_lugar(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    let id = Id(ct.get_painel_id().to_string());
    let Some(c) = e.dados.contas.iter().find(|c| c.id == id && c.paga) else { return };
    let escolhido = usize::try_from(ct.get_painel_lugar())
        .ok()
        .and_then(|i| lugares(&e.dados, c.banco_id.as_ref(), false).into_iter().nth(i));
    let Some((nome, Some(novo))) = escolhido.filter(|x| x.1 != lugar(c.banco_id.as_ref(), &c.extras)) else {
        // "— escolha —" não apaga o que estava
        return mostrar_painel(ui, e);
    };
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id == id) else { return };
    guardar_lugar(&mut c.banco_id, &mut c.extras, &novo);
    servicos::avisar(ui, &format!("🏦 {}: {nome}", c.desc));
    gravar(ui, e);
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    use fc_core::dinheiro::Centavos;

    fn conta(id: &str, desc: &str, venc: &str, paga_em: Option<&str>) -> Conta {
        let mut c = Conta::nova(Id(id.into()), desc.into(), Centavos(100), d(venc));
        c.paga = true;
        c.paga_em = paga_em.map(d);
        c
    }

    #[test]
    fn data_do_pagamento() {
        let mut c = conta("1", "Luz", "2026-12-10", None);
        let hoje = d("2026-12-23");
        assert_eq!(mudar_data(&mut c, "09/12/2026", hoje), Ok(true));
        assert_eq!((c.paga_em, c.venc), (Some(d("2026-12-09")), d("2026-12-10")), "o vencimento não muda");
        assert_eq!(mudar_data(&mut c, "09/12/2026", hoje), Ok(false));
        assert!(mudar_data(&mut c, "24/12/2026", hoje).is_err() && mudar_data(&mut c, "31/02/2026", hoje).is_err());
        assert_eq!(c.paga_em, Some(d("2026-12-09")), "data errada não apaga a que havia");
        assert_eq!((mudar_data(&mut c, "", hoje), c.paga_em), (Ok(true), None));
    }
}
