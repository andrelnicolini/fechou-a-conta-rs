//! Datas: `NaiveDate`, `AnoMes` e o relógio injetável em `America/Sao_Paulo` (ADR 0003).

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use chrono_tz::{America::Sao_Paulo, Tz};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Mês "AAAA-MM".
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnoMes {
    pub ano: i32,
    /// 1 a 12.
    pub mes: u32,
}

impl AnoMes {
    /// # Panics
    /// Se `mes` não estiver entre 1 e 12.
    #[must_use]
    pub fn new(ano: i32, mes: u32) -> Self {
        assert!((1..=12).contains(&mes), "mês inválido: {mes}");
        Self { ano, mes }
    }

    #[must_use]
    pub fn de(data: NaiveDate) -> Self {
        Self { ano: data.year(), mes: data.month() }
    }

    #[must_use]
    pub fn somar(self, meses: i32) -> Self {
        let total = self.ano * 12 + i32::try_from(self.mes).unwrap_or(1) - 1 + meses;
        Self { ano: total.div_euclid(12), mes: u32::try_from(total.rem_euclid(12)).unwrap_or(0) + 1 }
    }

    #[must_use]
    pub fn primeiro_dia(self) -> NaiveDate {
        NaiveDate::from_ymd_opt(self.ano, self.mes, 1).expect("AnoMes sempre válido")
    }

    #[must_use]
    pub fn dias(self) -> u32 {
        u32::try_from((self.somar(1).primeiro_dia() - self.primeiro_dia()).num_days()).unwrap_or(0)
    }
}

impl fmt::Display for AnoMes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.ano, self.mes)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("mês inválido: {0:?} (esperado AAAA-MM)")]
pub struct AnoMesInvalido(String);

impl FromStr for AnoMes {
    type Err = AnoMesInvalido;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let erro = || AnoMesInvalido(s.to_owned());
        let (a, m) = s.split_once('-').ok_or_else(erro)?;
        let (ano, mes) = (a.parse().map_err(|_| erro())?, m.parse().map_err(|_| erro())?);
        if a.len() != 4 || m.len() != 2 || !(1..=12).contains(&mes) {
            return Err(erro());
        }
        Ok(Self { ano, mes })
    }
}

impl Serialize for AnoMes {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for AnoMes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// Dia `dia` do mês; se o mês for mais curto, o último dia (31 em fevereiro → 28/29). Igual a `diaNoMes`.
#[must_use]
pub fn dia_no_mes(m: AnoMes, dia: u32) -> NaiveDate {
    m.primeiro_dia() + Duration::days(i64::from(dia.clamp(1, m.dias()) - 1))
}

/// Soma meses mantendo o dia; se o dia não existe no mês, usa o último (31/01 + 1 = 28/02). Igual a `addMeses`.
#[must_use]
pub fn add_meses(data: NaiveDate, meses: i32) -> NaiveDate {
    dia_no_mes(AnoMes::de(data).somar(meses), data.day())
}

#[must_use]
pub fn add_dias(data: NaiveDate, dias: i64) -> NaiveDate {
    data + Duration::days(dias)
}

/// Dias de `de` até `ate` (negativo se `ate` vem antes). Igual a `dias`.
#[must_use]
pub fn dias(de: NaiveDate, ate: NaiveDate) -> i64 {
    (ate - de).num_days()
}

/// De onde vem "agora". O app usa o relógio do sistema; os testes, um relógio fixo.
pub trait Relogio {
    fn agora(&self) -> DateTime<Tz>;
    fn hoje(&self) -> NaiveDate {
        self.agora().date_naive()
    }
}

/// Relógio do sistema, no fuso de Brasília.
pub struct RelogioSistema;

impl Relogio for RelogioSistema {
    fn agora(&self) -> DateTime<Tz> {
        Utc::now().with_timezone(&Sao_Paulo)
    }
}

/// Relógio parado, para testes e para o oráculo.
pub struct RelogioFixo(pub DateTime<Tz>);

impl RelogioFixo {
    /// `"2026-12-15T10:00:00-03:00"` (RFC 3339).
    ///
    /// # Panics
    /// Se o texto não for RFC 3339.
    #[must_use]
    pub fn em(rfc3339: &str) -> Self {
        Self(DateTime::parse_from_rfc3339(rfc3339).expect("data RFC 3339").with_timezone(&Sao_Paulo))
    }
}

impl Relogio for RelogioFixo {
    fn agora(&self) -> DateTime<Tz> {
        self.0
    }
}

pub const MESES: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
pub const MESES_LONGOS: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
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

/// `dataBR`: "num" (21/12/2026, o padrão), "curta" (21/dez/2026) ou "longa" (21 de dezembro de 2026), como `cfg.fmtData`.
#[must_use]
pub fn data_br(d: NaiveDate, formato: &str) -> String {
    use chrono::Datelike;
    let m = d.month0() as usize;
    match formato {
        "curta" => format!("{:02}/{}/{}", d.day(), MESES[m], d.year()),
        "longa" => format!("{} de {} de {}", d.day(), MESES_LONGOS[m], d.year()),
        _ => d.format("%d/%m/%Y").to_string(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn datas_como_o_original() {
        // console.assert das linhas 6890, 6891 e 6900 do original
        assert_eq!(add_meses(d("2026-01-31"), 1), d("2026-02-28"));
        assert_eq!(add_meses(d("2026-11-15"), 2), d("2027-01-15"));
        assert_eq!(add_dias(d("2026-12-25"), 15), d("2027-01-09"));
        assert_eq!(dia_no_mes("2027-02".parse().unwrap(), 31), d("2027-02-28"));
        assert_eq!(dia_no_mes("2026-12".parse().unwrap(), 5), d("2026-12-05"));
        assert_eq!(add_meses(d("2024-03-31"), -1), d("2024-02-29"));
        assert_eq!(dias(d("2026-12-31"), d("2027-01-01")), 1);
        assert_eq!(AnoMes::new(1999, 2).dias(), 28);
        assert_eq!(AnoMes::new(2000, 2).dias(), 29);
    }

    #[test]
    fn ano_mes() {
        let m: AnoMes = "2026-12".parse().unwrap();
        assert_eq!(m.somar(1).to_string(), "2027-01");
        assert_eq!(m.somar(-12).to_string(), "2025-12");
        assert_eq!(m.somar(-24 - 11).to_string(), "2024-01");
        assert!("2026-13".parse::<AnoMes>().is_err());
        assert!("2026-1".parse::<AnoMes>().is_err());
        assert_eq!(serde_json::to_string(&m).unwrap(), "\"2026-12\"");
    }

    #[test]
    fn relogio_fixo_no_fuso_de_brasilia() {
        let r = RelogioFixo::em("2027-01-01T01:30:00Z"); // ainda 31/12 em Brasília
        assert_eq!(r.hoje(), d("2026-12-31"));
    }
}
