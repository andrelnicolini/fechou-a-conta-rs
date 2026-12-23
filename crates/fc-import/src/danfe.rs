//! Produtos da NF-e em PDF (DANFE), pela posição das palavras na folha. Cada emissor grava as células da tabela numa
//! ordem (linha a linha, coluna a coluna, descrição quebrada em várias linhas); na folha a tabela é sempre a mesma:
//! código, descrição, NCM, CST, CFOP, unidade, quantidade, valor unitário e total.

use pdf_extract::{Document, MediaBox, OutputDev, OutputError, Transform, output_doc};

use crate::comum::{Item, acha, centavos, ou, parse_valor, regex, round2};
use crate::cupom::qtd;

#[derive(Clone, Debug)]
pub(crate) struct Palavra {
    pub(crate) x: f64,
    pub(crate) fim: f64,
    /// Linha de base, crescendo para baixo.
    y: f64,
    pub(crate) alt: f64,
    pub(crate) txt: String,
}

/// Palavras de cada página, separadas pela direção do texto (o canhoto costuma vir deitado ao lado da tabela).
#[derive(Default)]
struct Coletor {
    grupos: Vec<[Vec<Palavra>; 3]>,
    dir: usize,
    /// A próxima letra começa um pedaço novo do PDF: pode ser outra célula ou a continuação da mesma palavra.
    pedaco: bool,
    /// O último caractere foi espaço.
    quebra: bool,
}

impl OutputDev for Coletor {
    fn begin_page(&mut self, _: u32, _: &MediaBox, _: Option<(f64, f64, f64, f64)>) -> Result<(), OutputError> {
        self.grupos.push(Default::default());
        self.quebra = true;
        Ok(())
    }
    fn end_page(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn output_character(
        &mut self,
        m: &Transform,
        larg: f64,
        _: f64,
        fonte: f64,
        letra: &str,
    ) -> Result<(), OutputError> {
        if letra.trim().is_empty() {
            self.quebra = true;
            return Ok(());
        }
        let (dir, x, y) = if m.m12.abs() <= m.m11.abs() {
            (0, m.m31, -m.m32)
        } else if m.m12 > 0.0 {
            (1, m.m32, m.m31)
        } else {
            (2, -m.m32, -m.m31)
        };
        let (fim, alt) = (x + larg * fonte.abs() * m.m11.hypot(m.m12), fonte.abs() * m.m21.hypot(m.m22));
        let Some(pagina) = self.grupos.last_mut() else { return Ok(()) };
        let junta = !self.quebra && dir == self.dir;
        match pagina[dir].last_mut().filter(|p| {
            junta && (!self.pedaco || ((y - p.y).abs() < alt * 0.2 && (-0.3..0.15).contains(&((x - p.fim) / alt))))
        }) {
            Some(palavra) => {
                palavra.txt.push_str(letra);
                palavra.fim = fim;
            }
            None => pagina[dir].push(Palavra { x, fim, y, alt, txt: letra.trim().to_owned() }),
        }
        (self.dir, self.pedaco, self.quebra) = (dir, false, false);
        Ok(())
    }
    fn begin_word(&mut self) -> Result<(), OutputError> {
        self.pedaco = true;
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// Linhas da folha, de cima para baixo, cada uma da esquerda para a direita.
fn linhas(mut p: Vec<Palavra>) -> Vec<Vec<Palavra>> {
    p.retain(|w| w.x.is_finite() && w.y.is_finite() && w.fim.is_finite());
    p.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut ls: Vec<Vec<Palavra>> = Vec::new();
    for w in p {
        match ls.last_mut() {
            Some(l) if w.y - l[0].y <= l[0].alt * 0.4 => l.push(w),
            _ => ls.push(vec![w]),
        }
    }
    for l in &mut ls {
        l.sort_by(|a, b| a.x.total_cmp(&b.x));
    }
    ls
}

pub(crate) fn texto(ps: &[Palavra]) -> String {
    ps.iter().map(|p| p.txt.as_str()).collect::<Vec<_>>().join(" ")
}

/// Linha da tabela que tem os números de um produto, com as laterais da coluna da descrição.
struct Achado {
    linha: usize,
    esq: f64,
    dir: f64,
    item: Item,
    /// Pedaços da descrição: número da linha e texto.
    desc: Vec<(usize, String)>,
}

fn produto(linha: usize, ps: &[Palavra]) -> Option<Achado> {
    let t = texto(ps);
    let m = regex!(
        r"(?<!\S)(?:\d{4}\.?\d{2}\.?\d{2}|00)\s+(?:\d\s?/?\s?\d{1,3}\s+)?[1-7]\.?\d{3}\s+([A-Za-zÇç]{1,6}\d{0,3}\.?)\s+([\d.,]*\d)\s+([\d.,]*\d)((?:\s+[\d.,]*\d)+)"
    )
    .captures(t.as_str())
    .ok()
    .flatten()?;
    let ncm = t[..m.get(0)?.start()].matches(' ').count();
    let (qt, unit) = (ou(qtd(&m[2]), 1.0), qtd(&m[3]));
    let valores: Vec<f64> = m[4].split_whitespace().map(parse_valor).collect();
    // alguns emissores põem o desconto antes do total: vale o que bate com quantidade × unitário
    let conta = round2(qt * unit);
    let total = valores.iter().copied().find(|v| (v - conta).abs() <= 0.02).unwrap_or(valores[0]);
    let antes = &ps[..ncm];
    let codigo = usize::from(antes.len() > 1 || antes.first().is_some_and(|p| acha(regex!(r"\d"), &p.txt)));
    Some(Achado {
        linha,
        esq: if codigo == 1 { antes[0].fim } else { f64::MIN },
        dir: ps[ncm].x,
        item: Item { desc: String::new(), qtd: qt, un: Some(m[1].to_owned()), valor: centavos(round2(total)) },
        desc: vec![(linha, texto(&antes[codigo..]))],
    })
}

/// Os produtos de uma folha já dividida em linhas.
fn da_folha(ls: &[Vec<Palavra>]) -> Vec<Item> {
    let mut achados: Vec<Achado> = ls.iter().enumerate().filter_map(|(i, l)| produto(i, l)).collect();
    let Some(primeiro) = achados.first() else { return Vec::new() };
    let na_coluna = |l: &[Palavra], a: &Achado| {
        texto(&l.iter().filter(|p| p.x >= a.esq && f64::midpoint(p.x, p.fim) < a.dir).cloned().collect::<Vec<_>>())
    };
    let y = |i: usize| ls[i][0].y;
    let perto = |i: usize, j: usize| (y(i) - y(j)).abs() <= ls[i][0].alt.max(ls[j][0].alt) * 2.2;
    let cabecalho =
        regex!(r"(?i)\b(NCM|CFOP|CSOSN|CST|DESCRI\S*|PRODUTOS?|SERVI[ÇC]OS?|AL[ÍI]Q\S*|QUANT\S*|QTDE?|UNIT\S*)\b");
    // números no meio da altura da célula: a descrição começa acima da linha do primeiro produto
    let acima = (0..primeiro.linha)
        .rev()
        .take_while(|i| perto(*i, i + 1) && !acha(cabecalho, &texto(&ls[*i])))
        .filter(|i| !na_coluna(&ls[*i], primeiro).is_empty())
        .count();
    let comeco = primeiro.linha - acima;
    let mut anterior = None; // última linha que entrou em algum produto
    for (i, l) in ls.iter().enumerate().skip(comeco) {
        if achados.iter().any(|a| a.linha == i) {
            anterior = Some(i);
            continue;
        }
        // a linha solta é do produto de cima; com números no meio da célula, do mais próximo
        let abaixo = achados.iter().filter(|a| a.linha < i).count();
        let do_seguinte = abaixo == 0
            || (acima > 0
                && achados.get(abaixo).is_some_and(|a| y(a.linha) - y(i) < y(i) - y(achados[abaixo - 1].linha)));
        let dono = if do_seguinte { abaixo } else { abaixo - 1 };
        if !do_seguinte && !anterior.is_some_and(|a| perto(i, a)) {
            continue; // longe da tabela: já é o rodapé da nota
        }
        if acha(
            regex!(r"(?i)^(DADOS ADICIONAIS|C[ÁA]LCULO DO ISS|INFORMA[ÇC][ÕO]ES COMPL|RESERVADO AO)"),
            &texto(&ls[i]),
        ) {
            break;
        }
        let t = na_coluna(l, &achados[dono]);
        if !t.is_empty() {
            achados[dono].desc.push((i, t));
            anterior = Some(i);
        }
    }
    achados
        .into_iter()
        .map(|mut a| {
            a.desc.sort_by_key(|(i, _)| *i);
            let partes: Vec<String> = a.desc.into_iter().map(|(_, t)| t).filter(|t| !t.is_empty()).collect();
            let desc = partes.join(" ");
            Item { desc, ..a.item }
        })
        .collect()
}

/// As linhas de cada página (uma lista por direção do texto).
pub(crate) fn folhas(bytes: &[u8]) -> Vec<Vec<Vec<Palavra>>> {
    // a biblioteca de PDF entra em pânico com arquivo malformado (ver `pdf::texto_pdf`)
    std::panic::catch_unwind(|| {
        let mut c = Coletor::default();
        // uma página que a biblioteca não lê não joga fora as anteriores
        if let Ok(doc) = Document::load_mem(bytes) {
            let _ = output_doc(&doc, &mut c);
        }
        c.grupos.into_iter().flatten().map(linhas).collect()
    })
    .unwrap_or_default()
}

/// DANFE em que CST/CFOP e quantidade/unidade dividem a célula: os produtos saem do texto corrido.
fn do_texto(t: &str) -> Vec<Item> {
    // o código sempre tem número: assim o cabeçalho da tabela não entra na primeira descrição
    let ini = regex!(r"(?i)DADOS DOS? PRODUTOS?").find(t).ok().flatten().map_or(0, |m| m.end());
    regex!(
        r"(?m)^(?!\d[\d.]*,\d+%?(?:\s|$))(?=\S*\d)(\S{1,60})\s+([^\n](?:.|\n){1,300}?)\s+\[?(?:NCM:?\s*)?\d{8}\]?\s+(?:CST:?\s*)?\d{2,4}\s+(?:CFOP:?\s*)?[1-7]\.?\d{3}\s+(?:([A-Za-z]{1,6}\.?)\s+([\d.]*\d(?:,\d+)?)|([\d.]*\d(?:,\d+)?)\s+([A-Za-z]{1,6}\.?))\s+[\d.]*\d(?:,\d+)?\s+(\d{1,3}(?:\.\d{3})*,\d{2})(?!\d)"
    )
    .captures_iter(&t[ini..])
    .filter_map(Result::ok)
    .map(|m| {
        let g = |a: usize, b: usize| m.get(a).or_else(|| m.get(b)).map_or("", |x| x.as_str());
        Item {
            desc: m[2].split_whitespace().collect::<Vec<_>>().join(" "),
            qtd: ou(qtd(g(4, 5)), 1.0),
            un: Some(g(3, 6).to_owned()),
            valor: centavos(round2(parse_valor(&m[7]))),
        }
    })
    .collect()
}

/// Os produtos do DANFE; vazio se a tabela não foi achada. `txt` é o texto do mesmo PDF.
#[must_use]
pub fn itens_danfe(bytes: &[u8], txt: &str) -> Vec<Item> {
    let pela_posicao: Vec<Item> = folhas(bytes).iter().flat_map(|f| da_folha(f)).collect();
    if pela_posicao.is_empty() { do_texto(txt) } else { pela_posicao }
}

#[cfg(test)]
mod testes {
    use fc_core::dinheiro::Centavos;

    use crate::documento::{Contexto, ler_documento};
    use crate::sefaz::ErroSefaz;

    /// Notas fictícias com os mesmos três produtos em desenhos diferentes: tabela gravada coluna a coluna, folha
    /// deitada com os números no meio da altura, desconto antes do total, e duas informações na mesma célula.
    #[test]
    fn produtos_em_qualquer_desenho_de_danfe() {
        let esperado = [
            ("CADEIRA DE ESCRITORIO GIRATORIA PRETA", 2.0, "UN", 30000),
            ("MESA DE JANTAR 6 LUGARES MADEIRA MACICA COM TAMPO DE VIDRO", 1.0, "UN", 50000),
            ("PARAFUSO 5MM X 40", 10.0, "CX", 12500),
        ];
        let buscar = |_: &str| Err(ErroSefaz::NaoEhSefaz);
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 23).expect("data");
        let ctx = Contexto { hoje, ocr: None, paginas: None, buscar: &buscar };
        for n in ["coluna", "deitada", "desconto", "celula-dupla"] {
            let b = std::fs::read(format!("{}/tests/danfe/{n}.pdf", env!("CARGO_MANIFEST_DIR"))).expect("pdf");
            let l = ler_documento("nota.pdf", "application/pdf", &b, &ctx);
            assert_eq!((l.tipo.as_str(), l.d.total), ("NF-e", Some(Centavos(92500))), "{n}");
            let itens: Vec<_> =
                l.d.itens.iter().map(|i| (i.desc.as_str(), i.qtd, i.un.as_deref().unwrap_or(""), i.valor.0)).collect();
            assert_eq!(itens, esperado, "{n}");
        }
    }
}
