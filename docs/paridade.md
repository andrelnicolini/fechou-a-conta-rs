# Diferenças aceitas em relação ao app original

Cada diferença entre a versão em Rust e o app original (`reference/`, v1.44.0) fica aqui, com o motivo. O que não está aqui tem que bater com os goldens.

| Onde | Original | Rust | Motivo |
|---|---|---|---|
| Exportação JSON (backup, sync) | grava `"campo": null` | não grava o campo | o app original trata `null` e ausente do mesmo jeito (`?.`, `||`, `??`); o teste de ida e volta compara sem os `null` |
| `cfg.pin`, `cfg.pastaSync` e outros de `CFG_LOCAL` | junto das outras configurações | iguais, mas `pin` não migra | ver "Decisões" do plano: senhas e PIN antigos não migram |

## Defeitos do original encontrados pelo oráculo (corrigir no Rust e registrar acima)

- `parseCupomTexto` sobre `texto-cupom.txt`: o primeiro item absorve as linhas de cabeçalho ("CAMPINAS SP Documento Auxiliar… ARROZ 5KG") e o segundo item (CARNE PATINHO, com quantidade decimal) se perde.

## O que a migração do app antigo não traz

- **Anexos** (fotos, PDFs e XMLs das notas): ficam no IndexedDB do Electron e não entram em nenhum backup do original. A conta vem com a lista `anexos` (nome e tipo), mas sem o arquivo.
- **Usuários, senhas e PIN**: só existem no `localStorage` do aparelho. No app novo cada perfil cria a senha na primeira abertura (passo 12b).
- **Chaves deste aparelho** (`CFG_LOCAL`: pasta de sincronização, último backup, histórico…): descartadas; o app novo gera um `dispositivo` próprio.
- **"Meu perfil" vazio**: o original cria `eu: [{}]` só na memória; o backup grava `[{}]` e o `localStorage`, `[]`. Os dois importam igual, exceto por esse item vazio.
