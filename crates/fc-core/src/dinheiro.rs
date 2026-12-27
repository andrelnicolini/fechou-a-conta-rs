//! Dinheiro em centavos inteiros (ADR 0003).

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// Valor em centavos. No banco e nas entidades é sempre inteiro; reais em `f64` só existem na fronteira com o legado.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Centavos(pub i64);

/// `Math.round` do JavaScript: meio arredonda para +∞ (`-2,5` → `-2`), ao contrário de `f64::round`.
#[must_use]
pub fn round_js(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

impl Centavos {
    pub const ZERO: Self = Self(0);

    /// Reais em `f64` → centavos, com o mesmo arredondamento de `round2` do app original (`Math.round(v * 100)`).
    #[must_use]
    #[allow(clippy::cast_possible_truncation, reason = "valores de dinheiro cabem com folga em i64")]
    pub fn de_reais(reais: f64) -> Self {
        Self(round_js(reais * 100.0) as i64)
    }

    /// Centavos → reais em `f64` (o número que o app original guardaria).
    #[must_use]
    #[allow(clippy::cast_precision_loss, reason = "exato até 2^53 centavos")]
    pub fn reais(self) -> f64 {
        self.0 as f64 / 100.0
    }

    /// `pct`% deste valor, arredondado como o app original (`round2(v * pct / 100)`).
    #[must_use]
    pub fn pct(self, pct: f64) -> Self {
        Self::de_reais(self.reais() * pct / 100.0)
    }

    #[must_use]
    pub fn abs(self) -> Self {
        Self(self.0.abs())
    }

    /// Texto digitado em reais, igual a `lerDinheiro`: "1.234,56", "12,50", "12.50", "R$ 80"; `None` se vazio ou inválido.
    #[must_use]
    pub fn ler(texto: &str) -> Option<Self> {
        let t: String = texto.chars().filter(|c| !matches!(c, 'R' | '$') && !c.is_whitespace()).collect();
        let t = if t.rfind(',').is_some_and(|v| t.rfind('.').is_some_and(|p| p > v)) {
            t.replace(',', "") // "1,500.00", como escrevem os sites de fora
        } else if t.contains(',') {
            t.replace('.', "").replacen(',', ".", 1)
        } else if milhar_sem_virgula(&t) {
            t.replace('.', "") // "1.234" = mil duzentos e trinta e quatro
        } else {
            t
        };
        let corpo = t.strip_prefix('-').unwrap_or(&t);
        let (int, frac) = corpo.split_once('.').map_or((corpo, None), |(a, b)| (a, Some(b)));
        let digitos = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        // mais de duas casas ("12,345", "1,500.00") ou mais de 12 dígitos é erro de digitação, não um valor a arredondar
        if !digitos(int) || int.len() > 12 || frac.is_some_and(|f| !digitos(f) || f.len() > 2) {
            return None;
        }
        t.parse::<f64>().ok().map(Self::de_reais)
    }

    /// "1.234,56" (sem o símbolo), igual a `fmtDinheiro`.
    #[must_use]
    pub fn numero(self) -> String {
        let n = self.0.unsigned_abs();
        let int = (n / 100).to_string();
        let mut grupos = Vec::new();
        let mut fim = int.len();
        while fim > 3 {
            grupos.push(&int[fim - 3..fim]);
            fim -= 3;
        }
        grupos.push(&int[..fim]);
        grupos.reverse();
        format!("{}{},{:02}", if self.0 < 0 { "-" } else { "" }, grupos.join("."), n % 100)
    }
}

/// `^-?\d{1,3}(\.\d{3})+$`
fn milhar_sem_virgula(t: &str) -> bool {
    let mut partes = t.strip_prefix('-').unwrap_or(t).split('.');
    let primeira = partes.next().unwrap_or_default();
    let resto: Vec<&str> = partes.collect();
    (1..=3).contains(&primeira.len())
        && primeira.bytes().all(|b| b.is_ascii_digit())
        && !resto.is_empty()
        && resto.iter().all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// "R$ 1.234,56" como `toLocaleString("pt-BR", { style: "currency", currency: "BRL" })` (espaço não separável depois de R$).
impl fmt::Display for Centavos {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.numero();
        match n.strip_prefix('-') {
            Some(pos) => write!(f, "-R$\u{a0}{pos}"),
            None => write!(f, "R$\u{a0}{n}"),
        }
    }
}

impl Add for Centavos {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self(self.0 + o.0)
    }
}
impl Sub for Centavos {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self(self.0 - o.0)
    }
}
impl Neg for Centavos {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}
impl AddAssign for Centavos {
    fn add_assign(&mut self, o: Self) {
        self.0 += o.0;
    }
}
impl SubAssign for Centavos {
    fn sub_assign(&mut self, o: Self) {
        self.0 -= o.0;
    }
}
impl Sum for Centavos {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        Self(iter.map(|c| c.0).sum())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ler_como_ler_dinheiro() {
        // console.assert da linha 6888 do original
        assert_eq!(Centavos::ler("1.234,56"), Some(Centavos(123_456)));
        assert_eq!(Centavos::ler("12,5"), Some(Centavos(1250)));
        assert_eq!(Centavos::ler("12.50"), Some(Centavos(1250)));
        assert_eq!(Centavos::ler("1.234"), Some(Centavos(123_400)));
        assert_eq!(Centavos::ler("R$ 80"), Some(Centavos(8000)));
        assert_eq!(Centavos::ler("-50,00"), Some(Centavos(-5000)));
        assert_eq!(Centavos::ler("abc"), None);
        assert_eq!(Centavos::ler(""), None);
        assert_eq!(Centavos::ler("1,2,3"), None);
        assert_eq!(Centavos::ler("12,345"), None, "três casas: erro de digitação");
        assert_eq!(Centavos::ler("1,500.00"), Some(Centavos(150_000)));
        assert_eq!(Centavos::ler("12345678901234567890"), None);
    }

    #[test]
    fn ler_igual_ao_golden() {
        let g: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../fixtures/golden/funcoes/lerDinheiro/soltos.json")).unwrap();
        for (texto, v) in g {
            // de propósito diferente do original, que arredondava "12,345" para 12,35
            if texto == "12,345" {
                continue;
            }
            assert_eq!(Centavos::ler(&texto), v.as_f64().map(Centavos::de_reais), "{texto:?}");
        }
    }

    #[test]
    fn arredonda_como_js() {
        assert!((round_js(-2.5) - -2.0).abs() < f64::EPSILON);
        assert!((round_js(2.5) - 3.0).abs() < f64::EPSILON);
        assert!(round_js(0.499_999_999_999_999_94).abs() < f64::EPSILON);
        assert_eq!(Centavos::de_reais(0.1 + 0.2), Centavos(30));
        assert_eq!(Centavos(9200).pct(15.0), Centavos(1380));
    }

    #[test]
    fn formata_pt_br() {
        assert_eq!(Centavos(123_456).to_string(), "R$\u{a0}1.234,56");
        assert_eq!(Centavos(-5).to_string(), "-R$\u{a0}0,05");
        assert_eq!(Centavos(100_000_000).numero(), "1.000.000,00");
        assert_eq!(Centavos(99_900).numero(), "999,00");
    }
}
