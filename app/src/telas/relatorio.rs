//! Tela "Relatório do mês" (`renderRelatorio`): cartões, entradas por fonte, saídas por categoria (com a rosca),
//! todos os lançamentos do mês, lojas e itens das notas; PDF caprichado e planilha CSV.

use std::path::PathBuf;

use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_core::regras::lancamentos::{StatusConta, StatusReceb};
use fc_core::regras::relatorios::{Situacao, itens_comprados, lancamentos_mes};
use slint::{ComponentHandle, SharedString};

use super::comum::modelo;
use super::detalhe::{chave, com_chave};
use crate::estado::{AppEstado, Estado};
use crate::{LinhaRl, Pn, Principal, Resumo, Rl, arquivos, servicos};

/// Quantos itens das notas a tabela mostra (`it.slice(0, 40)`).
const MAX_ITENS: usize = 40;

fn linha(c: impl IntoIterator<Item = String>, neg: bool, total: bool, tom: i32) -> LinhaRl {
    LinhaRl { c: modelo(c.into_iter().map(SharedString::from).collect()), neg, total, tom, ..LinhaRl::default() }
}

/// `(p / sai * 100).toLocaleString("pt-BR", { maximumFractionDigits: 1 })`
fn pct(p: Centavos, total: Centavos) -> String {
    if total.0 == 0 {
        return "0%".into();
    }
    #[allow(clippy::cast_precision_loss, reason = "centavos de um mês cabem num f64")]
    let v = (p.0 as f64 / total.0 as f64 * 1000.0).round() / 10.0;
    format!("{v}%").replace('.', ",")
}

fn sit_txt(s: Situacao) -> (String, i32) {
    match s {
        Situacao::Conta(s) => (format!("{} {}", s.icone(), s.rotulo()), if s == StatusConta::Vencida { -1 } else { 0 }),
        Situacao::Receb(s) => {
            (format!("{} {}", s.icone(), s.rotulo()), if s == StatusReceb::Atrasado { -1 } else { 0 })
        }
    }
}

/// Os cinco cartões do topo.
pub fn cartoes(d: &Dados, m: AnoMes) -> Vec<Resumo> {
    let r = an::resumo_mes(d, m);
    let comdesc =
        an::contas_do_mes(d, m).iter().filter(|c| c.paga && c.valor_original.is_some_and(|o| o > c.valor)).count();
    let card = |rotulo: &str, valor: Centavos, detalhe: String, tipo: &str| Resumo {
        abre: chave(tipo, m, ""),
        rotulo: rotulo.into(),
        valor: valor.to_string().into(),
        detalhe: detalhe.into(),
        dinheiro: true,
        ..Resumo::default()
    };
    vec![
        Resumo { tom: 1, ..card("Entradas previstas", r.entradas, format!("Recebido: {}", r.recebido), "entradas") },
        Resumo { tom: 2, ..card("Saídas previstas", r.saidas, format!("Pago: {}", r.pago), "saidas") },
        card("Resultado previsto", r.entradas - r.saidas, "se tudo for pago e recebido".into(), "mes"),
        card("Resultado realizado", r.recebido - r.pago, "o que de fato entrou e saiu".into(), "realizado"),
        card("💰 Economizei com descontos", r.economia, format!("{comdesc} conta(s) com desconto"), "economia"),
    ]
}

/// Tabelas: entradas por fonte, saídas por categoria, lançamentos, lojas e itens.
pub fn tabelas(d: &Dados, m: AnoMes, hoje: chrono::NaiveDate) -> [Vec<LinhaRl>; 5] {
    let r = an::resumo_mes(d, m);
    let mut ent: Vec<LinhaRl> = an::entradas_por_fonte(d, m)
        .into_iter()
        .map(|g| {
            let l = linha([g.nome.clone(), g.previsto.to_string(), g.realizado.to_string()], false, false, 0);
            com_chave(l, "fonte", m, &g.nome)
        })
        .collect();
    if !ent.is_empty() {
        ent.push(linha(["Total".into(), r.entradas.to_string(), r.recebido.to_string()], false, true, 0));
    }
    let mut sai: Vec<LinhaRl> = an::saidas_por_categoria(d, m)
        .into_iter()
        .map(|g| {
            let p = pct(g.previsto, r.saidas);
            let l = linha([g.nome.clone(), g.previsto.to_string(), g.realizado.to_string(), p], false, false, 0);
            com_chave(l, "cat", m, &g.nome)
        })
        .collect();
    if !sai.is_empty() {
        sai.push(linha(["Total".into(), r.saidas.to_string(), r.pago.to_string(), "100%".into()], false, true, 0));
    }
    let lanc = lancamentos_mes(d, m, hoje)
        .into_iter()
        .map(|x| {
            let (sit, tom) = sit_txt(x.sit);
            let neg = x.valor.0 < 0;
            linha([data_br(x.data), x.tipo.into(), x.desc, x.grupo, x.banco, x.valor.to_string(), sit], neg, false, tom)
        })
        .collect();
    let lojas = an::gastos_por_loja(d, &m.to_string())
        .into_iter()
        .map(|(loja, v, n)| {
            com_chave(linha([loja.clone(), n.to_string(), v.to_string()], false, false, 0), "loja", m, &loja)
        })
        .collect();
    let itens = itens_comprados(d, &m.to_string())
        .into_iter()
        .take(MAX_ITENS)
        .map(|x| linha([x.desc, x.lojas, qtd(x.qtd), x.valor.to_string()], false, false, 0))
        .collect();
    [ent, sai, lanc, lojas, itens]
}

/// `qtd.toLocaleString("pt-BR")`: até 3 casas, vírgula, sem zeros sobrando.
fn qtd(q: f64) -> String {
    let s = format!("{q:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, m) = (&e.dados, e.mes);
    let rl = ui.global::<Rl>();
    rl.set_cards(modelo(cartoes(d, m)));
    let [ent, sai, lanc, lojas, itens] = tabelas(d, m, e.hoje);
    rl.set_entradas(modelo(ent));
    rl.set_saidas(modelo(sai));
    rl.set_lancamentos(modelo(lanc));
    rl.set_lojas(modelo(lojas));
    rl.set_itens(modelo(itens));
    super::painel::mostrar_graficos(&ui.global::<Pn>(), d, m);
}

/// O tipo de arquivo das planilhas: o nome na janela e a terminação.
pub const PLANILHA: (&str, &str) = ("Planilha (CSV)", "csv");

/// Pergunta onde salvar (começando em Documentos) e roda `depois` com o caminho, se a pessoa não desistir.
fn onde_salvar(ui: &Principal, nome: &str, tipo: (&str, &str), depois: impl FnOnce(&Principal, PathBuf) + 'static) {
    // só em testes (build de depuração): FC_SALVAR é a pasta onde gravar sem perguntar
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_SALVAR").ok()).flatten();
    if let Some(p) = teste {
        return depois(ui, PathBuf::from(p).join(nome));
    }
    let mut janela = arquivos::janela(ui, "SALVAR").set_file_name(nome).add_filter(tipo.0, &[tipo.1]);
    if let Some(docs) = directories::UserDirs::new().and_then(|u| u.document_dir().map(PathBuf::from)) {
        janela = janela.set_directory(docs);
    }
    arquivos::escolher(ui, janela.save_file(), |ui, f| depois(ui, arquivos::caminho(&f)));
}

/// Pergunta onde salvar, grava e roda `pronto`.
pub fn salvar_como(
    ui: &Principal,
    nome: &str,
    tipo: (&str, &str),
    bytes: Vec<u8>,
    pronto: impl FnOnce(&Principal) + 'static,
) {
    onde_salvar(ui, nome, tipo, |ui, caminho| match std::fs::write(&caminho, bytes) {
        Ok(()) => pronto(ui),
        Err(erro) => servicos::avisar(ui, &format!("⚠️ Não consegui salvar o arquivo: {erro}")),
    });
}

/// Pergunta onde salvar o PDF e só então monta, grava e abre, tudo fora da thread da interface.
pub fn salvar_pdf(
    ui: &Principal,
    nome: &str,
    montar: impl FnOnce() -> Result<Vec<u8>, fc_report::pdf::ErroPdf> + Send + 'static,
) {
    onde_salvar(ui, nome, ("PDF", "pdf"), |ui, caminho| {
        servicos::avisar(ui, "⏳ Montando o PDF…");
        let fraca = ui.as_weak();
        crate::trabalho::em_segundo_plano(
            move || {
                std::fs::write(&caminho, montar()?)?;
                if std::env::var_os("FC_SALVAR").is_none() {
                    let _ = open::that_detached(&caminho);
                }
                Ok::<_, fc_report::pdf::ErroPdf>(())
            },
            move |r| {
                let Some(ui) = fraca.upgrade() else { return };
                match r {
                    Ok(()) => servicos::avisar(&ui, "📄 PDF salvo"),
                    Err(erro) => servicos::avisar(&ui, &format!("⚠️ Não consegui gerar o PDF: {erro}")),
                }
            },
        );
    });
}

fn pdf(ui: &Principal, estado: &Estado) {
    let e = estado.borrow();
    let (d, m, hoje) = (e.dados.clone(), e.mes, e.hoje);
    salvar_pdf(ui, &format!("relatorio-{m}.pdf"), move || {
        fc_report::pdf::relatorio_mes(&d, m, hoje, chrono::Local::now().date_naive(), &super::comum::selo_pdf)
    });
}

fn csv(ui: &Principal, estado: &Estado) {
    let e = estado.borrow();
    let txt = fc_report::csv::relatorio_mes(&e.dados, e.mes, e.hoje);
    salvar_como(ui, &format!("relatorio-{}.csv", e.mes), PLANILHA, txt.into_bytes(), |ui| {
        servicos::avisar(ui, "💾 Planilha salva");
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let rl = ui.global::<Rl>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rl.on_pdf(move || {
        if let Some(ui) = fraca.upgrade() {
            let e = est.clone();
            super::protegido::para_pdf(&ui, &est, move |ui| pdf(ui, &e));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rl.on_csv(move || {
        if let Some(ui) = fraca.upgrade() {
            csv(&ui, &est);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcentagem_e_quantidade_como_no_original() {
        assert_eq!(pct(Centavos(1), Centavos(3)), "33,3%");
        assert_eq!(pct(Centavos(50), Centavos(100)), "50%");
        assert_eq!(pct(Centavos(5), Centavos(0)), "0%");
        assert_eq!(qtd(2.0), "2");
        assert_eq!(qtd(0.355), "0,355");
        assert_eq!(qtd(1.5), "1,5");
    }

    #[test]
    fn tabelas_do_exemplo_tem_total() {
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let d = crate::acesso::dados_demo(hoje);
        let m = AnoMes::de(hoje);
        let [ent, sai, lanc, ..] = tabelas(&d, m, hoje);
        assert!(ent.last().is_some_and(|l| l.total) && sai.last().is_some_and(|l| l.total));
        assert_ne!(lanc.len(), 0);
        assert_eq!(cartoes(&d, m).len(), 5);
    }
}
