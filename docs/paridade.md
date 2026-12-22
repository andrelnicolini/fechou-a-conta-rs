# Diferenças aceitas em relação ao app original

Cada diferença entre a versão em Rust e o app original (`reference/`, v1.44.0) fica aqui, com o motivo. O que não está aqui tem que bater com os goldens.

| Onde | Original | Rust | Motivo |
|---|---|---|---|
| — | — | — | — |

## Defeitos do original encontrados pelo oráculo (corrigir no Rust e registrar acima)

- `parseCupomTexto` sobre `texto-cupom.txt`: o primeiro item absorve as linhas de cabeçalho ("CAMPINAS SP Documento Auxiliar… ARROZ 5KG") e o segundo item (CARNE PATINHO, com quantidade decimal) se perde.
