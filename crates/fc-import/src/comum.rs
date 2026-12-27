//! Ajudantes que repetem o comportamento do JavaScript do original: números (`Number`, `parseFloat`,
//! `parseValor`), datas (`parseData`), dígitos, CPF/CNPJ, chave de acesso e o tipo de saída dos leitores.
//! Os leitores calculam em `f64` como o original e só viram `Centavos` na saída.

use std::sync::LazyLock;

use fancy_regex::Regex;
use fc_core::dinheiro::{Centavos, round_js};
use serde::Serialize;
use serde_with::skip_serializing_none;

/// Regex fixa do código (nunca falha em tempo de execução: coberta pelos testes).
pub(crate) fn re(padrao: &str) -> Regex {
    Regex::new(padrao).unwrap_or_else(|e| panic!("regex inválida {padrao:?}: {e}"))
}

macro_rules! regex {
    ($p:expr) => {{
        static R: std::sync::LazyLock<fancy_regex::Regex> = std::sync::LazyLock::new(|| $crate::comum::re($p));
        &*R
    }};
}
pub(crate) use regex;

/// Primeira captura `n` da primeira ocorrência (erros de backtracking contam como "não achou").
pub(crate) fn captura<'t>(r: &Regex, t: &'t str, n: usize) -> Option<&'t str> {
    r.captures(t).ok().flatten().and_then(|c| c.get(n)).map(|m| m.as_str())
}

pub(crate) fn acha(r: &Regex, t: &str) -> bool {
    r.is_match(t).unwrap_or(false)
}

/// `round2` do original.
#[must_use]
pub fn round2(x: f64) -> f64 {
    round_js(x * 100.0) / 100.0
}

/// Reais em `f64` → `Centavos` (NaN e infinito viram zero).
#[must_use]
pub fn centavos(x: f64) -> Centavos {
    if x.is_finite() { Centavos::de_reais(x) } else { Centavos::ZERO }
}

static DECIMAL_JS: LazyLock<Regex> = LazyLock::new(|| re(r"^[+-]?(?:Infinity|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)"));

fn decimal(s: &str) -> f64 {
    let s = s.replace("Infinity", "inf");
    s.parse().unwrap_or(f64::NAN)
}

fn espaco_js(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// `parseFloat`: o maior prefixo numérico; NaN se não houver.
#[must_use]
pub fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(espaco_js);
    DECIMAL_JS.find(t).ok().flatten().map_or(f64::NAN, |m| decimal(m.as_str()))
}

/// `Number(s)` / `+s`: o texto inteiro tem que ser número; vazio = 0.
#[must_use]
pub fn num(s: &str) -> f64 {
    let t = s.trim_matches(espaco_js);
    if t.is_empty() {
        return 0.0;
    }
    for (p, base) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(r) = t.strip_prefix(p) {
            #[allow(clippy::cast_precision_loss, reason = "igual ao JS, que também perde precisão acima de 2^53")]
            return u64::from_str_radix(r, base).map_or(f64::NAN, |v| v as f64);
        }
    }
    match DECIMAL_JS.find(t).ok().flatten() {
        Some(m) if m.end() == t.len() => decimal(t),
        _ => f64::NAN,
    }
}

/// `x || alternativa` para números: 0 e NaN são "falsos".
#[must_use]
pub fn ou(x: f64, alternativa: f64) -> f64 {
    if x == 0.0 || x.is_nan() { alternativa } else { x }
}

/// `parseValor`: valor de extrato ou nota ("1.234,56", "-1.234,56", "(50,00)", "50,00 D", "R$ 10,00").
#[must_use]
pub fn parse_valor(s: &str) -> f64 {
    let s: String =
        s.trim_matches(espaco_js).chars().filter(|c| !matches!(c, 'R' | '$' | '"') && !espaco_js(*c)).collect();
    let neg = (s.starts_with('(') && s.ends_with(')') && !s.is_empty()) || s.ends_with(['D', 'd']);
    let fim_dc = s.ends_with(['D', 'C', 'd', 'c']); // o `[DC]$` do original olha o fim antes de tirar os parênteses
    let mut s: String = s.chars().filter(|c| !matches!(c, '(' | ')')).collect();
    if fim_dc {
        s.pop();
    }
    let s = if s.contains(',') {
        s.replace('.', "").replacen(',', ".", 1)
    } else if acha(regex!(r"^-?\d{1,3}(\.\d{3})+$"), &s) {
        s.replace('.', "")
    } else {
        s
    };
    let v = round2(parse_float(&s));
    if neg { -v.abs() } else { v }
}

/// `parseData`: "10/12/2026", "10.12.26", "2026-12-10…" → "2026-12-10"; `None` se não for data.
#[must_use]
pub fn parse_data(s: &str) -> Option<String> {
    let s = s.trim_matches(espaco_js).replace('"', "");
    if let Some(c) = regex!(r"^([0-9]{2})[/.-]([0-9]{2})[/.-]([0-9]{4}|[0-9]{2})\b").captures(s.as_str()).ok().flatten()
    {
        let a = &c[3];
        return Some(format!("{}-{}-{}", if a.len() == 2 { format!("20{a}") } else { a.to_owned() }, &c[2], &c[1]));
    }
    acha(regex!(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}"), &s).then(|| s[..10].to_owned())
}

#[must_use]
pub fn so_digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn repetido(d: &[u32]) -> bool {
    d.iter().all(|x| *x == d[0])
}

fn digitos(v: &str) -> Vec<u32> {
    v.chars().filter_map(|c| c.to_digit(10)).collect()
}

#[must_use]
pub fn cpf_valido(v: &str) -> bool {
    let d = digitos(v);
    if d.len() != 11 || repetido(&d) {
        return false;
    }
    let dv = |n: usize| (0..n).map(|i| d[i] * u32::try_from(n + 1 - i).unwrap_or(0)).sum::<u32>() * 10 % 11 % 10;
    dv(9) == d[9] && dv(10) == d[10]
}

#[must_use]
pub fn cnpj_valido(v: &str) -> bool {
    let d = digitos(v);
    if d.len() != 14 || repetido(&d) {
        return false;
    }
    let dv = |n: usize| {
        let p: &[u32] =
            if n == 12 { &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2] } else { &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2] };
        let r = p.iter().zip(&d).map(|(a, b)| a * b).sum::<u32>() % 11;
        if r < 2 { 0 } else { 11 - r }
    };
    dv(12) == d[12] && dv(13) == d[13]
}

/// Dígito verificador da chave de acesso (módulo 11 com pesos 2 a 9).
#[must_use]
pub fn dv_chave(k43: &str) -> u32 {
    let d = digitos(k43);
    let mut s = 0;
    let mut p = 2;
    for x in d.iter().take(43).rev() {
        s += x * p;
        p = if p == 9 { 2 } else { p + 1 };
    }
    let r = s % 11;
    if r < 2 { 0 } else { 11 - r }
}

#[must_use]
pub fn chave_valida(k: &str) -> bool {
    k.len() == 44 && k.bytes().all(|b| b.is_ascii_digit()) && dv_chave(k) == u32::from(k.as_bytes()[43] - b'0')
}

/// Primeira chave de 44 dígitos válida no texto (aceita grupos de 4 separados por espaço ou ponto).
#[must_use]
pub fn acha_chave(t: &str) -> String {
    regex!(r"\d{4}(?:[ .]?\d{4}){10}")
        .find_iter(t)
        .filter_map(Result::ok)
        .map(|m| so_digitos(m.as_str()))
        .find(|k| chave_valida(k))
        .unwrap_or_default()
}

/// Item de nota.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Item {
    pub desc: String,
    pub qtd: f64,
    pub un: Option<String>,
    pub valor: Centavos,
}

/// O que um leitor de documento achou. Campo `None` = o original não devolve esse campo.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Documento {
    pub loja: Option<String>,
    pub cnpj: Option<String>,
    pub cidade: Option<String>,
    pub itens: Vec<Item>,
    /// "AAAA-MM-DD" ou "".
    pub data: Option<String>,
    pub total: Option<Centavos>,
    pub chave: Option<String>,
    pub modelo: Option<String>,
    pub url: Option<String>,
    pub numero: Option<String>,
    pub obs: Option<String>,
    pub venc: Option<String>,
}

/// `soma(itens)` do original: os valores já têm 2 casas, então somar centavos dá o mesmo resultado.
#[must_use]
pub fn soma(itens: &[Item]) -> Centavos {
    itens.iter().map(|i| i.valor).sum()
}

/// `s.slice(a, b)` do JS em caracteres (os textos dos leitores não têm caracteres fora do plano básico).
#[must_use]
pub fn fatia(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numeros_como_o_js() {
        assert!((parse_float("12.5abc") - 12.5).abs() < 1e-12);
        assert!(parse_float("abc").is_nan());
        assert!(num("12.5abc").is_nan());
        assert!(num("  ").abs() < f64::EPSILON);
        assert!((num(" 3 ") - 3.0).abs() < f64::EPSILON);
        assert!(num("inf").is_nan());
        // console.assert das linhas 6892 e 6893
        assert!((parse_valor("-1.234,56") + 1234.56).abs() < 1e-9);
        assert!((parse_valor("99.90") - 99.9).abs() < 1e-9);
        assert!((parse_valor("R$ 10,00") - 10.0).abs() < 1e-9);
        assert!((parse_valor("50,00 D") + 50.0).abs() < 1e-9);
        assert_eq!(parse_data("10/12/2026").as_deref(), Some("2026-12-10"));
        assert_eq!(parse_data("x"), None);
    }

    #[test]
    fn documentos_validos() {
        // console.assert das linhas 4323 e 5221
        assert!(cpf_valido("529.982.247-25") && !cpf_valido("529.982.247-24"));
        assert!(cnpj_valido("11.222.333/0001-81") && !cnpj_valido("11.222.333/0001-80"));
        let b = "3524011234567800019055001000000123100000123";
        let k = format!("{b}{}", dv_chave(b));
        assert!(chave_valida(&k));
        let errada = format!("{b}{}", (dv_chave(b) + 1) % 10);
        assert!(!chave_valida(&errada));
    }
}
