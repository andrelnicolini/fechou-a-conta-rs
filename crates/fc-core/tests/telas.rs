//! Telas de análise (relatório, ano, projeção, comparar, fechamento, motivos) contra o texto do original nas 3 datas.

use std::fs;
use std::path::PathBuf;

use chrono::{Datelike, NaiveDate};
use fc_core::data::{MESES, MESES_LONGOS, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises::{gastos_por_loja, mes_de, to_fixed0};
use fc_core::regras::relatorios::{
    anual, comparar, fechamento, itens_comprados, lancamentos_mes, motivos, projecao, relatorio, variacao_pct,
};
use serde_json::Value;

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];

fn ler(rel: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden").join(rel);
    serde_json::from_str(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"))).expect("json")
}

fn n(s: &str) -> String {
    s.replace('\u{a0}', "")
}

fn tem(tela: &str, texto: &str, esperado: &str) {
    assert!(n(texto).contains(&n(esperado)), "{tela}: falta {esperado:?}");
}

/// `toLocaleString("pt-BR", { maximumFractionDigits: casas })`.
fn br(x: f64, casas: i32) -> String {
    let f = 10f64.powi(casas);
    let s = format!("{}", (x * f).round() / f);
    s.replace('.', ",")
}

fn mes_curto(m: fc_core::data::AnoMes) -> String {
    let d = m.primeiro_dia();
    format!("{}/{:02}", MESES[d.month0() as usize], d.year() % 100)
}

fn mais(v: Centavos) -> String {
    if v.0 > 0 { format!("+{v}") } else { v.to_string() }
}

#[test]
#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // uma comparação por tela, na ordem do golden
fn telas_iguais_ao_original() {
    for data in DATAS {
        let d: Dados = fc_legacy::formato::dados_de_legado(ler(&format!("demo/{data}/backup.json"))).expect("demo");
        let txt = |t: &str| ler(&format!("telas/{data}/{t}.json"))["texto"].as_str().expect("texto").to_owned();
        let hoje: NaiveDate = data.parse().expect("data");
        let m = mes_de(&d.cfg, hoje);

        // relatório do mês
        let t = txt("relatorio");
        let r = relatorio(&d, m);
        tem("relatorio", &t, &format!("ENTRADAS PREVISTAS\n{}\nRecebido: {}", r.entradas, r.recebido));
        tem("relatorio", &t, &format!("SAÍDAS PREVISTAS\n{}\nPago: {}", r.saidas, r.pago));
        tem("relatorio", &t, &format!("RESULTADO PREVISTO\n{}", r.entradas - r.saidas));
        tem("relatorio", &t, &format!("RESULTADO REALIZADO\n{}", r.recebido - r.pago));
        tem("relatorio", &t, &format!("DESCONTOS\n{}\n{} conta(s) com desconto", r.economia, r.com_desconto));
        for g in &r.por_fonte {
            tem("relatorio", &t, &format!("{} {} {}\n", g.nome, g.previsto, g.realizado));
        }
        tem("relatorio", &t, &format!("Total {} {}\n", r.entradas, r.recebido));
        for (g, p) in &r.por_categoria {
            tem("relatorio", &t, &format!("\n{} {} {} {}%\n", g.nome, g.previsto, g.realizado, br(*p, 1)));
        }
        let lanc = lancamentos_mes(&d, m, hoje);
        let linhas_lanc = t
            .lines()
            .filter(|l| l.get(10..).is_some_and(|x| x.starts_with(" Saída ") || x.starts_with(" Entrada ")))
            .count();
        assert_eq!(lanc.len(), linhas_lanc, "{data}: quantidade de lançamentos");
        for l in lanc {
            tem(
                "relatorio",
                &t,
                &format!("{} {} {} {} {} {}", data_br(l.data, "num"), l.tipo, l.desc, l.grupo, l.banco, l.valor),
            );
        }
        for (loja, v, q) in gastos_por_loja(&d, &m.to_string()) {
            tem("relatorio", &t, &format!("\n{loja} {q} {v}\n"));
        }
        for i in itens_comprados(&d, &m.to_string()).iter().take(40) {
            tem("relatorio", &t, &format!("\n{} {} {} {}", i.desc, i.lojas, br(i.qtd, 3), i.valor));
        }

        // ano
        let t = txt("anual");
        let a = anual(&d, hoje.year());
        tem(
            "anual",
            &t,
            &format!(
                "ENTRADAS NO ANO\n{}\nSAÍDAS NO ANO\n{}\nRESULTADO DO ANO\n{}",
                a.entradas,
                a.saidas,
                a.entradas - a.saidas
            ),
        );
        tem(
            "anual",
            &t,
            &format!("MÉDIA DE SAÍDAS POR MÊS\n{}\n{} mês(es) com movimento", a.media_saidas, a.com_movimento),
        );
        for (i, x) in a.meses.iter().enumerate() {
            let etq = if a.melhor == Some(i) {
                "🏆 melhor mês"
            } else if a.pior == Some(i) && a.pior != a.melhor {
                "pior mês"
            } else {
                ""
            };
            let linha = format!(
                "\n{}{etq} {} {} {} {}\n",
                MESES_LONGOS[i],
                x.entradas,
                x.saidas,
                x.entradas - x.saidas,
                x.acumulado
            );
            tem("anual", &t, &linha);
        }
        for (k, por_mes, tot) in &a.categorias {
            let cols: Vec<String> = por_mes.iter().map(|v| if v.0 == 0 { "—".into() } else { v.to_string() }).collect();
            tem("anual", &t, &format!("\n{k} {} {tot}", cols.join(" ")));
        }
        for g in &a.fontes {
            tem("anual", &t, &format!("{} {} recebido {}", g.nome, g.previsto, g.realizado));
        }
        for (loja, v, q) in &a.lojas {
            tem("anual", &t, &format!("{loja} {q} compra(s) {v}"));
        }

        // projeção
        let t = txt("projecao");
        let (bancos, linhas, maiores) = projecao(&d, hoje);
        tem("projecao", &t, &format!("SALDO NOS BANCOS HOJE\n{bancos}"));
        for l in &linhas {
            let nome = {
                let p = l.mes.primeiro_dia();
                format!("{}/{:02}", MESES_LONGOS[p.month0() as usize], p.year() % 100)
            };
            tem(
                "projecao",
                &t,
                &format!("SOBRA / FALTA EM {}\n{}\nsaldo estimado: {}", nome.to_uppercase(), l.sobra, l.saldo),
            );
            let est = if l.estimada { " *" } else { "" };
            tem(
                "projecao",
                &t,
                &format!(
                    "\n{nome} {}{est} {} {} {} {} {} {}",
                    l.entradas, l.fixas, l.parcelas, l.outras, l.saidas, l.sobra, l.saldo
                ),
            );
        }
        for x in &maiores {
            let p = x.mes.primeiro_dia();
            let nome = format!("{}/{:02}", MESES_LONGOS[p.month0() as usize], p.year() % 100);
            tem("projecao", &t, &format!("\n{nome} {} {} {}", x.desc, x.tipo, x.valor));
        }

        // comparar: mês anterior × atual
        let t = txt("comparar");
        let (cats, lojas) = comparar(&d, m.somar(-1), m);
        tem("comparar", &t, &format!("{} → {}", mes_curto(m.somar(-1)), mes_curto(m)));
        for (k, a, b) in cats.iter().chain(&lojas) {
            let var = variacao_pct(*a, *b).map_or_else(
                || if b.0 != 0 { "novo".into() } else { "—".into() },
                |p| {
                    let seta = match b.cmp(a) {
                        std::cmp::Ordering::Greater => "▲ ",
                        std::cmp::Ordering::Less => "▼ ",
                        std::cmp::Ordering::Equal => " ",
                    };
                    format!("{seta}{}%", to_fixed0(p))
                },
            );
            tem("comparar", &t, &format!("\n{k} {a} {b} {} {}", mais(*b - *a), var.trim_start()));
        }

        // fechamento
        let t = txt("fechamento");
        let f = fechamento(&d, m);
        tem("fechamento", &t, &format!("{} de 6 passos em dia", f.passos_ok()));
        if !f.falta_saldo.is_empty() {
            let mut nomes = f.falta_saldo.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
            if f.falta_saldo.len() > 4 {
                nomes.push('…');
            }
            tem("fechamento", &t, &format!("Falta o saldo final de {}: {nomes}", f.falta_saldo.len()));
        }
        if f.extrato_sem_par > 0 {
            tem("fechamento", &t, &format!("{} lançamento(s) do extrato sem par.", f.extrato_sem_par));
        }
        if f.contas_abertas > 0 {
            tem("fechamento", &t, &format!("{} conta(s) em aberto: {}", f.contas_abertas, f.valor_aberto));
        }
        if f.nao_recebidas > 0 {
            tem(
                "fechamento",
                &t,
                &format!(
                    "{} entrada(s) ainda não marcada(s) como recebida(s): {}",
                    f.nao_recebidas, f.valor_nao_recebido
                ),
            );
        }
        if f.estourados.is_empty() {
            tem("fechamento", &t, "Nenhum orçamento estourado.");
        }

        // motivos: a lista mostra a contagem de cada um (os nomes ficam dentro de campos de texto)
        let t = txt("motivos");
        assert_eq!(t.matches(" 🗑").count(), motivos(&d).len(), "{data} motivos");
        for (_, q) in motivos(&d) {
            tem("motivos", &t, &format!(" {q} 🗑"));
        }
    }
}
