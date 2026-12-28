//! Extrato pelo print da tela, para quem não deixa baixar arquivo (Shopee, Emana Pay, Caixa Tem). Cada app desenha a
//! lista de um jeito; o que não muda: cada lançamento tem um valor, os textos dele ficam mais perto dele do que dos
//! outros, e o dia vem junto ou num título acima. O que não dá para saber (o dia, o sinal) fica para a pessoa conferir.

use chrono::{Datelike, Days, NaiveDate};
use fc_core::dinheiro::Centavos;
use fc_core::regras::conciliacao::{eh_saldo, nomes_combinam};

use crate::comum::{acha, regex};
use crate::csv::pela_descricao;
use crate::ofx::{Extrato, LinhaLida};

/// Uma palavra do OCR e onde ela está na imagem, em pixels.
#[derive(Clone, Debug, Default)]
pub struct Palavra {
    pub txt: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Os lançamentos de um print, na ordem da tela. O que não deu para ler fica com `data` vazia ou `valor` zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Print {
    pub linhas: Vec<LinhaLida>,
    /// Quantos não tinham sinal nem palavra que dissesse se entrou ou saiu.
    pub sem_sinal: usize,
}

/// Uma fila de palavras na mesma altura, já entendida.
#[derive(Default)]
struct Fila {
    y: f32,
    h: f32,
    /// O que sobra sem o valor, o dia e a hora.
    txt: String,
    /// Em centavos (0 = não deu para ler), e o sinal (`true` = entrou), se estava escrito.
    valor: Option<(i64, Option<bool>)>,
    dia: Option<NaiveDate>,
    /// "12 de dezembro", "Hoje": dia escrito por extenso.
    extenso: bool,
    hora: bool,
}

impl Fila {
    fn so_dia(&self) -> bool {
        self.dia.is_some() && self.txt.is_empty()
    }
}

/// O dia escrito em `t` (sem o ano, o mais recente que já passou), o texto sem ele e se veio por extenso.
fn dia(t: &str, hoje: NaiveDate) -> Option<(NaiveDate, String, bool)> {
    const MESES: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    let sem = |a: usize, b: usize| format!("{} {}", &t[..a], &t[b..]);
    if let Ok(Some(m)) = regex!(r"(?i)\b(hoje|anteontem|ontem)\b").find(t) {
        let atras = match m.as_str().to_lowercase().as_str() {
            "hoje" => 0,
            "ontem" => 1,
            _ => 2,
        };
        return Some((hoje.checked_sub_days(Days::new(atras))?, sem(m.start(), m.end()), true));
    }
    let extenso = regex!(
        r"(?i)\b(\d{1,2})[ºo°]?\s*(?:de\s+)?(jan(?:eiro)?|fev(?:ereiro)?|mar(?:[cç]o)?|abr(?:il)?|mai(?:o)?|jun(?:ho)?|jul(?:ho)?|ago(?:sto)?|set(?:embro)?|out(?:ubro)?|nov(?:embro)?|dez(?:embro)?)\b\.?(?:\s*(?:de|,|/)?\s*(20\d{2})\b)?"
    );
    // "Parcela 02/12" não é dia
    let numeros =
        regex!(r"(?i)(?<!parcela )(?<!parc )(?<!\d)(\d{1,2})\s?[/.-]\s?(\d{1,2})(?:\s?[/.-]\s?(\d{4}|\d{2}))?(?!\d)");
    let (c, por_extenso) = match extenso.captures(t) {
        Ok(Some(c)) => (c, true),
        _ => (numeros.captures(t).ok()??, false),
    };
    let mes = if por_extenso {
        let m = c[2].to_lowercase();
        u32::try_from(MESES.iter().position(|x| m.starts_with(x))? + 1).ok()?
    } else {
        c[2].parse().ok()?
    };
    let d: u32 = c[1].parse().ok()?;
    let data = if let Some(a) = c.get(3) {
        let a: i32 = a.as_str().parse().ok()?;
        NaiveDate::from_ymd_opt(if a < 100 { a + 2000 } else { a }, mes, d)?
    } else {
        let neste = NaiveDate::from_ymd_opt(hoje.year(), mes, d);
        neste.filter(|x| *x <= hoje).or_else(|| NaiveDate::from_ymd_opt(hoje.year() - 1, mes, d))?
    };
    let todo = c.get(0)?;
    Some((data, sem(todo.start(), todo.end()), por_extenso))
}

/// "Terça, 22 de dezembro", "22 DEZ - TER".
fn sem_dia_da_semana(t: &str) -> String {
    let semana = regex!(
        r"(?i)^\W*(?:segunda|ter[cç]a|quarta|quinta|sexta|s[aá]bado|domingo|seg|ter|qua|qui|sex|s[aá]b|dom)(?:-feira)?\b|\b(?:segunda|ter[cç]a|quarta|quinta|sexta|s[aá]bado|domingo|seg|ter|qua|qui|sex|s[aá]b|dom)(?:-feira)?\W*$"
    );
    semana.replace(t, "").into_owned()
}

/// O OCR troca números por letras parecidas: "R$5,OO" é "R$5,00".
fn letras_do_valor(palavra: &str) -> String {
    let numero = regex!(r"^([+-]?(?:R[$S§])?)([0-9OolISB.]+,[0-9OolISB]{2})$");
    match numero.captures(palavra) {
        Ok(Some(c)) if c[2].bytes().any(|b| b.is_ascii_digit()) => {
            let certo = |x: char| match x {
                'O' | 'o' => '0',
                'l' | 'I' => '1',
                'S' => '5',
                'B' => '8',
                x => x,
            };
            format!("{}{}", &c[1], c[2].chars().map(certo).collect::<String>())
        }
        _ => palavra.to_owned(),
    }
}

fn entender(y: f32, h: f32, t: &str, hoje: NaiveDate) -> Fila {
    let mut f = Fila { y, h, ..Fila::default() };
    let t = t.replace(['\u{2212}', '\u{2013}', '\u{2014}'], "-");
    let mut t = t.split_whitespace().map(letras_do_valor).collect::<Vec<_>>().join(" ");
    let valores = regex!(
        r"(?i)([+-]?)\s?(?:\bR\s?(?:[$S§]|5(?=\s))\s?)?([+-]?)\s?(?<![\d.,/])(\d{1,3}(?:\s?\.\s?\d{3})+|\d{1,6})\s?,\s?(\d{2})(?![\d/])\s?(-|\b[DC]\b)?"
    );
    if let Some(c) = valores.captures_iter(t.as_str()).filter_map(Result::ok).last() {
        let digitos: String = c[3].chars().chain(c[4].chars()).filter(char::is_ascii_digit).collect();
        let sinais = [c.get(1), c.get(2), c.get(5)].map(|m| m.map_or("", |m| m.as_str()));
        let sinal = sinais.iter().find(|s| !s.is_empty()).map(|s| matches!(*s, "+" | "C" | "c"));
        f.valor = digitos.parse().ok().map(|v| (v, sinal));
        if let Some(m) = c.get(0) {
            t = format!("{} {}", &t[..m.start()], &t[m.end()..]);
        }
    } else if acha(regex!(r"(?:^|\s|[+-])R\s?\$"), &t) {
        // há dinheiro aqui, mas não deu para ler quanto: a pessoa preenche
        f.valor = Some((0, None));
        t = regex!(r"[+-]?\s?R\s?\$\s?\S*").replace(&t, " ").into_owned();
    }
    let hora = regex!(r"(?i)\b(?:[àa]s\s+)?([01]?\d|2[0-3])\s?[:h]\s?[0-5]\d(?:\s?:\s?[0-5]\d)?\b");
    f.hora = acha(hora, &t);
    t = hora.replace_all(&t, " ").into_owned();
    if let Some((d, resto, extenso)) = dia(&t, hoje) {
        (f.dia, f.extenso, t) = (Some(d), extenso, resto);
        t = sem_dia_da_semana(&t);
    }
    let limpo = t.split_whitespace().collect::<Vec<_>>().join(" ");
    limpo.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '(' | ')')).clone_into(&mut f.txt);
    f
}

/// Junta as palavras da mesma altura, de cima para baixo.
fn filas(palavras: &[Palavra], hoje: NaiveDate) -> Vec<Fila> {
    let meio = |p: &Palavra| p.y + p.h / 2.0;
    let mut ps: Vec<&Palavra> = palavras.iter().filter(|p| !p.txt.trim().is_empty()).collect();
    ps.sort_by(|a, b| meio(a).total_cmp(&meio(b)));
    let mut grupos: Vec<(f32, f32, Vec<&Palavra>)> = Vec::new();
    for p in ps {
        match grupos.last_mut() {
            Some((y, h, g)) if (meio(p) - *y).abs() < h.max(p.h) * 0.5 => {
                // o "-" sozinho é baixinho: a altura da fila é a da maior palavra
                if p.h > *h {
                    (*y, *h) = (meio(p), p.h);
                }
                g.push(p);
            }
            _ => grupos.push((meio(p), p.h, vec![p])),
        }
    }
    let texto = |mut g: Vec<&Palavra>| {
        g.sort_by(|a, b| a.x.total_cmp(&b.x));
        g.iter().map(|p| p.txt.trim()).collect::<Vec<_>>().join(" ")
    };
    grupos.into_iter().map(|(y, h, g)| entender(y, h, &texto(g), hoje)).collect()
}

/// Para cada fila, a do valor a que ela pertence. `de..ate` são as filas entre dois títulos de dia.
fn donos(f: &[Fila], de: usize, ate: usize, tem_titulo: bool) -> Vec<(usize, Vec<usize>)> {
    let valores: Vec<usize> = (de..ate).filter(|i| f[*i].valor.is_some()).collect();
    let vao = |i: usize| f[i + 1].y - f[i].y;
    let altura = |i: usize| f[i].h.max(f[i + 1].h);
    let mut grupos: Vec<(usize, Vec<usize>)> = valores.iter().map(|v| (*v, vec![*v])).collect();
    let (Some(primeiro), Some(ultimo)) = (valores.first(), valores.last()) else { return grupos };
    // antes do primeiro valor: até o título do dia; sem título, só o que está colado (o resto é o topo do app)
    if f[*primeiro].txt.is_empty() || tem_titulo {
        let mut i = *primeiro;
        while i > de && (tem_titulo || vao(i - 1) < altura(i - 1) * 2.6) {
            i -= 1;
            grupos[0].1.push(i);
        }
    }
    // entre dois valores, o maior espaço em branco separa um lançamento do outro
    for (k, par) in valores.windows(2).enumerate() {
        let (a, b) = (par[0], par[1]);
        let peso = |i: usize| if i + 1 == b && !f[b].txt.is_empty() { vao(i) * 1.3 } else { vao(i) };
        let corte = (a..b).max_by(|x, y| peso(*x).total_cmp(&peso(*y))).unwrap_or(a);
        grupos[k].1.extend(a + 1..=corte);
        grupos[k + 1].1.extend(corte + 1..b);
    }
    // depois do último: enquanto estiver perto (embaixo fica a barra de botões do app)
    let (mut i, fim) = (*ultimo, grupos.len() - 1);
    while i + 1 < ate && vao(i) < altura(i) * 2.6 {
        i += 1;
        grupos[fim].1.push(i);
    }
    grupos
}

/// Lê os lançamentos de um print a partir das palavras do OCR.
#[must_use]
pub fn ler_print(palavras: &[Palavra], hoje: NaiveDate) -> Print {
    let mut f = filas(palavras, hoje);
    // título do dia: só o dia na fila, mais perto do que vem embaixo do que do que está em cima ("12/12" embaixo do
    // lançamento é dele); com "Saldo do dia" ou o total do dia ao lado, o valor não é um lançamento
    let titulo: Vec<bool> = (0..f.len())
        .map(|i| {
            let x = &f[i];
            if x.dia.is_some() && eh_saldo(&x.txt) {
                return true;
            }
            if !x.so_dia() || x.hora {
                return false;
            }
            if x.valor.is_some() {
                return x.extenso;
            }
            let acima = if i == 0 { f32::INFINITY } else { x.y - f[i - 1].y };
            f.get(i + 1).is_some_and(|b| b.y - x.y <= acima * 1.15)
        })
        .collect();
    for (x, _) in f.iter_mut().zip(&titulo).filter(|x| *x.1) {
        x.valor = None;
    }
    let mut saida = Print::default();
    let mut achados: Vec<(LinhaLida, Option<bool>)> = Vec::new();
    let (mut de, mut do_titulo) = (0, None);
    let cortes: Vec<usize> = (0..f.len()).filter(|i| titulo[*i]).chain([f.len()]).collect();
    for ate in cortes {
        for (v, mut minhas) in donos(&f, de, ate, do_titulo.is_some()) {
            minhas.sort_unstable();
            let mut textos: Vec<&str> = Vec::new();
            for t in minhas.iter().map(|i| f[*i].txt.as_str()).filter(|t| !t.is_empty()) {
                if !textos.contains(&t) {
                    textos.push(t);
                }
            }
            let desc = textos.join(" · ");
            let resumo = regex!(r"(?i)^(total|entradas?|sa[ií]das?|entrou|saiu|limite|dispon[ií]vel)\b[^·]*$");
            let Some((valor, sinal)) = f[v].valor else { continue };
            if textos.iter().any(|t| eh_saldo(t)) || acha(resumo, &desc) {
                continue;
            }
            // dois dias ou duas horas para um valor só: o valor do outro lançamento não foi lido
            let conta = |tem: fn(&Fila) -> bool| minhas.iter().filter(|i| tem(&f[**i])).count();
            let perdidos = conta(|x| x.dia.is_some()).max(conta(|x| x.hora)).saturating_sub(1);
            let perto = |i: &usize| (f[*i].y - f[v].y).abs();
            let mut dias: Vec<usize> = minhas.iter().copied().filter(|i| f[*i].dia.is_some()).collect();
            dias.sort_by(|a, b| perto(a).total_cmp(&perto(b)));
            let mut dias = dias.into_iter().map(|i| f[i].dia).chain(std::iter::repeat(do_titulo));
            let data = dias.next().flatten();
            let l = LinhaLida {
                data: data.map_or_else(String::new, |d| d.to_string()),
                desc: if desc.is_empty() { "Sem descrição".into() } else { desc },
                valor: Centavos(valor),
                fitid: None,
            };
            let outros = dias.take(perdidos).map(|d| LinhaLida {
                data: d.map_or_else(String::new, |d| d.to_string()),
                desc: "Valor não lido".into(),
                valor: Centavos(0),
                fitid: None,
            });
            achados.push((l, sinal));
            achados.extend(outros.map(|l| (l, None)));
        }
        if let Some(t) = f.get(ate) {
            (de, do_titulo) = (ate + 1, t.dia);
        }
    }
    // quem escreve o "-" nas saídas não escreve nada nas entradas
    let tem_menos = achados.iter().any(|a| a.1 == Some(false));
    for (mut l, sinal) in achados {
        let entrou = sinal.or_else(|| pela_descricao(&l.desc)).unwrap_or_else(|| {
            saida.sem_sinal += usize::from(l.valor.0 != 0);
            tem_menos
        });
        if !entrou {
            l.valor = -l.valor;
        }
        saida.linhas.push(l);
    }
    saida
}

/// Quantas linhas do fim de `a` são as mesmas do começo de `b`: rolando a lista, um print repete o fim do outro.
fn repetidas(a: &[LinhaLida], b: &[LinhaLida]) -> usize {
    (1..=a.len().min(b.len()))
        .rev()
        .find(|k| {
            let pares = || a[a.len() - k..].iter().zip(b);
            pares().all(|(x, y)| {
                x.valor.0.abs() == y.valor.0.abs() && (x.data == y.data || x.data.is_empty() || y.data.is_empty())
            }) && pares().filter(|(x, y)| x.desc == y.desc || nomes_combinam(&x.desc, &y.desc)).count() * 2 >= *k
        })
        .unwrap_or(0)
}

/// Emenda `b` depois de `a`. O que ficou acima do primeiro título de `b` é do último dia de `a`.
fn emendar(mut a: Vec<LinhaLida>, b: Vec<LinhaLida>, k: usize) -> Vec<LinhaLida> {
    let ultimo = a.last().map_or_default(|l| l.data.clone());
    let mut antes_do_titulo = true;
    a.extend(b.into_iter().enumerate().filter_map(|(i, mut l)| {
        antes_do_titulo &= l.data.is_empty();
        if antes_do_titulo {
            l.data.clone_from(&ultimo);
        }
        (i >= k).then_some(l)
    }));
    a
}

/// Junta os prints da mesma lista num extrato, do mais antigo para o mais novo, e diz quantas linhas repetidas saíram.
#[must_use]
pub fn juntar(prints: Vec<Print>) -> (Extrato, usize) {
    let mut resto: Vec<Vec<LinhaLida>> = prints.into_iter().map(|p| p.linhas).filter(|l| !l.is_empty()).collect();
    let (mut todas, mut fora) = (if resto.is_empty() { Vec::new() } else { resto.remove(0) }, 0);
    while !resto.is_empty() {
        // os arquivos podem vir fora de ordem: primeiro o que emenda embaixo ou em cima
        let par = |i: usize| (repetidas(&todas, &resto[i]), repetidas(&resto[i], &todas));
        let i = (0..resto.len()).max_by_key(|i| (par(*i).0.max(par(*i).1), usize::MAX - i)).unwrap_or(0);
        let (embaixo, em_cima) = par(i);
        let outra = resto.remove(i);
        fora += embaixo.max(em_cima);
        if embaixo >= em_cima {
            todas = if embaixo > 0 { emendar(todas, outra, embaixo) } else { [todas, outra].concat() };
        } else {
            todas = emendar(outra, todas, em_cima);
        }
    }
    let com_dia: Vec<&str> = todas.iter().map(|l| l.data.as_str()).filter(|d| !d.is_empty()).collect();
    // os apps mostram o mais novo em cima
    if com_dia.first() >= com_dia.last() {
        todas.reverse();
    }
    if todas.iter().all(|l| !l.data.is_empty()) {
        todas.sort_by(|a, b| a.data.cmp(&b.data));
    }
    (Extrato { linhas: todas, saldo: None, ignoradas: 0, cartao: false, print: true }, fora)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn hoje() -> NaiveDate {
        "2026-12-28".parse().expect("data")
    }

    /// Cada linha: (altura, começo, texto). As palavras têm 20 de altura.
    fn tela(linhas: &[(f32, f32, &str)]) -> Vec<Palavra> {
        let palavra = |(y, x, t): &(f32, f32, &str)| {
            let (y, mut x) = (*y, *x);
            t.split(' ')
                .map(|p| {
                    let w = 10.0 * p.chars().map(|_| 1.0).sum::<f32>();
                    x += w + 8.0;
                    Palavra { txt: p.to_owned(), x: x - w - 8.0, y, w, h: 20.0 }
                })
                .collect::<Vec<_>>()
        };
        linhas.iter().flat_map(palavra).collect()
    }

    fn ler(linhas: &[(f32, f32, &str)]) -> Vec<(String, String, i64)> {
        ler_print(&tela(linhas), hoje()).linhas.into_iter().map(|l| (l.data, l.desc, l.valor.0)).collect()
    }

    fn espera(v: &[(&str, &str, i64)]) -> Vec<(String, String, i64)> {
        v.iter().map(|x| (x.0.to_owned(), x.1.to_owned(), x.2)).collect()
    }

    #[test]
    fn dia_em_cima_e_valor_na_linha_do_titulo() {
        let t = [
            (10.0, 20.0, "10:32"),
            (80.0, 200.0, "Extrato"),
            (150.0, 20.0, "Saldo disponível"),
            (190.0, 20.0, "R$ 1.234,56"),
            (300.0, 20.0, "Hoje"),
            (360.0, 20.0, "Pix recebido"),
            (360.0, 500.0, "R$ 50,00"),
            (400.0, 20.0, "MARIA EXEMPLO"),
            (440.0, 20.0, "09:15"),
            (520.0, 20.0, "Pagamento de boleto"),
            (520.0, 500.0, "- R$ 1.100,90"),
            (560.0, 20.0, "LUZ EXEMPLO"),
            (660.0, 20.0, "Terça, 22 de dezembro"),
            (660.0, 400.0, "Saldo do dia R$ 9,99"),
            (720.0, 20.0, "Compra Mercado"),
            (720.0, 500.0, "-R$ 7,00"),
            (1000.0, 20.0, "Início"),
            (1000.0, 300.0, "Extrato"),
        ];
        assert_eq!(
            ler(&t),
            espera(&[
                ("2026-12-28", "Pix recebido · MARIA EXEMPLO", 5_000),
                ("2026-12-28", "Pagamento de boleto · LUZ EXEMPLO", -110_090),
                ("2026-12-22", "Compra Mercado", -700),
            ])
        );
    }

    #[test]
    fn valor_no_meio_e_dia_embaixo_de_cada_um() {
        let t = [
            (100.0, 20.0, "Pagamento Loja Exemplo"),
            (120.0, 500.0, "-R$12,30"),
            (140.0, 20.0, "20-12-2026 18:05"),
            (240.0, 20.0, "Reembolso"),
            (260.0, 500.0, "+R$5,00"),
            (280.0, 20.0, "03/01/2026"),
            (380.0, 20.0, "Recarga Parcela 02/12"),
            (400.0, 500.0, "R$20,00"),
            (420.0, 20.0, "02/01/2026"),
        ];
        assert_eq!(
            ler(&t),
            espera(&[
                ("2026-12-20", "Pagamento Loja Exemplo", -1_230),
                ("2026-01-03", "Reembolso", 500),
                ("2026-01-02", "Recarga Parcela 02/12", -2_000),
            ])
        );
    }

    #[test]
    fn sem_dia_nem_sinal_a_pessoa_confere() {
        let t = [(100.0, 20.0, "Ana"), (100.0, 500.0, "10,00"), (200.0, 20.0, "30 NOV"), (240.0, 20.0, "Bia 8,00")];
        let p = ler_print(&tela(&t), hoje());
        assert_eq!(p.sem_sinal, 2);
        assert_eq!((p.linhas[0].data.as_str(), p.linhas[1].data.as_str()), ("", "2026-11-30"));
        assert_eq!(ler_print(&[], hoje()), Print::default());
    }

    #[test]
    fn valor_mal_lido_nao_some() {
        let t = [
            (100.0, 20.0, "Reembolso"),
            (120.0, 500.0, "+ R$5,OO"),
            (140.0, 20.0, "20-12-2026 18:05"),
            (240.0, 20.0, "Pix recebido"),
            (260.0, 500.0, "R$??"),
            (280.0, 20.0, "19-12-2026 10:00"),
            // aqui o valor nem apareceu
            (380.0, 20.0, "Compra Loja"),
            (420.0, 20.0, "18-12-2026 09:00"),
            (520.0, 20.0, "Recarga"),
            (540.0, 500.0, "-R$1.0l0,00"),
            (560.0, 20.0, "17-12-2026 08:00"),
        ];
        let v: Vec<(String, i64)> = ler(&t).into_iter().map(|l| (l.0, l.2)).collect();
        assert_eq!(v.len(), 4, "{v:?}");
        assert_eq!((v[0].clone(), v[1].1), (("2026-12-20".to_owned(), 500), 0));
        assert!(v.contains(&("2026-12-17".to_owned(), -101_000)) && v.contains(&("2026-12-18".to_owned(), 0)), "{v:?}");
    }

    #[test]
    fn prints_da_mesma_lista_nao_repetem() {
        let l = |data: &str, desc: &str, v: i64| LinhaLida {
            data: data.into(),
            desc: desc.into(),
            valor: Centavos(v),
            fitid: None,
        };
        let p = |linhas: Vec<LinhaLida>| Print { linhas, sem_sinal: 0 };
        let topo = p(vec![l("2026-12-20", "Mercado Azul", -500), l("2026-12-19", "Farmácia Boa", -900)]);
        // o segundo começa no meio do dia 19: a linha nova de cima herda o dia do primeiro
        let baixo = p(vec![l("", "Farmacia Boa", -900), l("", "Padaria", -300), l("2026-12-18", "Ana", 1_000)]);
        for ordem in [vec![topo.clone(), baixo.clone()], vec![baixo.clone(), topo.clone()]] {
            let (e, fora) = juntar(ordem);
            let v: Vec<(&str, i64)> = e.linhas.iter().map(|x| (x.data.as_str(), x.valor.0)).collect();
            assert_eq!(v, [("2026-12-18", 1_000), ("2026-12-19", -300), ("2026-12-19", -900), ("2026-12-20", -500)]);
            assert_eq!((fora, e.print), (1, true));
        }
        // duas compras do mesmo valor em lojas diferentes são duas
        let (e, fora) =
            juntar(vec![p(vec![l("2026-12-20", "Mercado", -500)]), p(vec![l("2026-12-20", "Farmácia", -500)])]);
        assert_eq!((e.linhas.len(), fora), (2, 0));
    }
}
