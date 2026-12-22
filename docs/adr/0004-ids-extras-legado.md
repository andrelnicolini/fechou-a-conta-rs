# ADR 0004 — Ids, campos `extras` e tipos do legado

**Situação:** aceita (2026-12-21)

**Decisão.**
- `Id(String)` preserva os ids do app antigo (a sincronização com o APK compara por id); ids novos no mesmo formato de `uid()`.
- Toda entidade tem `extras: serde_json::Map` com `#[serde(flatten)]`: nenhum campo desconhecido se perde entre importar e exportar.
- Os tipos que leem e gravam o JSON antigo (reais em `f64`) ficam só em `fc-legacy`, que converte para as entidades de `fc-core`.
