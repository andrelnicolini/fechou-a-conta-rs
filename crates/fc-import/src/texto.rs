//! Texto de arquivos: decodificação (`lerTexto`) e o leitor genérico de documentos em texto
//! (`tipoPorTexto` e `dadosDoTexto`), que serve para o texto do PDF e para o do OCR.

use chrono::NaiveDate;
use fancy_regex::Regex;
use fc_core::regras::categorizacao::sem_acento;

use crate::boleto::{confere, ler_boleto, linha_digitavel};
use crate::comum::{
    Documento, Item, acha, acha_chave, captura, centavos, cnpj_valido, cpf_valido, fatia, num, ou, parse_valor, regex,
    round2, so_digitos,
};
use crate::cupom::parse_cupom_texto;

/// `lerTexto`: UTF-8 (sem BOM) e, se não for UTF-8 válido, windows-1252 (extratos de bancos brasileiros).
#[must_use]
pub fn ler_texto(bytes: &[u8]) -> String {
    // "Texto Unicode" do Excel e de alguns bancos
    for (marca, enc) in [(b"\xff\xfe", encoding_rs::UTF_16LE), (b"\xfe\xff", encoding_rs::UTF_16BE)] {
        if bytes.starts_with(marca) {
            return enc.decode_with_bom_removal(bytes).0.into_owned();
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.strip_prefix('\u{feff}').unwrap_or(s).to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// Qual documento é, pelo texto. A chave de acesso, quando existe, decide pelo modelo.
#[must_use]
pub fn tipo_por_texto(t: &str, chave: &str) -> &'static str {
    if !chave.is_empty() {
        return match fatia(chave, 20, 22).as_str() {
            "55" => "NF-e",
            "65" => "NFC-e",
            "57" | "67" => "CT-e",
            "62" | "66" => "Fatura", // internet/telefone e energia elétrica
            _ => "Nota",
        };
    }
    let tt = sem_acento(t);
    let tem = |r: &Regex| acha(r, &tt);
    if tem(regex!(
        r"darf|receitas federais|documento de arrecadacao|guia da previdencia|\bgps\b|\bgare\b|\bdare\b|guia de recolhimento"
    )) {
        "Guia"
    } else if tem(regex!(r"dacte|conhecimento de transporte")) {
        "CT-e"
    } else if tem(regex!(r"consumidor eletronica|\bnfc-?e\b")) {
        "NFC-e"
    } else if tem(regex!(r"danfe|documento auxiliar da nota fiscal eletronica")) {
        "NF-e"
    } else if tem(regex!(
        r"\bnfs-?e\b|nota fiscal (eletronica )?de servicos?\b(?! de (tele)?comunica)|prestador (de|dos) servicos?"
    )) {
        "NFS-e"
    } else if tem(regex!(r"\brecibo\b(?! d[eo] (pagador|sacado))")) {
        "Recibo"
    } else if tem(regex!(r"fatura|conta de (luz|energia|agua|gas)|energia eletrica|saneamento|telefonia|internet|kwh"))
    {
        "Fatura"
    } else if !linha_digitavel(t).is_empty()
        || tem(regex!(r"beneficiario|cedente|ficha de compensacao|linha digitavel"))
    {
        "Boleto"
    } else {
        "Nota"
    }
}

// ---- ajudantes de texto ----

const RE_DIN: &str = r"(?:R\$\s*)?(\d{1,3}(?:\.\d{3})+,\d{2}|\d+,\d{2})(?!\d)";
const RE_DATA: &str = r"(\d{2})[/.-](\d{2})[/.-](\d{4})";
const MESES_EXT: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "marco",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

fn iso_data(d: &str, m: &str, a: &str) -> String {
    let (d, m, a) = (num(d), num(m), num(a));
    if (1.0..=12.0).contains(&m) && (1.0..=31.0).contains(&d) && a > 1990.0 && a < 2100.0 {
        format!("{a}-{m:02}-{d:02}")
    } else {
        String::new()
    }
}

fn limpar_ocr(t: &str) -> String {
    let t = t.replace('\r', "");
    let t = regex!(r"(?<=\d)[oO](?=[\d,.])").replace_all(&t, "0");
    regex!(r"(?<=\d) ?, ?(?=\d{2}\b)").replace_all(&t, ",").into_owned()
}

fn linhas_de(t: &str) -> Vec<String> {
    t.split('\n').map(|l| regex!(r"[ \t]+").replace_all(l, " ").trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

/// O que vem depois do rótulo: o resto da linha e as duas linhas seguintes.
fn depois_do_rotulo(linhas: &[String], i: usize, fim: usize) -> [&str; 3] {
    let prox = |k: usize| linhas.get(k).map_or("", String::as_str);
    [&linhas[i][fim..], prox(i + 1), prox(i + 2)]
}

/// Valor logo depois de um rótulo: na mesma linha ou nas duas seguintes.
fn dinheiro_apos(linhas: &[String], r: &Regex, maior: bool) -> f64 {
    for i in 0..linhas.len() {
        let Some(m) = r.find(linhas[i].as_str()).ok().flatten() else { continue };
        for resto in depois_do_rotulo(linhas, i, m.end()) {
            let vs: Vec<f64> = regex!(RE_DIN)
                .captures_iter(resto)
                .filter_map(Result::ok)
                .map(|c| parse_valor(&c[1]))
                .filter(|v| *v > 0.0)
                .collect();
            if !vs.is_empty() {
                return if maior { vs.iter().copied().fold(f64::MIN, f64::max) } else { vs[0] };
            }
        }
    }
    0.0
}

fn datas_em(t: &str) -> impl Iterator<Item = String> + '_ {
    regex!(RE_DATA).captures_iter(t).filter_map(Result::ok).map(|c| iso_data(&c[1], &c[2], &c[3]))
}

fn data_apos(linhas: &[String], r: &Regex, fora: &str) -> String {
    for i in 0..linhas.len() {
        let Some(m) = r.find(linhas[i].as_str()).ok().flatten() else { continue };
        for resto in depois_do_rotulo(linhas, i, m.end()) {
            if let Some(iso) = datas_em(resto).find(|iso| !iso.is_empty() && iso != fora) {
                return iso;
            }
        }
    }
    String::new()
}

fn datas_de(t: &str) -> Vec<String> {
    datas_em(t).filter(|d| !d.is_empty()).collect()
}

fn data_extenso(t: &str) -> String {
    let r = regex!(
        r"(\d{1,2})\s+de\s+(janeiro|fevereiro|marco|abril|maio|junho|julho|agosto|setembro|outubro|novembro|dezembro)\s+de\s+(\d{4})"
    );
    r.captures(sem_acento(t).as_str()).ok().flatten().map_or(String::new(), |c| {
        let mes = MESES_EXT.iter().position(|m| *m == &c[2]).map_or(0, |p| p + 1);
        iso_data(&c[1], &mes.to_string(), &c[3])
    })
}

/// CPFs e CNPJs válidos do texto, na ordem em que aparecem.
fn docs_de(t: &str) -> Vec<String> {
    regex!(r"\d{2}\.?\d{3}\.?\d{3}\s?/?\s?\d{4}\s?-?\s?\d{2}|\d{3}\.?\d{3}\.?\d{3}\s?-?\s?\d{2}")
        .find_iter(t)
        .filter_map(Result::ok)
        .map(|m| so_digitos(m.as_str()))
        .filter(|d| if d.len() == 14 { cnpj_valido(d) } else { d.len() == 11 && cpf_valido(d) })
        .collect()
}

fn ruido_nome(l: &str) -> bool {
    acha(
        regex!(
            r"(?i)^(danfe|dacte|documento auxiliar|recebemos|identifica|nota fiscal|nf-?e|nfs-?e|ct-?e|consulta|governo|secretaria|prefeitura|chave|protocolo|emiss|data|serie|s[ée]rie|cnpj|cpf|inscri|endere|rua |av\.?|avenida|bairro|cep|fone|tel(efone)?\b|p[áa]gina|folha|via|\d)"
        ),
        l,
    )
}

fn tres_letras(l: &str) -> bool {
    acha(regex!(r"(?i)[a-z]{3}"), l)
}

fn sem_pontuacao_final(s: &str) -> String {
    // "Fulano - CPF ...": depois de cortar o documento sobra "Fulano - " (com espaço no fim)
    regex!(r"[\s:\-–|]+$").replace(s, "").into_owned()
}

/// Emitente: o nome que vem antes (ou na mesma linha) do CNPJ/CPF.
fn nome_antes_doc(linhas: &[String], doc: &str) -> String {
    let Some(i) = linhas.iter().position(|l| so_digitos(l).contains(doc)) else { return String::new() };
    let antes = regex!(r"(?i)CNPJ|CPF").split(&linhas[i]).next().and_then(Result::ok).unwrap_or_default();
    let mesma = sem_pontuacao_final(antes).trim().to_owned();
    if mesma.chars().count() > 3 && !ruido_nome(&mesma) && tres_letras(&mesma) {
        return mesma;
    }
    (i.saturating_sub(4)..i)
        .rev()
        .map(|k| &linhas[k])
        .find(|l| !ruido_nome(l) && tres_letras(l) && l.chars().count() < 80)
        .cloned()
        .unwrap_or_default()
}

fn depois_de(linhas: &[String], r: &Regex) -> String {
    for l in linhas {
        if let Some(v) = captura(r, l, 1).filter(|v| !v.trim().is_empty()) {
            let v = regex!(r"(?i)\s*(CNPJ|CPF)\b.*$").replace(v, "");
            let v = regex!(r"\s*[\d./-]{11,}\s*$").replace(&v, "");
            return sem_pontuacao_final(&v).trim().to_owned();
        }
    }
    String::new()
}

fn vazio(s: Option<&String>) -> bool {
    s.is_none_or(String::is_empty)
}

/// `dadosDoTexto`: os dados de cada tipo de documento a partir do texto. `hoje` decide a data do boleto.
#[must_use]
#[allow(clippy::too_many_lines, reason = "porte linha a linha do original, mais fácil de conferir inteiro")]
pub fn dados_do_texto(tipo: &str, texto: &str, hoje: NaiveDate) -> Documento {
    let t = limpar_ocr(texto);
    let ll = linhas_de(&t);
    let chave = acha_chave(&t);
    let docs = docs_de(&t);
    let mut d = Documento::default();
    let mut total = 0.0;
    if !chave.is_empty() {
        d.chave = Some(chave.clone());
        d.cnpj = Some(chave[6..20].to_owned());
        d.numero = Some(num(&chave[25..34]).to_string());
    }
    let linha = linha_digitavel(&t);
    // com um número lido errado, o valor e a data da linha também sairiam errados: valem os impressos
    let bol = if confere(&linha) { ler_boleto(&linha, hoje) } else { None };
    let bol_valor = bol.as_ref().and_then(|b| b.valor).map_or(0.0, fc_core::dinheiro::Centavos::reais);
    let bol_venc = bol.as_ref().and_then(|b| b.venc.clone()).unwrap_or_default();
    let ou_s = |a: String, b: String| if a.is_empty() { b } else { a };
    let corrido = t.replace('\n', " ");
    match tipo {
        "NFC-e" => {
            if let Some(c) = parse_cupom_texto(&t) {
                total = c.total.map_or(0.0, fc_core::dinheiro::Centavos::reais);
                let chave_c = c.chave.clone().unwrap_or_default();
                d = Documento { numero: d.numero, ..c };
                d.chave = Some(ou_s(chave.clone(), chave_c));
                d.total = None;
            }
        }
        "NF-e" => {
            d.loja = Some(
                captura(regex!(r"(?i)RECEBEMOS DE\s+(.+?)\s+OS PRODUTOS"), &corrido, 1).unwrap_or_default().to_owned(),
            );
            let data = data_apos(&ll, regex!(r"(?i)DATA (DA|DE) EMISS[ÃA]O"), "");
            total = dinheiro_apos(&ll, regex!(r"(?i)VALOR TOTAL DA NOTA"), true);
            d.venc = Some(data_apos(&ll, regex!(r"(?i)FATURA|DUPLICATA|VENCIMENTO|VENC\."), &data));
            d.data = Some(data);
            let r = regex!(
                r"^(\S{1,20})\s+(.+?)\s+(\d{8})\s+(\d{2,4})\s+(\d{4})\s+([A-Za-z]{1,6}\.?)\s+([\d.,]+)\s+([\d.,]+)\s+(\d{1,3}(?:\.\d{3})*,\d{2})\b"
            );
            for l in &ll {
                if let Some(m) = r.captures(l.as_str()).ok().flatten() {
                    d.itens.push(Item {
                        desc: m[2].to_owned(),
                        qtd: ou(parse_valor(&m[7]), 1.0),
                        un: Some(m[6].to_owned()),
                        valor: centavos(round2(parse_valor(&m[9]))),
                    });
                }
            }
        }
        "CT-e" => {
            total = dinheiro_apos(
                &ll,
                regex!(r"(?i)VALOR TOTAL D[AO] (PRESTA[ÇC][ÃA]O|SERVI[ÇC]O)|VALOR A RECEBER"),
                false,
            );
            d.data = Some(data_apos(&ll, regex!(r"(?i)EMISS[ÃA]O"), ""));
            let o = depois_de(&ll, regex!(r"(?i)ORIGEM D[AO] PRESTA[ÇC][ÃA]O\s*:?\s*(.+)"));
            let de = depois_de(&ll, regex!(r"(?i)DESTINO D[AO] PRESTA[ÇC][ÃA]O\s*:?\s*(.+)"));
            if !o.is_empty() || !de.is_empty() {
                d.obs = Some(format!("Transporte {} → {}", ou_s(o, "?".into()), ou_s(de, "?".into())));
            }
        }
        "NFS-e" => {
            let bloco = match ll.iter().position(|l| acha(regex!(r"(?i)PRESTADOR"), l)) {
                Some(i) => &ll[i..(i + 12).min(ll.len())],
                None => &ll[..],
            };
            d.loja =
                Some(depois_de(bloco, regex!(r"(?i)(?:RAZ[ÃA]O SOCIAL|NOME(?:\s*/\s*RAZ[ÃA]O SOCIAL)?)\s*:?\s*(.+)")));
            if let Some(dp) = docs_de(&bloco.join("\n")).into_iter().next() {
                d.cnpj = Some(dp);
            }
            total = ou(
                dinheiro_apos(&ll, regex!(r"(?i)VALOR L[ÍI]QUIDO"), false),
                dinheiro_apos(&ll, regex!(r"(?i)VALOR (TOTAL )?(DOS? )?SERVI[ÇC]OS?|VALOR DA NOTA|VALOR TOTAL"), false),
            );
            d.numero = Some(
                captura(regex!(r"(?i)N[ÚU]MERO (?:DA )?(?:NFS-?E|NOTA)\s*:?\s*(\d+)"), &t, 1)
                    .unwrap_or_default()
                    .to_owned(),
            );
            d.data = Some(data_apos(&ll, regex!(r"(?i)EMISS[ÃA]O|COMPET[ÊE]NCIA"), ""));
            if let Some(cv) = captura(regex!(r"(?i)C[ÓO]DIGO DE VERIFICA[ÇC][ÃA]O\s*:?\s*([A-Z0-9-]{4,})"), &t, 1) {
                d.chave = Some(format!("NFSe-{}-{cv}", d.cnpj.as_deref().unwrap_or("")));
            }
        }
        "Guia" => {
            let tt = sem_acento(&t);
            d.loja = Some(
                if acha(regex!(r"simples nacional"), &tt) {
                    "Simples Nacional (DAS)"
                } else if acha(regex!(r"previdencia|\bgps\b"), &tt) {
                    "INSS (GPS)"
                } else if acha(regex!(r"darf|receitas federais"), &tt) {
                    "Receita Federal (DARF)"
                } else {
                    "Guia de imposto"
                }
                .to_owned(),
            );
            total = ou(dinheiro_apos(&ll, regex!(r"(?i)VALOR TOTAL|TOTAL A (PAGAR|RECOLHER)"), false), bol_valor);
            d.venc = Some(ou_s(
                data_apos(&ll, regex!(r"(?i)VENCIMENTO|PAGAR (ESTE DOCUMENTO )?AT[ÉE]|DATA LIMITE"), ""),
                bol_venc,
            ));
            d.data = Some(data_apos(&ll, regex!(r"(?i)PER[ÍI]ODO DE APURA[ÇC][ÃA]O|COMPET[ÊE]NCIA"), ""));
            let cod = captura(regex!(r"(?i)C[ÓO]DIGO DA RECEITA\s*:?\s*(\d{4})"), &t, 1);
            let numero = captura(regex!(r"(?i)N[ÚU]MERO DO DOCUMENTO\s*:?\s*([\d.\-/]{6,})"), &t, 1);
            d.numero = Some(numero.unwrap_or_default().to_owned());
            let partes: Vec<String> = [
                cod.map(|c| format!("Código da receita {c}")),
                (!linha.is_empty()).then(|| format!("Linha digitável {linha}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            d.obs = Some(partes.join(" · "));
            if numero.is_some() || !linha.is_empty() {
                d.chave = Some(format!("GUIA-{}", ou_s(so_digitos(numero.unwrap_or_default()), linha.clone())));
            }
            d.cnpj = Some(docs.first().cloned().unwrap_or_default()); // contribuinte (quem paga)
        }
        "Boleto" | "Fatura" => {
            d.loja = Some(depois_de(&ll, regex!(r"(?i)(?:BENEFICI[ÁA]RIO|CEDENTE)\s*:?\s*(.+)")));
            total = ou(
                bol_valor,
                dinheiro_apos(&ll, regex!(r"(?i)TOTAL A PAGAR|VALOR (DO DOCUMENTO|COBRADO|A PAGAR|TOTAL)"), false),
            );
            // a data impressa vale mais: o fator do código de barras é ambíguo
            let rot = regex!(r"(?i)VENCIMENTO");
            let (venc, emissao) = (data_apos(&ll, rot, ""), data_apos(&ll, regex!(r"(?i)EMISS[ÃA]O"), ""));
            // com os dois rótulos na mesma linha, a primeira data pode ser a da emissão
            let outra = if venc == emissao { data_apos(&ll, rot, &emissao) } else { String::new() };
            d.venc = Some(ou_s(if outra > venc { outra } else { venc }, bol_venc));
            if !linha.is_empty() {
                d.chave = Some(format!("BOL-{linha}"));
                d.obs = Some(format!("Linha digitável {linha}"));
            }
        }
        "Recibo" => {
            let primeiro_din =
                regex!(RE_DIN).captures(corrido.as_str()).ok().flatten().map_or(f64::NAN, |c| parse_valor(&c[1]));
            total = ou(ou(dinheiro_apos(&ll, regex!(r"(?i)IMPORT[ÂA]NCIA|QUANTIA|VALOR"), false), primeiro_din), 0.0);
            let referente = captura(regex!(r"(?i)REFERENTE\s+(.+?)(?:\.\s|,\s*(?:PARA|PELO|PELA)\b|$)"), &corrido, 1);
            let pagador = captura(
                regex!(
                    r"(?i)RECEBI(?:EMOS)?\s+D[EOA]S?\s+(.+?)(?:,|\s+A\s+IMPORT|\s+A\s+QUANTIA|\s+INSCRIT|\s+CPF|\s+CNPJ|\s+O\s+VALOR)"
                ),
                &corrido,
                1,
            );
            let partes: Vec<String> = [
                referente.filter(|r| !r.is_empty()).map(|r| format!("Referente {}", r.trim())),
                pagador.filter(|p| !p.is_empty()).map(|p| format!("Pago por {}", p.trim())),
            ]
            .into_iter()
            .flatten()
            .collect();
            d.obs = Some(partes.join(" · "));
            d.loja = Some(depois_de(&ll, regex!(r"(?i)(?:EMITENTE|RECEBEDOR|FAVORECIDO|PRESTADOR)\s*:?\s*(.+)")));
            if let Some(ult) = docs.last() {
                d.cnpj = Some(ult.clone()); // quem assina o recibo costuma vir por último, com o CPF/CNPJ
                if vazio(d.loja.as_ref()) {
                    d.loja = Some(nome_antes_doc(&ll, ult));
                }
            }
            d.data = Some(ou_s(data_extenso(&t), datas_de(&t).pop().unwrap_or_default()));
        }
        _ => {}
    }
    // o que faltou: regras gerais
    if vazio(d.cnpj.as_ref())
        && tipo != "Recibo"
        && let Some(p) = docs.first()
    {
        d.cnpj = Some(p.clone());
    }
    if vazio(d.loja.as_ref())
        && let Some(c) = d.cnpj.clone().filter(|c| !c.is_empty())
    {
        d.loja = Some(nome_antes_doc(&ll, &c));
    }
    if vazio(d.data.as_ref()) {
        d.data = Some(ou_s(
            data_apos(&ll, regex!(r"(?i)EMISS[ÃA]O|DATA"), ""),
            datas_de(&t).into_iter().next().unwrap_or_default(),
        ));
    }
    if total == 0.0 || total.is_nan() {
        total = dinheiro_apos(&ll, regex!(r"(?i)VALOR A PAGAR|TOTAL A PAGAR|VALOR TOTAL|TOTAL GERAL|\bTOTAL\b"), true);
    }
    d.total = Some(centavos(round2(ou(total, 0.0))));
    d
}
