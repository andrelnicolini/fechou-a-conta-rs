//! Gastos das faturas em PDF (luz, água, internet, telefone, cartão), pela posição das palavras na folha. Cada empresa
//! desenha a conta de um jeito; o que não muda é que os valores cobrados ficam alinhados e somam o total.

use std::collections::HashMap;

use crate::comum::{Item, acha, centavos, parse_valor, regex};
use crate::danfe::{Palavra, folhas, texto};
use fc_core::dinheiro::Centavos;

/// Um valor em dinheiro da folha e o texto que vem antes dele na mesma linha.
#[derive(Clone, Debug)]
struct Valor {
    linha: usize,
    x: f64,
    fim: f64,
    alt: f64,
    cent: i64,
    desc: String,
}

/// Pedaços da linha separados por um vão maior que o de um espaço.
fn celulas(l: &[Palavra]) -> Vec<&[Palavra]> {
    l.chunk_by(|a, b| b.x - a.fim < a.alt * 0.9).collect()
}

/// Só o que foi cobrado: sem o "R$", o sinal, a unidade e o mês de referência que vêm antes do valor.
fn descricao(t: &str) -> Option<String> {
    let d = regex!(
        r"(?i)(^|\s+)([-−+]|[-−+]?R\$[-−]?|kwh|kvarh?|unid?\.?|(jan|fev|mar|abr|mai|jun|jul|ago|set|out|nov|dez)\p{L}*\.?[\s/.-]*(\d{4}|\d{2})|\s)*$"
    )
    .replace(t, "");
    acha(regex!(r"\p{L}{3}"), &d).then(|| d.into_owned())
}

/// Linhas com dinheiro que não são gasto.
fn eh_rotulo(t: &str) -> bool {
    acha(
        regex!(
            r"(?i)^((sub)?-?\s?tota(l|is)\b|valor\b|vencimento|saldo\b|base\b|leitura|emiss[ãa]o|limite|fatura (anterior|atual)|pagamento m[íi]nimo|(data|m[êe]s|ref)\b)"
        ),
        t,
    )
}

fn valores(ls: &[Vec<Palavra>]) -> Vec<Valor> {
    let mut vs = Vec::new();
    for (linha, l) in ls.iter().enumerate() {
        let cs = celulas(l);
        let mut desc = String::new();
        for (i, c) in cs.iter().enumerate() {
            // "Mercado R$ 10,00" pode vir numa célula só: o valor é a última palavra
            let Some((v, antes)) = c.split_last() else { continue };
            let dinheiro = acha(regex!(r"^[-−+]?(R\$)?[-−]?(\d{1,3}(\.\d{3})+|\d+),\d{2}[-−]?$"), &v.txt);
            let antes = texto(if dinheiro { antes } else { c });
            if let Some(d) = descricao(&antes) {
                desc = d;
            }
            if !dinheiro || desc.is_empty() || eh_rotulo(&desc) {
                continue;
            }
            // o sinal pode vir solto: "- R$ 20,00"
            let solto = antes.trim_end_matches("R$").trim_end();
            let solto = if solto.is_empty() && i > 0 { texto(cs[i - 1]) } else { solto.to_owned() };
            let menos = v.txt.contains(['-', '−']) || solto.ends_with(['-', '−']);
            let n = centavos(parse_valor(v.txt.trim_matches(['-', '−', '+', 'R', '$']))).0;
            if n != 0 {
                let cent = if menos { -n } else { n };
                vs.push(Valor { linha, x: v.x, fim: v.fim, alt: v.alt, cent, desc: desc.clone() });
            }
        }
    }
    vs
}

/// Valores alinhados um embaixo do outro (`eixo`: lado direito ou esquerdo), na ordem da folha.
fn colunas(vs: &[Valor], eixo: fn(&Valor) -> f64) -> Vec<Vec<&Valor>> {
    let mut o: Vec<&Valor> = vs.iter().collect();
    o.sort_by(|a, b| eixo(a).total_cmp(&eixo(b)));
    let mut cs: Vec<Vec<&Valor>> =
        o.chunk_by(|a, b| eixo(b) - eixo(a) <= a.alt * 0.4).map(<[&Valor]>::to_vec).collect();
    for c in &mut cs {
        c.sort_by_key(|v| v.linha);
    }
    cs
}

/// O maior trecho seguido da coluna que soma o total.
fn trecho<'a, 'b>(c: &'a [&'b Valor], total: i64) -> &'a [&'b Valor] {
    let mut antes = HashMap::from([(0, 0)]);
    let (mut soma, mut melhor) = (0_i64, 0..0);
    for (i, v) in c.iter().enumerate() {
        soma = soma.saturating_add(v.cent);
        if let Some(ini) = antes.get(&soma.saturating_sub(total)).filter(|ini| i + 1 - **ini > melhor.len()) {
            melhor = *ini..i + 1;
        }
        antes.entry(soma).or_insert(i + 1);
    }
    &c[melhor]
}

fn das_linhas(ls: &[Vec<Palavra>], total: i64) -> Vec<Item> {
    let vs = valores(ls);
    let cabecalho = ls.iter().position(|l| {
        acha(
            regex!(r"(?i)descri[çc]|discrimina[çc]|itens d[aeo]|lan[çc]amentos|transa[çc][õo]es|servi[çc]os.*valor"),
            &texto(l),
        )
    });
    let na_tabela = |v: &Valor| cabecalho.is_some_and(|c| v.linha > c);
    let cols: Vec<_> = [colunas(&vs, |v| v.fim), colunas(&vs, |v| v.x)].concat();
    let certo = cols
        .iter()
        .map(|c| trecho(c, total))
        // um valor só, igual ao total, pode ser qualquer rótulo da folha: só vale dentro da tabela
        .filter(|t| total > 0 && (t.len() > 1 || t.first().is_some_and(|v| na_tabela(v))))
        .max_by_key(|t| t.len())
        .map(<[&Valor]>::to_vec);
    // sem coluna que feche a conta: a mais cheia da tabela, e a conferência avisa que a soma difere
    let achados = certo.unwrap_or_else(|| {
        let ini = cabecalho.map_or(usize::MAX, |c| c + 1);
        let primeiro = vs.iter().find(|v| v.linha >= ini).map_or(ini, |v| v.linha);
        let fim = (primeiro..ls.len()).find(|i| acha(regex!(r"(?i)^total\b"), &texto(&ls[*i]))).unwrap_or(ls.len());
        cols.into_iter()
            .map(|c| c.into_iter().filter(|v| (ini..fim).contains(&v.linha)).collect::<Vec<_>>())
            .max_by_key(Vec::len)
            .unwrap_or_default()
    });
    achados.into_iter().map(|v| Item { desc: v.desc.clone(), qtd: 1.0, un: None, valor: Centavos(v.cent) }).collect()
}

/// O que a fatura cobra; vazio se não achou.
#[must_use]
pub fn itens_fatura(bytes: &[u8], total: Centavos) -> Vec<Item> {
    das_linhas(&folhas(bytes).concat(), total.0)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documento::{Contexto, ler_documento};
    use crate::sefaz::ErroSefaz;

    /// Arquivo, total, vencimento e o que ele cobra.
    type Caso = (&'static str, i64, &'static str, &'static [(&'static str, i64)]);

    /// Contas fictícias: luz (impostos ao lado, mês e unidade no meio), água, internet com subtotais e cartão.
    #[test]
    fn gastos_de_cada_tipo_de_fatura() {
        let casos: [Caso; 4] = [
            (
                "luz",
                21437,
                "2026-12-20",
                &[
                    ("Consumo Uso Sistema [KWh]-TUSD", 10378),
                    ("Consumo - TE", 8694),
                    ("Adicional Bandeira Amarela", 433),
                    ("Contribuição Ilum. Pública Municipal", 2210),
                    ("Multa por atraso 10/2026", 352),
                    ("Crédito de devolução", -630),
                ],
            ),
            (
                "agua",
                18852,
                "2026-12-15",
                &[
                    ("SERVIÇO BÁSICO", 3520),
                    ("CONSUMO ÁGUA 12 m³", 7848),
                    ("ESGOTO TRATADO", 5494),
                    ("SERVIÇO: TROCA DE HIDRÔMETRO PARCELA 2/5", 1990),
                ],
            ),
            (
                "internet",
                18980,
                "2026-12-10",
                &[
                    ("Fibra 500 Mega", 9990),
                    ("Desconto fidelidade", -2000),
                    ("Plano Controle 20 GB", 5990),
                    ("Serviço de streaming", 5000),
                ],
            ),
            (
                "cartao",
                31240,
                "2026-12-12",
                &[("Mercado Bom Preço", 13250), ("Posto Central", 10000), ("Loja de Calçados - Parcela 2/3", 7990)],
            ),
        ];
        let buscar = |_: &str| Err(ErroSefaz::NaoEhSefaz);
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 23).expect("data");
        let ctx = Contexto { hoje, ocr: None, paginas: None, buscar: &buscar };
        for (n, total, venc, esperado) in casos {
            let b = std::fs::read(format!("{}/tests/fatura/{n}.pdf", env!("CARGO_MANIFEST_DIR"))).expect("pdf");
            let l = ler_documento("conta.pdf", "application/pdf", &b, &ctx);
            assert_eq!((l.tipo.as_str(), l.d.total), ("Fatura", Some(Centavos(total))), "{n}");
            assert!(l.d.loja.as_ref().is_some_and(|x| !x.is_empty()), "{n}: sem emitente");
            assert_eq!(l.d.venc.as_deref(), Some(venc), "{n}");
            let itens: Vec<_> = l.d.itens.iter().map(|i| (i.desc.as_str(), i.valor.0)).collect();
            assert_eq!(itens, esperado, "{n}");
        }
    }

    /// Total que não bate com nada (multa fora da tabela): vêm os gastos da tabela, sem o que está depois do total.
    #[test]
    fn soma_diferente_ainda_traz_a_tabela() {
        let b = std::fs::read(format!("{}/tests/fatura/luz.pdf", env!("CARGO_MANIFEST_DIR"))).expect("pdf");
        let itens = itens_fatura(&b, Centavos(99999));
        assert_eq!(itens.len(), 6, "{itens:?}");
        assert_eq!(itens[0].valor, Centavos(10378));
    }
}
