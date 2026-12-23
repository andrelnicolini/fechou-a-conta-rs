//! Cupom fiscal em texto (DANFE NFC-e impresso, PDF ou página da SEFAZ de qualquer estado), igual a `parseCupomTexto`.

use crate::comum::{Documento, Item, acha, captura, centavos, num, ou, parse_valor, regex, round2, so_digitos, soma};

fn val(s: &str) -> f64 {
    ou(parse_valor(s), 0.0)
}

/// Quantidade tem 3 casas ("0,515" kg): ponto de milhar sai, vírgula vira ponto.
pub(crate) fn qtd(s: &str) -> f64 {
    let sem_milhar = regex!(r"\.(?=\d{3}(\D|$))").replace_all(s, "");
    ou(num(&sem_milhar.replacen(',', ".", 1)), 0.0)
}

#[must_use]
#[allow(clippy::too_many_lines, reason = "porte linha a linha do original, mais fácil de conferir inteiro")]
pub fn parse_cupom_texto(txt: &str) -> Option<Documento> {
    let linhas: Vec<String> = txt
        .split('\n')
        .map(|l| regex!(r"\s+").replace_all(l, " ").trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect();
    let tudo = linhas.join("\n");
    let i_c = linhas.iter().position(|l| acha(regex!(r"(?i)CNPJ\s*:?\s*\d{2}\.?\d{3}\.?\d{3}/?\d{4}-?\d{2}"), l))?;
    let cnpj = so_digitos(captura(regex!(r"(?i)CNPJ\s*:?\s*([\d./-]{14,18})"), &linhas[i_c], 1).unwrap_or_default());
    let ruido = regex!(
        r"(?i)^(CONSULTA|DANFE|DOCUMENTO AUXILIAR|GOVERNO|SECRETARIA|NOTA FISCAL|NFC-?e|IMPRESS|\d{2}/\d{2}/\d{4})"
    );
    let mut loja =
        regex!(r"(?i)CNPJ").split(&linhas[i_c]).next().and_then(Result::ok).unwrap_or_default().trim().to_owned();
    let mut i = i_c;
    while loja.is_empty() && i > 0 && i + 3 > i_c {
        i -= 1;
        if !acha(ruido, &linhas[i]) {
            loja.clone_from(&linhas[i]);
        }
    }
    let end = linhas
        .get(i_c + 1)
        .filter(|l| l.contains(',') && !acha(regex!(r"(?i)CNPJ|CPF"), l))
        .cloned()
        .unwrap_or_default();
    let cidade = if end.is_empty() {
        String::new()
    } else {
        let partes: Vec<&str> = end.split(',').collect();
        partes[partes.len().saturating_sub(2)..].iter().map(|x| x.trim()).collect::<Vec<_>>().join("/")
    };
    let em = regex!(r"(?i)Emiss[aã]o\s*:?\s*(\d{2})/(\d{2})/(\d{4})")
        .captures(tudo.as_str())
        .ok()
        .flatten()
        .or_else(|| regex!(r"(\d{2})/(\d{2})/(\d{4})\s+\d{2}:\d{2}").captures(tudo.as_str()).ok().flatten());
    let data = em.map_or(String::new(), |m| format!("{}-{}-{}", &m[3], &m[2], &m[1]));
    let chave: String = regex!(r"\d{4}(?:\s?\d{4}){10}")
        .find(tudo.as_str())
        .ok()
        .flatten()
        .map_or(String::new(), |m| m.as_str().chars().filter(|c| !c.is_whitespace()).collect());
    let pega = |r: &fancy_regex::Regex| captura(r, &tudo, 1).map_or(0.0, val);
    let total = ou(
        pega(regex!(r"(?i)Valor\s+a\s+pagar\s*R?\$?\s*:?\s*([\d.]+,\d{2})")),
        pega(regex!(r"(?i)Valor\s+total\s*(?:R\$)?\s*:?\s*([\d.]+,\d{2})")),
    );

    // itens: do cabeçalho da tabela até o "Valor total"
    let i_i = linhas.iter().position(|l| acha(regex!(r"(?i)Descri"), l) && acha(regex!(r"(?i)Qt"), l));
    let depois = i_i.map_or(0, |i| i + 1);
    let i_f = linhas
        .iter()
        .enumerate()
        .position(|(j, l)| j >= depois && acha(regex!(r"(?i)^(Valor\s+total|Qtd\.?\s+total|Valor\s+a\s+pagar)"), l));
    let regiao = if let Some(ii) = i_i {
        linhas[ii + 1..i_f.filter(|f| *f > ii).unwrap_or(linhas.len())].join(" ")
    } else {
        // correção (docs/paridade.md): sem cabeçalho de tabela, o original lia o cupom inteiro e o primeiro item
        // engolia loja, endereço e títulos; aqui os itens começam depois do último título/endereço e vão até o total
        {
            let fim = i_f.unwrap_or(linhas.len());
            let ini = (i_c + 1..fim)
                .filter(|j| {
                    acha(ruido, &linhas[*j])
                        || linhas[*j] == end
                        || acha(regex!(r"(?i)CNPJ|CPF|Documento Auxiliar"), &linhas[*j])
                })
                .max()
                .map_or(i_c + 1, |j| j + 1);
            linhas[ini.min(fim)..fim].join(" ")
        }
    };
    let mut itens: Vec<Item> = Vec::new();
    let mut fim = 0;
    let re_item = regex!(
        r"(?:^|\s)(?:(\d{1,14})\s+)?(.+?)\s+(\d+(?:[.,]\d+)?)\s+([A-Za-z]{1,6})\s+(?:[Xx]\s+)?(\d+(?:[.,]\d+)?)\s+(\d{1,3}(?:\.\d{3})*,\d{2})(?=\s|$)"
    );
    for m in re_item.captures_iter(regiao.as_str()).filter_map(Result::ok) {
        let inteiro = m.get(0).expect("grupo 0");
        let sobra = regiao[fim..inteiro.start()].trim();
        if !sobra.is_empty()
            && let Some(ult) = itens.last_mut()
        {
            ult.desc.push(' ');
            ult.desc.push_str(sobra); // descrição que quebrou de linha
        }
        itens.push(Item {
            desc: m[2].trim().to_owned(),
            qtd: ou(qtd(&m[3]), 1.0),
            un: Some(m[4].to_uppercase()),
            valor: centavos(round2(val(&m[6]))),
        });
        fim = inteiro.end();
    }
    if let Some(ult) = itens.last_mut() {
        let sobra = regiao[fim..].trim();
        if !sobra.is_empty() && sobra.chars().count() < 40 && !acha(regex!(r"\d+,\d{2}"), sobra) {
            ult.desc.push(' ');
            ult.desc.push_str(sobra);
        }
    }
    // modelo da página nacional em texto: "ARROZ (Código: 123) Qtde.:1 UN: UN Vl. Unit.: 5,25 Vl. Total 5,25"
    if itens.is_empty() {
        let corrido = tudo.replace('\n', " ");
        let r = regex!(
            r"(?i)([^()]{2,80}?)\s*\(C[oó]digo:\s*\S+\s*\)\s*Qtde\.?:\s*([\d.,]+)\s*UN:\s*(\S+)\s*Vl\.\s*Unit\.?:\s*[\d.,]+\s*Vl\.\s*Total\s*([\d.,]+)"
        );
        for m in r.captures_iter(corrido.as_str()).filter_map(Result::ok) {
            itens.push(Item {
                desc: m[1].trim().to_owned(),
                qtd: ou(qtd(&m[2]), 1.0),
                un: Some(m[3].to_owned()),
                valor: centavos(round2(val(&m[4]))),
            });
        }
    }
    let total = if total == 0.0 { soma(&itens) } else { centavos(round2(total)) };
    Some(Documento {
        loja: Some(loja),
        cnpj: Some(cnpj),
        cidade: Some(cidade),
        itens,
        data: Some(data),
        total: Some(total),
        chave: Some(if chave.len() == 44 { chave } else { String::new() }),
        ..Documento::default()
    })
}
