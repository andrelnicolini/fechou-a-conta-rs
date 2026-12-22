//! Números de cada bloco do dashboard contra o texto renderizado pelo original (goldens das 3 datas).
//! O texto do golden tem formatação de tela; aqui se confere que cada número calculado aparece nele.

use std::fs;
use std::path::PathBuf;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::entidades::Dados;
use fc_core::regras::analises::{
    cada_100, entradas_por_fonte, fluxo_diario, gastos_por_loja, indicadores, maiores_do_mes, mes_de, proximos,
    resumo_mes, saidas_por_categoria, to_fixed0,
};
use serde_json::Value;

const DATAS: [&str; 3] = ["2026-12-15", "2026-12-31", "2027-01-01"];
const MESES: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/golden")
}

fn ler(rel: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(raiz().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))).expect("json")
}

/// Sem o espaço inseparável: o original às vezes escreve "R$11.000,00" (valor grande do card) e às vezes "R$ 11.000,00".
fn n(s: &str) -> String {
    s.replace('\u{a0}', "")
}

fn tem(bloco: &str, texto: &str, esperado: &str) {
    assert!(n(texto).contains(&n(esperado)), "bloco {bloco}: falta {esperado:?} em {texto:?}");
}

fn seta(v: f64, pontos: bool, mes: &str) -> String {
    if v.abs() < 0.5 {
        return format!("= igual a {mes}");
    }
    let num = v.abs().round();
    let un = if pontos { if (num - 1.0).abs() < f64::EPSILON { " ponto" } else { " pontos" } } else { "%" };
    format!("{} {num}{un} vs {mes}", if v > 0.0 { "▲" } else { "▼" })
}

#[test]
fn painel_igual_ao_original() {
    for data in DATAS {
        let d: Dados = fc_legacy::formato::dados_de_legado(ler(&format!("demo/{data}/backup.json"))).expect("demo");
        let g = ler(&format!("telas/{data}/painel.json"));
        let bloco = |k: &str| g[k].as_str().unwrap_or_else(|| panic!("{data}: bloco {k}")).to_owned();
        let hoje: NaiveDate = data.parse().expect("data");
        let m = mes_de(&d.cfg, hoje);

        let r = resumo_mes(&d, m);
        let and = bloco("andamento");
        tem(
            "andamento",
            &and,
            &format!("Contas pagas: {} de {} ({}%)", r.contas_pagas, r.contas, to_fixed0(r.pct_pago)),
        );
        tem(
            "andamento",
            &and,
            &format!(
                "Entradas recebidas: {} de {} ({}%)",
                r.entradas_recebidas,
                r.entradas_n,
                to_fixed0(r.pct_recebido)
            ),
        );
        tem(
            "andamento",
            &and,
            &format!("Falta pagar {} · falta receber {}", r.saidas - r.pago, r.entradas - r.recebido),
        );
        let cards = bloco("cards");
        tem("cards", &cards, &format!("{}\n{} de {} já pago", r.saidas - r.pago, r.pago, r.saidas));
        tem("cards", &cards, &format!("{}\n{} de {} já recebido", r.entradas - r.recebido, r.recebido, r.entradas));
        tem("cards", &cards, &format!("SALDO NAS CONTAS\n{}\n{} conta(s) bancária(s)", r.saldo_bancos, r.bancos));
        tem("cards", &cards, &format!("APLICAÇÕES\n{}\n{} cadastrado(s)", r.aplicado, r.aplicacoes));

        let cats = bloco("categorias");
        for x in saidas_por_categoria(&d, m) {
            tem("categorias", &cats, &format!(" {}{}", x.nome, x.previsto));
        }
        let plat = bloco("plataformas");
        for x in entradas_por_fonte(&d, m) {
            tem("plataformas", &plat, &format!(" {}{}", x.nome, x.previsto));
        }
        let mai = bloco("maiores");
        let linhas: Vec<String> = maiores_do_mes(&d, m).iter().map(|c| format!(" {}{}", c.desc, c.valor)).collect();
        tem("maiores", &mai, &linhas.join("\n"));
        let lojas = bloco("lojas");
        let linhas: Vec<String> =
            gastos_por_loja(&d, &m.to_string()).iter().take(8).map(|(l, v, _)| format!(" {l}{v}")).collect();
        tem("lojas", &lojas, &linhas.join("\n"));

        let med = bloco("medidor");
        let linhas: Vec<String> = cada_100(&d, m).iter().map(|(k, _, p)| format!("{k}\nR$ {p}")).collect();
        assert!(med.ends_with(&linhas.join("\n")), "{data} medidor: {linhas:?} x {med:?}");

        let fluxo = fluxo_diario(&d, m);
        let fim = fluxo.last().expect("dias").1;
        let neg = fluxo.iter().any(|x| x.1.0 < 0);
        tem(
            "fluxo",
            &bloco("fluxo"),
            &format!("Fecha o mês em {fim}{}", if neg { " · ⚠️ fica negativo" } else { "." }),
        );

        let bi = bloco("bi");
        let ind = indicadores(&d, m);
        let ant = MESES[ind.anterior.mes.primeiro_dia().format("%m").to_string().parse::<usize>().expect("mês") - 1];
        tem(
            "bi",
            &bi,
            &format!("ENTRADAS\n{}\n{}", ind.atual.entradas, seta(ind.var_entradas.expect("var"), false, ant)),
        );
        tem("bi", &bi, &format!("SAÍDAS\n{}\n{}", ind.atual.saidas, seta(ind.var_saidas.expect("var"), false, ant)));
        tem(
            "bi",
            &bi,
            &format!("SOBRA DO MÊS\n{}\n{}", ind.atual.sobra, seta(ind.var_sobra.expect("var"), false, ant)),
        );
        let pct = ind.atual.pct.expect("pct");
        tem("bi", &bi, &format!("COMPROMETIDA\n{}%\n{}", to_fixed0(pct), seta(ind.var_renda.expect("var"), true, ant)));
        let faixa = match ind.zona.expect("zona") {
            "bom" => format!("✅ Saudável (até {}%)", ind.limite),
            "atencao" => format!("⚠️ Atenção ({}% a {}%)", ind.limite, ind.limite2),
            _ => format!("🔴 Apertado (acima de {}%)", ind.limite2),
        };
        tem("bi", &bi, &faixa);

        // próximos: as linhas que couberam na tela + "+ N — VER TODAS" com o resto
        let prox = bloco("proximos");
        let lista = proximos(&d);
        let mostradas = prox.lines().filter(|l| l.as_bytes().get(2) == Some(&b'/')).count();
        for p in &lista[..mostradas] {
            tem("proximos", &prox, &format!("{} {} {}", data_br(p.data, "num"), p.texto, p.valor));
        }
        tem("proximos", &prox, &format!("+ {} — VER TODAS", lista.len() - mostradas));
    }
}
