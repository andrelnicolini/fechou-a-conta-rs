//! Tela "Contas pagas" (não existe no original): o que já foi pago, pelo dia do pagamento, que pode ser corrigido no
//! painel ao lado. Usa o global `Ct`, os filtros e as ações de `contas.rs`; aqui ficam a lista e a data.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, MESES_LONGOS, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::id::Id;
use slint::ComponentHandle;

use super::comum::{gravar, modelo, nome_banco, rotulo_cat};
use super::contas::{Filtros, combina, economia, ler_data, limite, mostrar_painel, passa};
use crate::estado::AppEstado;
use crate::{Ct, LinhaPaga, Principal, Resumo, servicos};

/// O dia que põe a conta num mês desta tela: o do pagamento ou, sem ele, o vencimento.
fn quando(c: &Conta) -> NaiveDate {
    c.paga_em.unwrap_or(c.venc)
}

/// Contas pagas no mês que passam nos filtros, da mais recente para a mais antiga; com busca, de todos os meses.
fn pagas<'a>(d: &'a Dados, f: &Filtros, mes: AnoMes, hoje: NaiveDate) -> Vec<&'a Conta> {
    let todos = !f.busca.trim().is_empty();
    let f = Filtros { situacao: super::contas::Situacao::Todas, ..f.clone() };
    let mut l: Vec<&Conta> = d
        .contas
        .iter()
        .filter(|c| c.paga && (todos || AnoMes::de(quando(c)) == mes) && combina(&f, c) && passa(d, &f, c, hoje))
        .collect();
    l.sort_by(|a, b| quando(b).cmp(&quando(a)).then_with(|| a.desc.to_lowercase().cmp(&b.desc.to_lowercase())));
    l
}

/// Troca o dia do pagamento (vazio = sem data); `false` se já era esse.
///
/// # Errors
/// Texto para mostrar quando a data não existe ou é depois de hoje.
fn mudar_data(c: &mut Conta, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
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
    let data = ler_data(texto).ok_or("Escreva a data do pagamento no formato dd/mm/aaaa.")?;
    if data > hoje { Err("A data do pagamento não pode ser depois de hoje.".into()) } else { Ok(data) }
}

pub fn ao_mudar_data(ui: &Principal, e: &mut AppEstado) {
    let ct = ui.global::<Ct>();
    let id = Id(ct.get_painel_id().to_string());
    let Some(c) = e.dados.contas.iter_mut().find(|c| c.id == id && c.paga) else { return };
    match mudar_data(c, &ct.get_painel_pago_em(), e.hoje) {
        Ok(false) => {}
        Ok(true) => {
            let dia = c.paga_em.map_or_else(|| "sem data".into(), |p| data_br(p, "%d/%m/%Y"));
            let mes = AnoMes::de(quando(c));
            let onde = if mes == e.mes {
                String::new()
            } else {
                format!(" · está em {} de {}", MESES_LONGOS[mes.mes as usize - 1], mes.ano)
            };
            servicos::avisar(ui, &format!("📅 {}: pago em {dia}{onde}", c.desc));
            gravar(ui, e);
        }
        Err(erro) => {
            servicos::avisar(ui, &format!("⚠️ {erro}"));
            mostrar_painel(ui, e);
        }
    }
}

/// Os cartões do topo, da lista mostrada.
fn cards(l: &[&Conta], busca: bool) -> Vec<Resumo> {
    let soma = |f: fn(&Conta) -> i64| Centavos(l.iter().map(|c| f(c)).sum()).to_string();
    let sem = l.iter().filter(|c| c.paga_em.is_none()).count();
    let r = |rotulo: &str, valor: String, detalhe: String, dinheiro, tom| Resumo {
        rotulo: rotulo.into(),
        valor: valor.into(),
        detalhe: detalhe.into(),
        dinheiro,
        tom,
    };
    let titulo = if busca { "Pago (na busca)" } else { "Pago no mês" };
    vec![
        r(titulo, soma(|c| c.valor.0), format!("{} conta(s)", l.len()), true, 1),
        r("💰 Economizei", soma(|c| economia(c).0), "em descontos".into(), true, 0),
        r("Sem a data do pagamento", sem.to_string(), "aparecem no mês do vencimento".into(), false, 0),
    ]
}

/// Redesenha a lista (chamado pelo `contas::mostrar_lista` quando esta é a tela aberta).
#[allow(clippy::many_single_char_names, reason = "os mesmos nomes curtos de contas::mostrar_lista")]
pub fn mostrar_lista(ui: &Principal, e: &AppEstado, f: &Filtros) {
    let d = &e.dados;
    let ct = ui.global::<Ct>();
    let busca = !f.busca.trim().is_empty();
    let l = pagas(d, f, e.mes, e.hoje);
    ct.set_cards(modelo(cards(&l, busca)));
    let n = match limite(d) {
        0 => l.len(),
        n => n.min(l.len()),
    };
    ct.set_mais(if n < l.len() { format!("Mostrar mais ({})", l.len() - n) } else { String::new() }.into());
    ct.set_pagas_n(i32::try_from(l.len()).unwrap_or(i32::MAX));
    ct.set_pagas_total(l.iter().map(|c| c.valor).sum::<Centavos>().to_string().into());
    ct.set_pagas(modelo(
        l[..n]
            .iter()
            .map(|c| {
                let (cat, cat_cor) = rotulo_cat(d, c.cat_id.as_ref());
                let eco = economia(c);
                LinhaPaga {
                    id: c.id.as_str().into(),
                    desc: c.desc.as_str().into(),
                    cat: cat.into(),
                    cat_cor,
                    banco: nome_banco(d, c.banco_id.as_ref()).into(),
                    venc: data_br(c.venc, "%d/%m/%Y").into(),
                    pago_em: c.paga_em.map_or_else(String::new, |p| data_br(p, "%d/%m/%Y")).into(),
                    valor: c.valor.to_string().into(),
                    economia: if eco.0 > 0 { format!("economizou {eco}") } else { String::new() }.into(),
                    editavel: c.cartao_id.is_none(),
                }
            })
            .collect(),
    ));
    let vazio = match (l.is_empty(), busca) {
        (false, _) => String::new(),
        (true, true) => "Nenhuma conta paga com essa busca.".into(),
        (true, false) => format!("Nenhuma conta paga em {}.", e.rotulo_mes()),
    };
    ct.set_vazio(vazio.into());
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn conta(id: &str, desc: &str, venc: &str, paga_em: Option<&str>) -> Conta {
        let mut c = Conta::nova(Id(id.into()), desc.into(), Centavos(100), d(venc));
        c.paga = true;
        c.paga_em = paga_em.map(d);
        c
    }

    #[test]
    fn mes_pelo_pagamento_e_busca_em_todos() {
        let mut aberta = conta("4", "Luz", "2026-12-20", None);
        aberta.paga = false;
        let dados = Dados {
            contas: vec![
                conta("1", "Luz", "2026-11-30", Some("2026-12-02")),
                conta("2", "Água", "2026-12-10", None),
                conta("3", "Luz", "2026-12-05", Some("2026-11-28")),
                aberta,
            ],
            ..Dados::default()
        };
        let ids = |f: &Filtros| -> Vec<String> {
            let dez = AnoMes::de(d("2026-12-01"));
            pagas(&dados, f, dez, d("2026-12-23")).iter().map(|c| c.id.0.clone()).collect()
        };
        assert_eq!(ids(&Filtros::default()), ["2", "1"], "sem data vale o vencimento; a paga em novembro não entra");
        assert_eq!(ids(&Filtros { busca: "luz".into(), ..Filtros::default() }), ["1", "3"], "todos os meses");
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
