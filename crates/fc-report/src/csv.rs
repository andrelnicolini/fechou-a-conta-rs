//! Planilhas CSV iguais às do original, byte a byte: BOM UTF-8, separador `csvSep` (padrão ";"), números com
//! vírgula, linhas com CRLF. Lançamentos do período, notas e itens, e o relatório do mês.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados};
use fc_core::regras::analises::nome_cats;
use fc_core::regras::lancamentos::{economia, status_conta};
use fc_core::regras::relatorios::{Situacao, lancamentos_mes};

/// Uma célula: número (na planilha vira "1234,56") ou texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cel {
    Num(Centavos),
    Txt(String),
}

fn txt(s: impl Into<String>) -> Cel {
    Cel::Txt(s.into())
}

impl std::fmt::Display for Cel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Num(v) => v.fmt(f),
            Self::Txt(s) => s.fmt(f),
        }
    }
}

/// Uma tabela com título, para o PDF e a planilha de um relatório.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Secao {
    pub titulo: &'static str,
    pub cab: Vec<String>,
    pub linhas: Vec<Vec<Cel>>,
    /// A coluna que fica com a sobra da largura, no PDF.
    pub larga: usize,
    /// O que aparece quando não há linhas.
    pub vazio: &'static str,
}

/// `toFixed(2)` com vírgula.
fn dinheiro(v: Centavos) -> String {
    let a = v.0.unsigned_abs();
    format!("{}{},{:02}", if v.0 < 0 { "-" } else { "" }, a / 100, a % 100)
}

fn separador(d: &Dados) -> &str {
    if d.cfg.csv_sep.is_empty() { ";" } else { &d.cfg.csv_sep }
}

/// Um texto que começa com `=`, `+`, `-` ou `@` viraria fórmula ao abrir no Excel: o apóstrofo diz que é texto. Um
/// número (a diferença "-10,00") continua número.
fn sem_formula(s: &str) -> std::borrow::Cow<'_, str> {
    let numero = s.trim_start_matches('-').chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','));
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) && !(numero && s.len() > 1) {
        format!("'{s}").into()
    } else {
        s.into()
    }
}

/// `csv()` do original: entre aspas só quando tem `;`, `,`, `"` ou quebra de linha.
fn montar(d: &Dados, linhas: &[Vec<Cel>]) -> String {
    let cel = |c: &Cel| {
        let v = match c {
            Cel::Num(x) => dinheiro(*x),
            Cel::Txt(s) => sem_formula(s).into_owned(),
        };
        if v.contains([';', ',', '"', '\n', '\r', '\t']) { format!("\"{}\"", v.replace('"', "\"\"")) } else { v }
    };
    let corpo: Vec<String> = linhas.iter().map(|l| l.iter().map(cel).collect::<Vec<_>>().join(separador(d))).collect();
    format!("\u{feff}{}", corpo.join("\r\n"))
}

fn nome_banco(d: &Dados, id: Option<&fc_core::id::Id>) -> String {
    id.and_then(|id| d.bancos.iter().find(|b| b.id == *id)).map_or_else(|| "—".into(), |b| b.nome.clone())
}

fn loja_de(c: &Conta) -> &str {
    c.nota.as_ref().and_then(|n| n.loja.as_deref()).unwrap_or("")
}

/// `fmtCnpj`: 14 dígitos viram 00.000.000/0000-00; o resto fica como está.
fn fmt_cnpj(s: &str) -> String {
    if s.len() == 14 && s.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}.{}.{}/{}-{}", &s[..2], &s[2..5], &s[5..8], &s[8..12], &s[12..])
    } else {
        s.to_owned()
    }
}

fn fatura_anexa(c: &Conta) -> bool {
    c.anexos.as_ref().is_some_and(|a| a.iter().any(|x| x.doc.as_deref() == Some("fatura")))
}

/// `ehDoc`: a conta tem nota, fatura ou anexo marcado como fatura.
fn eh_doc(c: &Conta) -> bool {
    c.nota.is_some() || c.doc_fatura == Some(true) || fatura_anexa(c)
}

const MODELOS: [&str; 7] = ["NF-e", "NFC-e", "NFS-e", "CT-e", "Guia", "Boleto", "Recibo"];

/// `modeloDoc`.
fn modelo_doc(c: &Conta) -> String {
    let modelo = c.nota.as_ref().and_then(|n| n.modelo.as_deref());
    if c.doc_fatura == Some(true) || modelo == Some("Fatura") || (c.nota.is_none() && fatura_anexa(c)) {
        "Fatura".into()
    } else {
        modelo.filter(|m| MODELOS.contains(m)).unwrap_or("Nota").to_owned()
    }
}

/// As tabelas de um relatório, uma embaixo da outra.
#[must_use]
pub fn secoes(d: &Dados, l: &[Secao]) -> String {
    let mut linhas = Vec::new();
    for s in l {
        if !linhas.is_empty() {
            linhas.push(Vec::new());
        }
        linhas.push(vec![txt(s.titulo)]);
        linhas.push(s.cab.iter().map(|c| txt(c.as_str())).collect());
        linhas.extend(s.linhas.iter().cloned());
    }
    montar(d, &linhas)
}

/// Planilha "Lançamentos" do período (`minhas-contas_<de>_a_<ate>.csv`). `None` se não há nada no período.
#[must_use]
pub fn lancamentos(d: &Dados, de: NaiveDate, ate: NaiveDate, hoje: NaiveDate) -> Option<String> {
    let cab = [
        "Tipo",
        "Data",
        "Descrição",
        "Categoria / origem",
        "Banco",
        "Valor (R$)",
        "Situação",
        "Estabelecimento",
        "CNPJ",
        "Documento",
        "Número / chave",
        "Desconto (R$)",
        "Motivo do desconto",
        "Observação",
    ];
    let mut l: Vec<Vec<Cel>> = vec![cab.iter().map(|s| txt(*s)).collect()];
    let dentro = |x: NaiveDate| x >= de && x <= ate;
    let mut contas: Vec<&Conta> = d.contas.iter().filter(|c| dentro(c.venc)).collect();
    contas.sort_by_key(|c| c.venc);
    for c in contas {
        let economia = Some(economia(c)).filter(|e| e.0 > 0);
        l.push(vec![
            txt("Saída"),
            txt(data_br(c.venc)),
            txt(c.desc.clone()),
            txt(nome_cats(d, c)),
            txt(nome_banco(d, c.banco_id.as_ref())),
            Cel::Num(c.valor),
            txt(status_conta(c, hoje, d.cfg.alerta).rotulo()),
            txt(loja_de(c)),
            txt(fmt_cnpj(c.nota.as_ref().and_then(|n| n.cnpj.as_deref()).unwrap_or(""))),
            txt(if eh_doc(c) { modelo_doc(c) } else { String::new() }),
            txt(c.nota.as_ref().and_then(|n| n.chave.clone()).unwrap_or_default()),
            economia.map_or_else(|| txt(""), Cel::Num),
            txt(c.motivo_desc.clone().unwrap_or_default()),
            txt(c.obs.clone().unwrap_or_default()),
        ]);
    }
    let mut receb: Vec<_> = d.receb.iter().filter(|r| dentro(r.data)).collect();
    receb.sort_by_key(|r| r.data);
    for r in receb {
        l.push(vec![
            txt("Entrada"),
            txt(data_br(r.data)),
            txt(r.desc.clone().unwrap_or_default()),
            txt(r.origem.clone().unwrap_or_default()),
            txt(nome_banco(d, r.banco_id.as_ref())),
            Cel::Num(r.valor),
            txt(if r.recebido { "Recebida" } else { "A receber" }),
            txt(""),
            txt(""),
            txt(""),
            txt(""),
            txt(""),
            txt(""),
            txt(r.obs.clone().unwrap_or_default()),
        ]);
    }
    (l.len() > 1).then(|| montar(d, &l))
}

/// Planilha "Notas e itens" do período (`notas-e-itens_<de>_a_<ate>.csv`): uma linha por item (ou uma por nota
/// sem itens). `None` se não há nota no período.
#[must_use]
pub fn notas_e_itens(d: &Dados, de: NaiveDate, ate: NaiveDate) -> Option<String> {
    let cab = [
        "Data",
        "Estabelecimento",
        "CNPJ",
        "Documento",
        "Número / chave",
        "Item",
        "Quantidade",
        "Unidade",
        "Valor do item (R$)",
        "Total da nota (R$)",
    ];
    let mut l: Vec<Vec<Cel>> = vec![cab.iter().map(|s| txt(*s)).collect()];
    let mut contas: Vec<&Conta> = d.contas.iter().filter(|c| eh_doc(c) && c.venc >= de && c.venc <= ate).collect();
    contas.sort_by_key(|c| c.venc);
    for c in contas {
        let loja = if loja_de(c).is_empty() { c.desc.clone() } else { loja_de(c).to_owned() };
        let base = || {
            vec![
                txt(data_br(c.venc)),
                txt(loja.clone()),
                txt(fmt_cnpj(c.nota.as_ref().and_then(|n| n.cnpj.as_deref()).unwrap_or(""))),
                txt(modelo_doc(c)),
                txt(c.nota.as_ref().and_then(|n| n.chave.clone()).unwrap_or_default()),
            ]
        };
        let itens = c.nota.as_ref().and_then(|n| n.itens.as_ref()).filter(|i| !i.is_empty());
        if let Some(itens) = itens {
            for i in itens {
                // shortcut: o original escreve "undefined" para item sem quantidade; aqui fica vazio (docs/paridade.md)
                let qtd = i.qtd.map_or_else(String::new, |q| format!("{q}").replace('.', ","));
                let mut linha = base();
                linha.extend([
                    txt(i.desc.clone()),
                    txt(qtd),
                    txt(i.un.clone().unwrap_or_default()),
                    Cel::Num(i.valor),
                    Cel::Num(c.valor),
                ]);
                l.push(linha);
            }
        } else {
            let mut linha = base();
            linha.extend([txt(""), txt(""), txt(""), txt(""), Cel::Num(c.valor)]);
            l.push(linha);
        }
    }
    (l.len() > 1).then(|| montar(d, &l))
}

/// Planilha do relatório do mês (`relatorio-<AAAA-MM>.csv`): todas as células entre aspas, como no original.
#[must_use]
pub fn relatorio_mes(d: &Dados, m: AnoMes, hoje: NaiveDate) -> String {
    let cel = |s: &str| format!("\"{}\"", sem_formula(s).replace('"', "\"\""));
    let mut linhas = vec![
        ["Data", "Tipo", "Descrição", "Categoria/Fonte", "Banco", "Valor", "Situação"].map(cel).join(separador(d)),
    ];
    for x in lancamentos_mes(d, m, hoje) {
        let sit = match x.sit {
            Situacao::Conta(s) => s.rotulo(),
            Situacao::Receb(s) => s.rotulo(),
        };
        let campos = [data_br(x.data), x.tipo.into(), x.desc, x.grupo, x.banco, dinheiro(x.valor), sit.into()];
        linhas.push(campos.iter().map(|s| cel(s)).collect::<Vec<_>>().join(separador(d)));
    }
    format!("\u{feff}{}", linhas.join("\r\n"))
}

#[cfg(test)]
mod testes {
    use super::{dinheiro, fmt_cnpj};
    use fc_core::dinheiro::Centavos;

    #[test]
    fn numeros_e_cnpj() {
        assert_eq!(dinheiro(Centavos(138_000)), "1380,00");
        assert_eq!(dinheiro(Centavos(-5)), "-0,05");
        assert_eq!(fmt_cnpj("12345678000190"), "12.345.678/0001-90");
        assert_eq!(fmt_cnpj("123"), "123");
    }

    #[test]
    fn texto_nao_vira_formula_no_excel() {
        use super::sem_formula;
        assert_eq!(sem_formula("=HYPERLINK(\"x\")"), "'=HYPERLINK(\"x\")");
        assert_eq!(sem_formula("-10,00"), "-10,00");
        assert_eq!(sem_formula("- Mercado"), "'- Mercado");
        assert_eq!(sem_formula("Mercado"), "Mercado");
    }
}
