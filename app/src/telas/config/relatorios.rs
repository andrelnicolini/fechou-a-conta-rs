//! Configurações › Relatórios e planilhas: o que vai no PDF (`cfg.pdfOcultos`), a pasta do relatório automático
//! (`cfg.pastaRel`) e o "Exportar para Excel" (as planilhas CSV de `fc_report::csv`). E o próprio relatório
//! automático (`relatorioAutomatico`): ao entrar num mês novo, salva o PDF do mês que passou.

use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES_LONGOS, data_br};
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_report::pdf::PARTES_PDF;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::telas::contas::ler_data;
use crate::telas::relatorio::{PLANILHA, salvar_como};
use crate::{CfRel, ColunaVis, Principal, arquivos, servicos};

fn texto<'a>(d: &'a Dados, k: &str) -> &'a str {
    d.cfg.extras.get(k).and_then(Value::as_str).unwrap_or("")
}

fn pasta_padrao() -> PathBuf {
    if let Some(p) = std::env::var_os("FC_DADOS") {
        return PathBuf::from(p).join("relatorios");
    }
    directories::UserDirs::new()
        .and_then(|u| u.document_dir().map(|d| d.join("Fechou a Conta").join("Relatorios")))
        .unwrap_or_else(|| crate::acesso::raiz().with_file_name("Relatorios"))
}

fn pasta(d: &Dados) -> PathBuf {
    Some(texto(d, "pastaRel")).filter(|s| !s.is_empty()).map_or_else(pasta_padrao, PathBuf::from)
}

fn oculto(d: &Dados, k: &str) -> bool {
    d.cfg.extras.get("pdfOcultos").and_then(Value::as_array).is_some_and(|l| l.iter().any(|x| x == k))
}

fn mudar_parte(d: &mut Dados, k: &str, ver: bool) {
    let mut l: Vec<Value> = d
        .cfg
        .extras
        .get("pdfOcultos")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|x| *x != k)
        .cloned()
        .collect();
    if !ver {
        l.push(k.into());
    }
    d.cfg.extras.insert("pdfOcultos".into(), Value::Array(l));
}

/// O mês que o relatório automático salvaria hoje, se ainda não salvou: o anterior, com algo lançado.
fn mes_do_automatico(d: &Dados, hoje: NaiveDate) -> Option<AnoMes> {
    let m = AnoMes::de(hoje).somar(-1);
    let ligado = d.cfg.extras.get("relAuto").and_then(Value::as_bool).unwrap_or(false);
    let feito = texto(d, "relAutoFeito") == m.to_string();
    let tem = !an::contas_do_mes(d, m).is_empty() || !an::receb_do_mes(d, m).is_empty();
    (ligado && !feito && tem).then_some(m)
}

/// `relatorioAutomatico`, ao entrar no app (nunca nos dados de exemplo).
pub fn automatico(ui: &Principal, e: &mut AppEstado) {
    if e.demo || e.sessao.is_none() {
        return;
    }
    let Some(m) = mes_do_automatico(&e.dados, e.hoje) else { return };
    let destino = pasta(&e.dados);
    let agora = chrono::Local::now().date_naive();
    let feito = fc_report::pdf::relatorio_mes(&e.dados, m, e.hoje, agora, &crate::telas::comum::selo_pdf)
        .map_err(|erro| erro.to_string())
        .and_then(|bytes| {
            std::fs::create_dir_all(&destino)
                .and_then(|()| std::fs::write(destino.join(format!("relatorio-{m}.pdf")), bytes))
                .map_err(|erro| erro.to_string())
        });
    match feito {
        Ok(()) => {
            e.dados.cfg.extras.insert("relAutoFeito".into(), m.to_string().into());
            gravar(ui, e);
            let nome = MESES_LONGOS[m.mes as usize - 1];
            let fraca = ui.as_weak();
            servicos::avisar_com(ui, &format!("📄 Relatório de {nome} salvo"), "Abrir pasta", move || {
                if let Some(ui) = fraca.upgrade() {
                    arquivos::abrir(&ui, destino);
                }
            });
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ Relatório automático: {erro}")),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfRel>();
    c.set_partes(modelo(
        PARTES_PDF.iter().map(|(k, rot)| ColunaVis { rotulo: (*rot).into(), ver: !oculto(d, k) }).collect(),
    ));
    let p = texto(d, "pastaRel");
    c.set_info_pasta(
        if p.is_empty() { format!("Pasta padrão: {}", pasta_padrao().display()) } else { format!("Pasta: {p}") }.into(),
    );
    if c.get_de().is_empty() {
        let inicio = NaiveDate::from_ymd_opt(e.hoje.year(), 1, 1).unwrap_or(e.hoje);
        c.set_de(data_br(inicio).into());
        c.set_ate(data_br(e.hoje).into());
    }
}

fn escolher_pasta(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_SALVAR é a pasta escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SALVAR").ok()).flatten();
    if let Some(p) = teste {
        return usar_pasta(ui, est, Path::new(&p));
    }
    let atual = pasta(&est.borrow().dados);
    let janela = arquivos::janela(ui, "PASTA DO RELATÓRIO AUTOMÁTICO").set_directory(&atual).pick_folder();
    let est = est.clone();
    arquivos::escolher(ui, janela, move |ui, p| usar_pasta(ui, &est, p.path()));
}

fn usar_pasta(ui: &Principal, est: &Estado, p: &Path) {
    let mut e = est.borrow_mut();
    e.dados.cfg.extras.insert("pastaRel".into(), p.display().to_string().into());
    gravar(ui, &mut e);
    servicos::avisar(ui, "📁 Pasta escolhida");
}

fn exportar(ui: &Principal, est: &Estado, notas: bool) {
    let c = ui.global::<CfRel>();
    let (Some(de), Some(ate)) = (ler_data(&c.get_de()), ler_data(&c.get_ate())) else {
        servicos::avisar(ui, "⚠️ Escreva as datas como dd/mm/aaaa.");
        return;
    };
    if de > ate {
        servicos::avisar(ui, "⚠️ A data inicial é depois da final.");
        return;
    }
    let (txt, nome, vazio) = {
        let e = est.borrow();
        if notas {
            (fc_report::csv::notas_e_itens(&e.dados, de, ate), "notas-e-itens", "Nenhuma nota nesse período.")
        } else {
            (fc_report::csv::lancamentos(&e.dados, de, ate, e.hoje), "minhas-contas", "Nada lançado nesse período.")
        }
    };
    let Some(txt) = txt else {
        servicos::avisar(ui, &format!("⚠️ {vazio}"));
        return;
    };
    let arquivo = format!("{nome}_{de}_a_{ate}.csv");
    salvar_como(ui, &arquivo, PLANILHA, txt.into_bytes(), |ui| servicos::avisar(ui, "📊 Planilha salva"));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfRel>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_parte(move |i, ver| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some((k, _)) = usize::try_from(i).ok().and_then(|i| PARTES_PDF.get(i)) else { return };
        let mut e = est.borrow_mut();
        mudar_parte(&mut e.dados, k, ver);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "✅ Salvo");
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_escolher_pasta(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_pasta(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_exportar(move |notas| {
        if let Some(ui) = fraca.upgrade() {
            exportar(&ui, &est, notas);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;
    use fc_core::dinheiro::Centavos;
    use fc_core::entidades::Conta;
    use fc_core::id::Id;

    #[test]
    fn partes_do_pdf_e_quando_salvar_o_automatico() {
        let mut d = dados_novos();
        mudar_parte(&mut d, "lojas", false);
        assert!(oculto(&d, "lojas") && !oculto(&d, "cats"));
        mudar_parte(&mut d, "lojas", true);
        assert!(!oculto(&d, "lojas"));

        let hoje = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let nov = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        d.contas.push(Conta::nova(Id("c".into()), "Luz".into(), Centavos(100), nov));
        assert_eq!(mes_do_automatico(&d, hoje), None, "desligado");
        d.cfg.extras.insert("relAuto".into(), true.into());
        assert_eq!(mes_do_automatico(&d, hoje), Some(AnoMes::new(2026, 12)));
        d.cfg.extras.insert("relAutoFeito".into(), "2026-12".into());
        assert_eq!(mes_do_automatico(&d, hoje), None, "já salvou");
        d.cfg.extras.remove("relAutoFeito");
        d.contas.clear();
        assert_eq!(mes_do_automatico(&d, hoje), None, "mês vazio");
    }
}
