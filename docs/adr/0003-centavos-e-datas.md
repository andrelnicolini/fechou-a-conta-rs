# ADR 0003 — Dinheiro em centavos e datas tipadas

**Situação:** aceita (2026-12-21)

**Decisão.** Todo dinheiro do domínio é `Centavos(i64)`. `f64` só para quantidades, porcentagens e zoom.
**Única exceção:** o valor de cada parcela do cartão repete a conta do JavaScript em `f64` (`floor(v / n * 100) / 100`, a última leva o resto). Sem isso o PC e o APK calculam a fatura com 1 centavo de diferença e a sincronização fica regravando a fatura. Rever quando o APK sair de uso.
Datas em `chrono::NaiveDate` e `AnoMes` próprio; relógio injetável; fuso `America/Sao_Paulo`.
