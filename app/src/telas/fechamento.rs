//! Tela "Fechamento do mês" (`renderFechamento`): os 6 passos de `fc_core::relatorios::fechamento`, os atalhos
//! para cada tela, "Marcar como fechado" (`cfg.fechados[mês]`) e o PDF do fechamento.

use fc_core::data::{AnoMes, MESES_LONGOS, data_br};
use fc_core::regras::relatorios::{Fechamento, fechamento};
use serde_json::{Map, Value};
use slint::{ComponentHandle, SharedString};

use super::comum::{gravar, modelo};
use crate::estado::{AppEstado, Estado};
use crate::{BotaoFech, Ct, Fc, PassoFech, Principal, servicos};

fn b(rot: &str, acao: &str) -> BotaoFech {
    BotaoFech { rot: rot.into(), acao: acao.into(), primario: false }
}

fn passos(f: &Fechamento) -> Vec<PassoFech> {
    let p = |feito: bool, tit: &str, det: String, botoes: Vec<BotaoFech>| PassoFech {
        feito,
        tit: tit.into(),
        det: det.into(),
        botoes: modelo(botoes),
    };
    let falta = &f.falta_saldo;
    let mais = if falta.len() > 4 { "…" } else { "" };
    let fechado_em = f.fechado.as_deref().and_then(|d| d.parse().ok()).map(|d| data_br(d, "%d/%m/%Y"));
    vec![
        p(
            falta.is_empty(),
            "📒 Saldos do 1º e do último dia",
            if falta.is_empty() {
                "Todos os saldos digitados.".into()
            } else {
                format!("Falta o saldo final de {}: {}{mais}", falta.len(), falta[..falta.len().min(4)].join(", "))
            },
            vec![b("Digitar saldos", "ir:saldos")],
        ),
        p(
            f.extrato_sem_par == 0,
            "🔗 Conciliação com o extrato",
            if f.extrato_sem_par > 0 {
                format!("{} lançamento(s) do extrato sem par.", f.extrato_sem_par)
            } else if f.extrato_no_mes {
                "Extrato do mês todo conciliado.".into()
            } else {
                "Nenhum extrato importado neste mês (opcional).".into()
            },
            vec![b("Conciliar", "ir:extrato")],
        ),
        p(
            f.contas_abertas == 0,
            "🧾 Contas do mês pagas",
            if f.contas_abertas > 0 {
                format!("{} conta(s) em aberto: {}", f.contas_abertas, f.valor_aberto)
            } else {
                "Todas pagas.".into()
            },
            vec![b("Ver em aberto", "abertas")],
        ),
        p(
            f.nao_recebidas == 0,
            "📥 Entradas recebidas",
            if f.nao_recebidas > 0 {
                format!(
                    "{} entrada(s) ainda não marcada(s) como recebida(s): {}",
                    f.nao_recebidas, f.valor_nao_recebido
                )
            } else {
                "Tudo recebido.".into()
            },
            vec![b("Ver entradas", "ir:receb")],
        ),
        p(
            f.estourados.is_empty(),
            "🎯 Orçamentos",
            if f.estourados.is_empty() {
                "Nenhum orçamento estourado.".into()
            } else {
                let l: Vec<String> = f.estourados.iter().map(|(n, pct)| format!("{n} ({pct:.0}%)")).collect();
                format!("Estourou: {}", l.join(", "))
            },
            vec![b("Ver orçamentos", "ir:categorias")],
        ),
        p(
            f.fechado.is_some(),
            "📑 Relatório e fechamento",
            fechado_em.map_or_else(
                || "Confira o relatório, gere o PDF e marque o mês como fechado.".into(),
                |d| format!("Mês fechado em {d}."),
            ),
            vec![
                b("Abrir relatório", "ir:relatorio"),
                b("📄 PDF do fechamento", "pdf"),
                if f.fechado.is_some() {
                    b("↩️ Reabrir", "reabrir")
                } else {
                    BotaoFech { primario: true, ..b("✅ Marcar como fechado", "fechar") }
                },
            ],
        ),
    ]
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let f = fechamento(&e.dados, e.mes);
    let fc = ui.global::<Fc>();
    fc.set_titulo(format!("Fechamento de {} de {}", MESES_LONGOS[e.mes.mes as usize - 1], e.mes.ano).into());
    fc.set_ok(i32::try_from(f.passos_ok()).unwrap_or(0));
    fc.set_fechado(f.fechado.is_some());
    fc.set_passos(modelo(passos(&f)));
}

/// `fecharMes` / `reabrirMes`.
fn marcar(e: &mut AppEstado, m: AnoMes, fechar: bool) {
    let hoje = e.hoje.format("%Y-%m-%d").to_string();
    let f = e.dados.cfg.extras.entry("fechados").or_insert_with(|| Value::Object(Map::new()));
    if let Some(o) = f.as_object_mut() {
        if fechar {
            o.insert(m.to_string(), hoje.into());
        } else {
            o.remove(&m.to_string());
        }
    }
}

fn pdf(ui: &Principal, est: &Estado) {
    let (res, m) = {
        let e = est.borrow();
        (fc_report::pdf::fechamento(&e.dados, e.mes, chrono::Local::now().date_naive()), e.mes)
    };
    match res {
        Ok(bytes) => {
            if let Some(caminho) =
                super::relatorio::salvar_como(ui, &format!("fechamento-{m}.pdf"), "PDF", "pdf", &bytes)
            {
                servicos::avisar(ui, "📄 PDF salvo");
                if std::env::var_os("FC_SALVAR").is_none() {
                    let _ = open::that_detached(&caminho);
                }
            }
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ Não consegui gerar o PDF: {erro}")),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Fc>().on_acao(move |acao| {
        let Some(ui) = fraca.upgrade() else { return };
        match acao.as_str() {
            "abertas" => {
                // `verAbertas`: a lista de contas filtrada nas em aberto, de todas as categorias
                let ct = ui.global::<Ct>();
                ct.set_f_status(1);
                ct.set_f_cat(0);
                ui.invoke_ir_para("contas".into(), "con".into());
            }
            "pdf" => pdf(&ui, &est),
            "fechar" | "reabrir" => {
                let fechar = acao == "fechar";
                let mut e = est.borrow_mut();
                let m = e.mes;
                marcar(&mut e, m, fechar);
                gravar(&ui, &mut e);
                if fechar {
                    servicos::avisar(&ui, &format!("✅ {} fechado", MESES_LONGOS[m.mes as usize - 1]));
                }
            }
            outra => {
                if let Some(tela) = outra.strip_prefix("ir:") {
                    ui.invoke_ir_para(tela.into(), SharedString::new());
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marcar_e_reabrir_o_mes() {
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut e = AppEstado::novo(crate::acesso::dados_demo(hoje), hoje);
        let m = AnoMes::de(hoje);
        assert!(fechamento(&e.dados, m).fechado.is_none());
        marcar(&mut e, m, true);
        let f = fechamento(&e.dados, m);
        assert_eq!(f.fechado.as_deref(), Some("2026-12-22"));
        let l = passos(&f);
        assert_eq!(l.len(), 6);
        assert!(l[5].feito && l[5].det.contains("22/12/2026"));
        marcar(&mut e, m, false);
        assert!(fechamento(&e.dados, m).fechado.is_none());
    }
}
