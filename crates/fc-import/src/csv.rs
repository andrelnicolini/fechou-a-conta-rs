//! Extrato em CSV: lê o que o `parseCSV` do original lê e mais os formatos dos outros bancos (Entrada/Saída, D/C,
//! Mercado Pago em inglês, sem cabeçalho com saldo). O que não reconhece devolve vazio, nunca um valor trocado.

use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::conciliacao::eh_saldo;

use fancy_regex::Regex;

use crate::comum::{acha, centavos, ou, parse_data, parse_valor, regex, round2};
use crate::ofx::{Extrato, LinhaLida, Saldo, contas_do_ofx, parse_ofx};

/// `dividirCSV`: separa respeitando aspas. As aspas só abrem no começo do campo: uma solta no meio da descrição não
/// engole o resto da linha.
fn dividir(linha: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut aspas = false;
    let mut chars = linha.chars().peekable();
    while let Some(ch) = chars.next() {
        if aspas && ch == '"' {
            if chars.peek() == Some(&'"') {
                chars.next();
                cur.push('"');
            } else {
                aspas = false;
            }
        } else if ch == '"' && cur.trim().is_empty() {
            aspas = true;
            cur.clear();
        } else if ch == sep && !aspas {
            out.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    out.push(cur.trim().to_owned());
    out
}

/// Índices das colunas achadas no cabeçalho (ou pelo conteúdo, sem cabeçalho).
#[derive(Default)]
struct Colunas {
    data: Option<usize>,
    valor: Option<usize>,
    saldo: Option<usize>,
    cred: Option<usize>,
    deb: Option<usize>,
    /// "Entrada"/"Saída", "D"/"C": o sinal fora do valor.
    tipo: Option<usize>,
    /// Número único do lançamento no banco (Nubank).
    id: Option<usize>,
    desc: Vec<usize>,
    /// É a fatura de um cartão, não o extrato da conta.
    cartao: bool,
}

struct Lida {
    data: Option<String>,
    desc: String,
    valor: f64,
    saldo: f64,
    id: Option<String>,
}

/// `saldoFinal`: o saldo do lançamento mais recente (o arquivo pode vir em ordem crescente ou decrescente).
fn saldo_final(lista: &[(&str, f64)]) -> Option<Saldo> {
    let ok: Vec<&(&str, f64)> = lista.iter().filter(|(d, s)| !d.is_empty() && !s.is_nan()).collect();
    let (primeiro, ultimo) = (ok.first()?, ok.last()?);
    let x = if primeiro.0 <= ultimo.0 { ultimo } else { primeiro };
    Some(Saldo { valor: centavos(x.1), data: x.0.to_owned() })
}

/// Data do extrato: as de `parse_data` e também "1/12/2026" e "20261201". `None` se o dia não existe no calendário.
fn data(s: &str) -> Option<String> {
    let s = s.trim();
    let lida = parse_data(s).or_else(|| {
        if let Some(c) = regex!(r"^([0-9]{1,2})[/.-]([0-9]{1,2})[/.-]([0-9]{4}|[0-9]{2})\b").captures(s).ok().flatten()
        {
            return parse_data(&format!("{:0>2}/{:0>2}/{}", &c[1], &c[2], &c[3]));
        }
        regex!(r"^(20[0-9]{2})([0-9]{2})([0-9]{2})(?![0-9])")
            .captures(s)
            .ok()
            .flatten()
            .map(|c| format!("{}-{}-{}", &c[1], &c[2], &c[3]))
    })?;
    chrono::NaiveDate::parse_from_str(&lida, "%Y-%m-%d").ok().map(|d| d.to_string())
}

/// Valor do extrato: além do `parse_valor`, o menos no fim ("50,00-"), o menos tipográfico e "1,500.00".
fn valor(s: &str) -> f64 {
    let mut s: String = s.replace(['\u{2212}', '\u{2013}'], "-").chars().filter(|c| !c.is_whitespace()).collect();
    if s.len() > 1 && s.ends_with('-') {
        s.pop();
        s.insert(0, '-');
    }
    if acha(regex!(r"^[^0-9]*[0-9]{1,3}(,[0-9]{3})*\.[0-9]{1,2}[^0-9]*$"), &s) {
        s = s.replace(',', "");
    }
    let v = parse_valor(&s);
    // um número desse tamanho é documento, não dinheiro
    if v.abs() > 1e11 { f64::NAN } else { v }
}

const DATA: &str = r"^(data|dt|date|dia$|release_date|transaction_date)";

fn cabecalho(r: &[String]) -> Option<Colunas> {
    let cab: Vec<String> = r.iter().map(|c| sem_acento(c)).collect();
    let col = |r: &Regex| cab.iter().position(|c| acha(r, c));
    let eh_data = |c: &str| acha(regex!(DATA), c);
    let i_data = cab.iter().position(|c| eh_data(c))?;
    let tipo = col(regex!(r"^(tipo|natureza|d/c|c/d|dc$|cd$|deb_cred|debito ?/ ?credito|credito ?/ ?debito|sinal)"));
    let eh_saldo = |c: &str| acha(regex!(r"^saldo|balance"), c);
    let eh_valor = |c: &str| acha(regex!(r"valor|quantia|amount|montante"), c) && !c.contains("saldo") && !eh_data(c);
    let livre = |r: &Regex| (0..cab.len()).find(|j| Some(*j) != tipo && acha(r, &cab[*j]));
    let k = Colunas {
        data: Some(i_data),
        valor: cab.iter().position(|c| eh_valor(c)),
        saldo: cab.iter().position(|c| eh_saldo(c)),
        cred: livre(regex!(r"^(credito|entrada|credit)")),
        deb: livre(regex!(r"^(debito|saida|debit)")),
        id: col(regex!(r"^identificador")),
        desc: (0..cab.len())
            .filter(|j| {
                let c = &cab[*j];
                Some(*j) != tipo
                    && !eh_data(c)
                    && !eh_valor(c)
                    && !eh_saldo(c)
                    && acha(
                        regex!(
                            r"descri|histor|lancamento|detalhe|memo|estabelecimento|titulo|title|transaction_type|favorecido"
                        ),
                        c,
                    )
            })
            .collect(),
        cartao: col(regex!(r"^(title|parcela|portador|final do cartao|numero do cartao|nome no cartao)")).is_some(),
        tipo,
    };
    (k.valor.or(k.cred).or(k.deb).is_some()).then_some(k)
}

/// Sem cabeçalho: a coluna das datas, a do valor e, se as contas baterem, a do saldo.
fn pelo_conteudo(rows: &[Vec<String>]) -> Option<Colunas> {
    let n = rows.iter().map(Vec::len).max()?;
    let cel = |r: &'_ Vec<String>, j: usize| r.get(j).cloned().unwrap_or_default();
    let i_data = (0..n)
        .map(|j| (rows.iter().filter(|r| data(&cel(r, j)).is_some()).count(), j))
        .filter(|x| x.0 * 2 >= rows.len() && x.0 > 0)
        .max_by_key(|x| (x.0, std::cmp::Reverse(x.1)))?
        .1;
    let boas: Vec<&Vec<String>> = rows.iter().filter(|r| data(&cel(r, i_data)).is_some()).collect();
    let dinheiro =
        |s: &str| acha(regex!(r"^[^0-9a-zA-Z]*(R\$)?[^0-9a-zA-Z]*[0-9.,]*[.,][0-9]{2}[ )-]*[DCdc]?$"), s.trim());
    let somas: Vec<usize> = (0..n)
        .filter(|j| {
            let cheias = boas.iter().filter(|r| !cel(r, *j).is_empty()).count();
            *j != i_data && cheias * 2 >= boas.len() && boas.iter().filter(|r| dinheiro(&cel(r, *j))).count() == cheias
        })
        .collect();
    let (v, saldo) = match somas[..] {
        [v] => (v, None),
        [v, s] => {
            // é saldo se cada linha é a de antes mais (ou menos, do mais novo para o mais velho) o valor
            let par: Vec<(f64, f64)> = boas.iter().map(|r| (valor(&cel(r, v)), valor(&cel(r, s)))).collect();
            let bate = |f: fn(&[(f64, f64)]) -> f64| par.windows(2).filter(|w| f(w).abs() < 0.005).count() * 2;
            let sobe = bate(|w| w[0].1 + w[1].0 - w[1].1);
            let desce = bate(|w| w[1].1 + w[0].0 - w[0].1);
            if par.len() < 2 || sobe.max(desce) < par.len() {
                return None;
            }
            (v, Some(s))
        }
        _ => return None,
    };
    let desc = (0..n).filter(|j| *j != i_data && *j != v && Some(*j) != saldo).collect();
    Some(Colunas { data: Some(i_data), valor: Some(v), saldo, desc, ..Colunas::default() })
}

/// Excel às vezes põe cada linha inteira entre aspas: tira a casca.
fn sem_casca(linhas: &[&str]) -> Vec<String> {
    let casca = |l: &str| l.len() > 2 && l.starts_with('"') && l.ends_with('"');
    let inteira = |l: &&&str| casca(l.trim()) && [';', '\t', ','].iter().all(|s| dividir(l.trim(), *s).len() == 1);
    if linhas.iter().filter(inteira).count() * 2 < linhas.len() {
        return linhas.iter().map(|l| (*l).to_owned()).collect();
    }
    linhas
        .iter()
        .map(|l| {
            let t = l.trim();
            if casca(t) { t[1..t.len() - 1].replace("\"\"", "\"") } else { t.to_owned() }
        })
        .collect()
}

/// `true` = entrada, `false` = saída; `None` = a coluna diz outra coisa ("Pix", "Boleto").
fn sentido(s: &str) -> Option<bool> {
    match sem_acento(s.trim()).as_str() {
        "c" | "cred" | "credito" | "credit" | "entrada" | "+" => Some(true),
        "d" | "deb" | "debito" | "debit" | "saida" | "-" => Some(false),
        _ => None,
    }
}

/// O que a descrição diz: `true` = entrou, `false` = saiu, `None` = não dá para saber.
pub(crate) fn pela_descricao(desc: &str) -> Option<bool> {
    let t = sem_acento(desc);
    let entrou =
        regex!(r"recebid|\bestorno|\breembolso|\bcashback|\bdeposito|\bcredito|\bsalario|\bentrada|\brendimento");
    let saiu = regex!(
        r"enviad|\bpag(amento|to|ou)?\b|\bcompra|\brecarga|\bboleto|\bretirada|\bdebito|\bsaque|\btarifa|\bcobranca|\bsaida"
    );
    if acha(entrou, &t) { Some(true) } else { acha(saiu, &t).then_some(false) }
}

/// O banco mandou tudo sem sinal: usa o saldo de cada linha ou, sem ele, o que a descrição diz.
fn acertar_sinais(l: &mut [Lida]) {
    if l.iter().any(|x| x.valor < 0.0) {
        return;
    }
    let saldos: Vec<f64> = l.iter().map(|x| x.saldo).collect();
    let desce = l.first().zip(l.last()).is_some_and(|(a, b)| a.data > b.data);
    for (i, x) in l.iter_mut().enumerate() {
        let antes = if desce { saldos.get(i + 1) } else { i.checked_sub(1).and_then(|k| saldos.get(k)) };
        let mudou = antes.map_or(f64::NAN, |a| saldos[i] - a);
        if (mudou + x.valor).abs() < 0.005 || (mudou.is_nan() && pela_descricao(&x.desc) == Some(false)) {
            x.valor = -x.valor;
        }
    }
}

#[must_use]
pub fn parse_csv(txt: &str) -> Extrato {
    let brutas: Vec<&str> =
        regex!(r"\r?\n|\r").split(txt).filter_map(Result::ok).filter(|l| !l.trim().is_empty()).collect();
    let brutas = sem_casca(&brutas);
    let dividida = |s: char| brutas.iter().map(|l| dividir(l, s)).collect::<Vec<_>>();
    let seps = [';', '\t', ',', '|'];
    // o separador certo é o que mostra um cabeçalho; sem cabeçalho, o que divide a maioria das linhas
    let com_cabecalho = seps.iter().find_map(|s| {
        let i = brutas.iter().take(60).position(|l| cabecalho(&dividir(l, *s)).is_some())?;
        let rows = dividida(*s);
        let k = cabecalho(&rows[i])?;
        Some((rows, i + 1, k))
    });
    let achado = com_cabecalho.or_else(|| {
        let s =
            seps.iter().find(|s| brutas.iter().filter(|l| dividir(l, **s).len() >= 3).count() * 2 >= brutas.len())?;
        let rows = dividida(*s);
        let k = pelo_conteudo(&rows)?;
        Some((rows, 0, k))
    });
    let Some((rows, pular, k)) = achado else {
        return Extrato { linhas: Vec::new(), saldo: None, ignoradas: 0, cartao: false, print: false };
    };
    let pega = |r: &[String], i: Option<usize>| i.and_then(|i| r.get(i)).map_or("", String::as_str).to_owned();
    let mut ignoradas = 0;
    let mut ultima: Option<String> = None;
    let mut todas: Vec<Lida> = Vec::new();
    for r in rows.iter().skip(pular) {
        let desc: Vec<&str> =
            k.desc.iter().filter_map(|i| r.get(*i)).filter(|s| !s.is_empty()).map(String::as_str).collect();
        let desc = desc.join(" · ");
        let (c_data, c_valor) = (pega(r, k.data), pega(r, k.valor));
        let mut v = valor(&c_valor);
        if v.is_nan() && (k.cred.is_some() || k.deb.is_some()) {
            v = round2(ou(valor(&pega(r, k.cred)), 0.0) - ou(valor(&pega(r, k.deb)), 0.0).abs());
        }
        match sentido(&pega(r, k.tipo)) {
            Some(true) => v = v.abs(),
            Some(false) => v = -v.abs(),
            None => {}
        }
        // a data vazia repete a da linha de cima (extratos agrupados por dia); "Total" não é lançamento
        let total = sem_acento(&desc).starts_with("total") || sem_acento(&c_data).starts_with("total");
        let dia = if c_data.is_empty() && !desc.is_empty() && !total { ultima.clone() } else { data(&c_data) };
        let vale = !v.is_nan() && v != 0.0;
        if dia.is_none() && vale && !total && !eh_saldo(&desc) && acha(regex!("[0-9]"), &c_data)
            || dia.is_some() && v.is_nan() && !c_valor.is_empty() && !eh_saldo(&desc)
        {
            ignoradas += 1;
        }
        if dia.is_none() {
            continue;
        }
        ultima.clone_from(&dia);
        todas.push(Lida {
            data: dia,
            desc,
            valor: v,
            saldo: if k.saldo.is_some() { valor(&pega(r, k.saldo)) } else { f64::NAN },
            id: Some(pega(r, k.id)).filter(|s| !s.is_empty()),
        });
    }
    let base: Vec<(&str, f64)> = if k.saldo.is_some() {
        todas.iter().map(|l| (l.data.as_deref().unwrap_or(""), l.saldo)).collect()
    } else {
        todas
            .iter()
            .filter(|l| eh_saldo(&l.desc) && !l.desc.to_lowercase().contains("anterior"))
            .map(|l| (l.data.as_deref().unwrap_or(""), l.valor))
            .collect()
    };
    let saldo = saldo_final(&base);
    todas.retain(|l| !eh_saldo(&l.desc) && !l.valor.is_nan() && l.valor != 0.0);
    if k.cred.is_none() && k.deb.is_none() && k.tipo.is_none() && !k.cartao {
        acertar_sinais(&mut todas);
    }
    let linhas = todas
        .into_iter()
        .map(|l| LinhaLida { data: l.data.unwrap_or_default(), desc: l.desc, valor: centavos(l.valor), fitid: l.id })
        .collect();
    Extrato { linhas, saldo, ignoradas, cartao: k.cartao, print: false }
}

/// Lê o arquivo do banco (OFX ou CSV) como veio do disco.
///
/// # Errors
/// O que dizer à pessoa quando o arquivo não é um extrato que dê para importar.
pub fn ler_extrato(bytes: &[u8]) -> Result<Extrato, String> {
    if bytes.starts_with(b"PK") || bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return Err("Este arquivo é uma planilha do Excel. Abra no Excel, use “Salvar como” e escolha CSV; ou baixe \
                    o extrato em OFX ou CSV no site do banco."
            .into());
    }
    if bytes.starts_with(b"%PDF") {
        return Err("Este arquivo é um PDF. Baixe o extrato em OFX ou CSV no site do banco ou, se ele não \
                    tiver, tire um print da tela com os lançamentos."
            .into());
    }
    let txt = crate::texto::ler_texto(bytes);
    let ex = if txt.to_uppercase().contains("<OFX>") {
        if contas_do_ofx(&txt) > 1 {
            return Err("Este arquivo tem mais de uma conta. Baixe o extrato de uma conta por vez.".into());
        }
        parse_ofx(&txt)
    } else {
        parse_csv(&txt)
    };
    if ex.cartao {
        return Err("Este arquivo é a fatura de um cartão, não o extrato da conta. As compras do cartão entram em \
                    Meus Bancos › Cartões."
            .into());
    }
    if ex.linhas.is_empty() {
        return Err(if txt.trim().is_empty() {
            "O arquivo está vazio.".into()
        } else {
            "Não reconheci as colunas deste arquivo. Ele precisa ter data, descrição e valor (ou entrada e saída). \
             Se o banco oferecer, baixe em OFX."
                .to_owned()
        });
    }
    Ok(ex)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// (data, valor em centavos) de cada linha.
    fn ler(txt: &str) -> Vec<(String, i64)> {
        parse_csv(txt).linhas.into_iter().map(|l| (l.data[5..].to_owned(), l.valor.0)).collect()
    }

    fn espera(v: &[(&str, i64)]) -> Vec<(String, i64)> {
        v.iter().map(|x| (x.0.to_owned(), x.1)).collect()
    }

    #[test]
    fn assert_do_original() {
        // console.assert da linha 6894
        assert_eq!(super::parse_csv("Data;Descrição;Valor\n10/12/2026;Aluguel;-1.500,00").linhas.len(), 1);
    }

    #[test]
    fn mercado_pago_em_ingles_com_resumo_em_cima() {
        let e = parse_csv(
            "INITIAL_BALANCE;CREDITS;DEBITS;FINAL_BALANCE\n100,00;50,00;-30,00;120,00\n\n\
             RELEASE_DATE;TRANSACTION_TYPE;REFERENCE_ID;TRANSACTION_NET_AMOUNT;PARTIAL_BALANCE\n\
             01-12-2026;Pix recebido Ana;1234567890;50,00;150,00\n02-12-2026;Pagamento Luz;1234567891;-30,00;120,00",
        );
        let v: Vec<_> = e.linhas.iter().map(|l| (l.desc.as_str(), l.valor.0)).collect();
        assert_eq!(v, [("Pix recebido Ana", 5_000), ("Pagamento Luz", -3_000)]);
        assert_eq!(e.saldo.unwrap().valor.0, 12_000);
    }

    #[test]
    fn entrada_e_saida_em_colunas_ou_por_tipo() {
        let certo = espera(&[("12-01", 10_000), ("12-02", -2_550)]);
        assert_eq!(
            ler("Extrato\nData Lançamento,Data Contábil,Título,Descrição,Entrada(R$),Saída(R$),Saldo do Dia(R$)\n\
                 01/12/2026,01/12/2026,Pix,Ana,100.00,0.00,100.00\n02/12/2026,02/12/2026,Compra,Padaria,0.00,25.50,74.50"),
            certo
        );
        assert_eq!(
            ler("\"Conta\";\"Data_Mov\";\"Nr_Doc\";\"Historico\";\"Valor\";\"Deb_Cred\"\n\
                 \"1\";\"20261201\";\"9\";\"CRED PIX\";\"100.00\";\"C\"\n\"1\";\"20261202\";\"8\";\"PADARIA\";\"25.50\";\"D\""),
            certo
        );
        assert_eq!(
            ler("\"Data\",\"Lançamento\",\"Detalhes\",\"N° documento\",\"Valor\",\"Tipo Lançamento\"\n\
                 \"00/00/0000\",\"Saldo Anterior\",\"\",\"\",\"0,00\",\"\"\n\"01/12/2026\",\"Pix\",\"Ana\",\"7\",\"100,00\",\"Entrada\"\n\
                 \"02/12/2026\",\"Compra\",\"Padaria\",\"8\",\"-25,50\",\"Saída\""),
            certo
        );
    }

    #[test]
    fn sem_cabecalho_com_o_saldo_no_fim() {
        let txt =
            "01/12/2026;Pix Ana;100,00;1.100,00\n02/12/2026;Padaria;-25,50;1.074,50\n03/12/2026;Luz;-74,50;1.000,00";
        assert_eq!(ler(txt), espera(&[("12-01", 10_000), ("12-02", -2_550), ("12-03", -7_450)]));
        // duas colunas de dinheiro que não se explicam: melhor não ler do que trocar o valor
        assert_eq!(ler("01/12/2026;Pix;10,00;5,00\n02/12/2026;Luz;7,00;9,00\n03/12/2026;Gás;1,00;2,00"), []);
    }

    #[test]
    fn valores_datas_e_aspas_dificeis() {
        let txt = "Data;Descrição;Valor\n1/12/2026;TV 32\" Loja;50,00-\n2/12/2026;Curso;\u{2212}1.234,56\n\
                   3/12/2026;Venda;1,500.00\n31/02/2026;Data que não existe;10,00\n;Mesmo dia;-5,00\n;Total;100,00";
        assert_eq!(ler(txt), espera(&[("12-01", -5_000), ("12-02", -123_456), ("12-03", 150_000), ("12-03", -500)]));
        assert_eq!(parse_csv(txt).ignoradas, 1);
        assert_eq!(ler("\"Data,Descrição,Valor\"\n\"01/12/2026,Pix,\"\"-10,50\"\"\""), espera(&[("12-01", -1_050)]));
    }

    #[test]
    fn sem_sinal_usa_o_saldo_ou_a_descricao() {
        let txt = "Data;Histórico;Valor;Saldo\n01/12/2026;Depósito;100,00;100,00\n02/12/2026;Ana;30,00;70,00";
        assert_eq!(ler(txt), espera(&[("12-01", 10_000), ("12-02", -3_000)]));
        let txt = "Data;Histórico;Valor\n01/12/2026;Pix recebido;100,00\n02/12/2026;Pix enviado Ana;30,00";
        assert_eq!(ler(txt), espera(&[("12-01", 10_000), ("12-02", -3_000)]));
    }

    #[test]
    fn arquivo_que_nao_e_extrato_diz_por_que() {
        let erro = |b: &[u8]| ler_extrato(b).unwrap_err();
        assert!(erro(b"PK\x03\x04").contains("Excel"));
        assert!(erro(b"%PDF-1.7").contains("PDF"));
        assert!(erro(b"date,title,amount\n2026-12-01,Uber,12.50").contains("fatura de um cart"));
        assert!(erro(b"nome,idade\nAna,30").contains("colunas"));
        assert!(erro(b"  ").contains("vazio"));
        let utf16: Vec<u8> =
            "\u{feff}Data;Descrição;Valor\n01/12/2026;Pão;-5,00".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(ler_extrato(&utf16).unwrap().linhas[0].desc, "Pão");
        let duas = b"<OFX><ACCTID>1</ACCTID><ACCTID>2</ACCTID></OFX>";
        assert!(erro(duas).contains("mais de uma conta"));
    }
}
