//! Regras de `conciliacao`: extrato × contas e entradas.

/// `ehSaldo`: linha de saldo do extrato ("SALDO DO DIA", "S A L D O"), que não é lançamento.
#[must_use]
pub fn eh_saldo(desc: &str) -> bool {
    let t = desc.trim_start();
    ["saldo", "s a l d o"].iter().any(|p| {
        t.get(..p.len()).is_some_and(|ini| ini.eq_ignore_ascii_case(p))
            && t[p.len()..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn saldo_igual_ao_original() {
        let g: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../fixtures/golden/funcoes/ehSaldo/soltos.json")).unwrap();
        for (d, v) in g {
            assert_eq!(eh_saldo(&d), v.as_bool().unwrap(), "{d:?}");
        }
        assert!(!eh_saldo("Saldos e rendimentos"));
        assert!(eh_saldo("saldo"));
        assert!(!eh_saldo("sál"));
    }
}
