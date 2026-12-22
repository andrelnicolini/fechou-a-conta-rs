# Proposta — Minhas Contas em Rust (app nativo + banco criptografado)

> Proposta montada em 2026-12-21 com a ajuda do Claude Code (Anthropic), usando o fluxo Blueprint do ECC, e revisada por um revisor independente (ver "Log de mudanças"). O plano foi escrito para ser executado passo a passo por um agente de IA, por isso cada passo traz um **resumo de contexto** próprio. Ele serve também como roteiro para quem for programar à mão.

## Objetivo

Transcrever o app **Minhas Contas** (repositório `andrelnicolini/contas-simples`, versão 1.43.1) de Electron/HTML para um **app nativo em Rust**, com:

- interface nativa em **Slint** (sem HTML/webview);
- **SQLite criptografado** (SQLCipher) por perfil, com chave protegida pela senha do usuário (Argon2id) e código de recuperação;
- valores em **centavos inteiros** (`i64`);
- **paridade de funções** com a versão 1.43.1 no Windows, comprovada por testes contra o app original ("oráculo");
- migração dos dados de quem já usa (backup JSON) e compatibilidade com o arquivo de sincronização do APK Android atual;
- instalador **MSI**, ícone na bandeja, abrir com o Windows e notificações.

**Fora do escopo deste plano:** app Android nativo em Rust (plano separado depois do passo 16; o APK atual continua funcionando pela sincronização), modo tablet (só existe no APK), macOS/Linux, sincronização em nuvem própria.

---

## Contexto global (leia antes de qualquer passo)

### O app original (referência)

- Repositório: `https://github.com/andrelnicolini/contas-simples`, commit fixado `75135c110fe6875dc0f9f38d75f835fdb9e5db2d` (v1.43.1). Ele fica em `reference/` como submódulo git, **somente leitura**.
- Quase tudo está em `reference/index.html` (6.579 linhas): CSS nas linhas 8–1234, HTML 1235–2412, JavaScript 2413–6577 (~390 KB, ~4.100 linhas densas). `main.js` (156 linhas) é o processo Electron; `preload.js` expõe a ponte `window.minhasContas`.
- Bibliotecas de terceiros em `reference/vendor/`: `jsQR.js` (QR Code), `pdf.min.js` + `pdf.worker.min.js` (pdf.js). **24 fontes variáveis** `.woff2` (pesos 100–900) em `reference/fonts/`, com licenças OFL.
- Não há suíte de testes; há cerca de 17 `console.assert` no fim do `index.html` (linhas 6559–6576).
- **22 telas** (`data-view`): `painel, contas, receb, entradas, categorias, comissoes, cartoes, bancos, pix, notas, lojas, gastos, extrato, saldos, relatorio, anual, comparar, projecao, fechamento, motivos, config, sobre`.

### Onde estão as coisas no `index.html` (linhas aproximadas)

| Assunto | Linhas |
|---|---|
| `uid()` = `Date.now().toString(36) + Math.random()…`; `hoje()` (hora local) | 2425–2426 |
| `KEYS` (17 coleções no localStorage), perfis, modo demo | 2486–2497 |
| `TEMAS`, `BLOCOS` (dashboard), `CFG_PADRAO`, `CFG_LOCAL`, `FONTES` | 2498–2620 |
| `carregar()` com migrações de versões antigas, `salvar()` | 2623–2675 |
| `semearDemo()` (usa `aprender`, `sincronizarFaturas`, `autoConciliar`, `saldoBanco`) | ~2683–2765 |
| `statusConta`, `gerarFixas` (só no celular), regras aprendidas (`chaveDesc`, `aprender`, `sugerirCat`) | 2821–2935 |
| `lerQR` (uma redução para até 1.600 px + `jsQR`) | 2960–2970 |
| Anexos no IndexedDB (`minhas-contas` / store `anexos`) | 2973–2990 |
| Cartão: `parcelas` (piso decimal em `f64`), `faturaDe`, `vencFatura`, `sincronizarFaturas` | 2994–3035 |
| Projeção (3038), Comparar (3062), Fechamento do mês (3109) | 3038–3140 |
| `lembretesFontes`, `backupAuto`, `textoAviso`, `emSilencio`, `tocar` (sons) | 3267–3330 |
| `previsaoNegativa`, `lembreteSaldos`, `avisosExtras` | 3387–3420 |
| Extrato: `parseValor`, `parseData`, `parseCSV`, `parseOFX` (ignora fuso), `lerTexto` (UTF-8 com volta para windows-1252), `ehSaldo` | 3571–3645 |
| Conciliação: `candidatos`, `ligar`, `autoConciliar` | 3646–3670 |
| Busca rápida (Ctrl+K) | ~3700 |
| Ações em várias contas de uma vez | 3730 |
| Dashboard: `renderPainel2` (os números são calculados **dentro** da renderização) | 3845–3870 |
| Anual | ~4114 |
| Meu perfil (CEP via `https://viacep.com.br/ws/`) | 4266–4380 |
| Boleto (`lerBoleto`, sem validar dígito verificador), PDF (pdf.js), cupom, NFC-e HTML, NF-e XML, NFS-e (XML), itens | 4608–4830, 5103 |
| Atalhos de teclado `ATALHOS` / `atalhosOff` | 5305 |
| Exportar/importar configurações (5429); relatório automático na **primeira abertura de um mês novo** (5446); novidades (5478–5512); tour guiado (5517); motivos (5625) | 5429–5630 |
| Exportações CSV | 5647–5670, 6112 |
| Filtros lembrados `restaurarFiltros` (6087); PDF da tela atual e do anual (6097–6104) | 6087–6104 |
| Backup manual `btExport` = `{versao: 4, ...db}` (sem `perfil`); "Apagar tudo" (6142) | 6128–6145 |
| Usuários e login (PBKDF2-SHA256, 150.000 iterações), PIN (SHA-256) | 6160–6270 |
| Sincronização (`pacoteSync` versão 5, `aplicarSync`) | 6328–6370 |
| Bloqueio por inatividade (6319); `resumoSemana` (6525); `rotina()` de hora em hora (6554) | |

### Modelo de dados atual (fatos)

- 17 coleções JSON no `localStorage`: `contas, receb, bancos, aplic, pix, extrato, cats, plats, fixas, regras, cartoes, compras, lojas, favs, saldos, eu, cfg`. Tudo é regravado inteiro a cada mudança, **sem criptografia**.
- **Perfis:** o perfil padrão (id `""`) usa as chaves sem prefixo; os outros prefixam com `perfil-<id>:`. A lista fica em `contas-simples:perfis`. **Usuários** (`contas-simples:usuarios`) ligam login e senha a um perfil (`u.perfil`) e **só existem no localStorage**: não vão para nenhum backup. O modo demo usa o prefixo `demo:`.
- Valores em reais como `number` do JavaScript (ex.: `189.9`). Também há números que não são dinheiro (quantidade de itens como `2.4`, porcentagens, zoom). Datas como texto `AAAA-MM-DD`; meses como `AAAA-MM`; tudo na hora local da máquina.
- Ids são texto gerado por `uid()`: **é preciso preservá-los**, porque a sincronização com o APK compara por id.
- Backup automático: JSON `{ versao: 4, perfil: <nome do perfil>, ...db }` em `Documentos/Minhas Contas/backups/minhas-contas-AAAA-MM-DD_HHMMSS.json`. Todos os perfis dividem a mesma pasta e o mesmo rodízio (30 arquivos; de 5 a 500). Intervalo `backupHoras` (padrão 6 h). O backup manual (`btExport`) não tem o campo `perfil`.
- Sincronização: JSON `{ versao: 5, salvoEm, dispositivo, ...db, cfg }` (sem as chaves de `CFG_LOCAL`) gravado como `minhas-contas-sync.json` numa pasta do Drive/OneDrive. A leitura pega o arquivo `minhas-contas-sync*.json` com o `salvoEm` mais novo e ignora o arquivo do próprio `dispositivo`. O conteúdo de um lado **substitui** o do outro, com detecção de conflito por `mudouDesdeSync`/`ultimaSync`. O PC lê ao abrir e no botão "Sincronizar agora" e grava 3 s depois de cada mudança.
- **Anexos** (comprovantes) ficam no IndexedDB e **não entram** no backup nem na sincronização.
- A senha de login só tranca a tela: os dados continuam legíveis no disco.

### Decisões de arquitetura (já tomadas)

| Tema | Decisão |
|---|---|
| Organização | Workspace Cargo; edição 2024; toolchain estável fixada em `rust-toolchain.toml`. Todas as dependências externas declaradas no passo 0 em `[workspace.dependencies]` e já listadas no `Cargo.toml` de cada crate |
| Interface | Slint (`.slint` declarativo); as 24 fontes variáveis convertidas para `.ttf` e embutidas |
| Banco | `rusqlite` com `bundled-sqlcipher-vendored-openssl`; um arquivo por perfil; WAL; migrações com `rusqlite_migration` |
| Criptografia | Envelope: chave de dados aleatória (32 bytes) por perfil, guardada cifrada (XChaCha20-Poly1305) por duas chaves: Argon2id(senha) e Argon2id(código de recuperação) |
| Dinheiro | `Centavos(i64)` em todo o domínio. **Única exceção:** o valor de cada parcela do cartão repete a conta do JS em `f64` (`floor(v / n * 100) / 100`, a última parcela leva o resto). Sem isso, o PC e o APK calculam faturas com 1 centavo de diferença e a sincronização fica regravando a fatura. Rever quando o APK sair de uso |
| Formato antigo | Os tipos que leem e escrevem o JSON antigo (com reais em `f64`) ficam em `mc-legacy` e convertem para as entidades de `mc-core` |
| Datas | `chrono::NaiveDate` e tipo próprio `AnoMes`; `Relogio` injetável; fuso `America/Sao_Paulo` |
| Ids | `Id(String)`, preservando os ids do legado; ids novos no mesmo formato de `uid()` |
| Campos desconhecidos | Toda entidade tem `extras: serde_json::Map` (`#[serde(flatten)]`), para nada se perder entre importar e exportar |
| Senhas antigas | **Não migram.** Os usuários e hashes não estão nos backups, e conferir a senha antiga não protegeria nada, porque os backups antigos são texto puro. No app novo cada perfil ganha senha nova. O PIN antigo (`cfg.pin`) é descartado |
| Backup | Arquivo `.mcbak` = ZIP com `manifesto.json` + cópia de `chaves.json` + `dados.db` cifrado. Restaura numa pasta vazia com a senha da época ou com o código de recuperação |
| Sincronização | Mesma semântica do original, com três decisões: (1) depois de aplicar uma sincronização, `mudouDesdeSync` fica falso (o original marca de novo e gera conflitos falsos); (2) o app novo **sempre** gera um `dispositivo` novo, nunca reaproveita o do Electron; (3) lê só ao abrir e no botão, nunca em segundo plano |
| Rede | `reqwest` com `rustls`, bloqueante, numa thread de trabalho |
| PDF de relatório | Decidido no passo 11 (padrão: `typst` embutido; alternativa: `printpdf`) |
| Pasta de dados | `%APPDATA%\MinhasContas\` (a variável `MINHAS_CONTAS_DADOS` troca a pasta, para testes) |
| Id do app no Windows | AppUserModelID `com.andre.contassimples.rs`, diferente do Electron (`com.andre.contassimples`), para os dois conviverem |

### Estrutura alvo do repositório novo (`minhas-contas-rs/`)

```
minhas-contas-rs/
  Cargo.toml                 # workspace + [workspace.dependencies]
  rust-toolchain.toml
  reference/                 # submódulo: contas-simples @ 75135c1 (somente leitura)
  crates/
    mc-core/                 # domínio: tipos, dinheiro, datas, regras, demo (puro, sem IO)
    mc-vault/                # chaves, senha, recuperação (Argon2id + XChaCha20-Poly1305)
    mc-store/                # SQLCipher: esquema, migrações, repositórios, anexos, cópia cifrada
    mc-legacy/               # tipos do JSON antigo, importar backup v4 / sync v5, exportar sync v5
    mc-import/               # OFX, CSV, boleto, NF-e, NFS-e, cupom, NFC-e, QR, PDF, SEFAZ
    mc-sync/                 # sincronização por pasta + backups .mcbak
    mc-report/               # relatórios PDF e CSV
  app/                       # binário `minhas-contas` (Slint): ui/telas/*.slint, src/telas/*.rs, src/sistema/*.rs
  tools/oraculo/             # Node + Playwright: roda o app original e gera os goldens
  tools/dev-atalho.ps1       # cria atalho no Menu Iniciar com o AppUserModelID (notificações em dev)
  fixtures/entrada/          # arquivos de exemplo sintéticos (OFX, CSV, XML, HTML, PDF, imagens de QR)
  fixtures/golden/           # saídas do app original (geradas, nunca editadas à mão)
  docs/legado/  docs/adr/  docs/paridade.md
  plans/minhas-contas-rust.md   # este arquivo
```

### Perguntas para o autor (antes do passo 0)

1. **Interesse:** vale seguir com uma versão nativa em Rust?
2. **Onde:** repositório novo (`minhas-contas-rs`) ou pasta/branch neste repositório?
3. **Licença:** não há arquivo de licença na raiz do `contas-simples`. Qual licença vale para o código, o ícone e o nome "Minhas Contas", e uma versão derivada pode ser distribuída?
4. **Transição:** a versão Electron continua em paralelo até a nativa ficar pronta?

---

## Invariantes (verificar ao fim de **todo** passo)

1. `cargo fmt --all -- --check` sem diferenças.
2. `cargo clippy --workspace --all-targets -- -D warnings` limpo.
3. `cargo test --workspace` verde.
4. `reference/` intocado: `git -C reference rev-parse HEAD` = `75135c110fe6875dc0f9f38d75f835fdb9e5db2d` e `git -C reference status --porcelain` vazio.
5. Nenhum dado pessoal real no repositório: fixtures são sintéticas; backups reais só fora do repositório.
6. Todo campo de dinheiro é `Centavos` fora de `mc-legacy` e `mc-import`. `f64` só para quantidades, porcentagens, zoom e a exceção das parcelas (ver "Decisões"). Conferido na revisão de cada PR, com a lista de campos de dinheiro de `docs/legado/dados.md`.
7. `#![forbid(unsafe_code)]` em todos os crates `mc-*`. O `app/` só pode ter `unsafe` justificado em `src/sistema/` (Windows).
8. Segredos (senha, chave, código de recuperação, PIN) usam `secrecy`/`zeroize` e nunca aparecem em log, `Debug` ou mensagem de erro.
9. Goldens (`fixtures/golden/`) só mudam rodando `tools/oraculo`. Teste que compara com golden nunca é "corrigido" editando o golden.
10. Diferenças de comportamento aceitas em relação ao original ficam registradas em `docs/paridade.md`, com motivo.

## Fluxo git por passo

- **Com remoto no GitHub:** branch `passo/<NN>-<slug>` a partir de `main` → commits → `gh pr create` → CI verde (fmt, clippy, test no `windows-latest`, shell `pwsh`) → merge squash → apagar a branch.
- **Sem remoto (modo direto):** mesma branch local → invariantes → `git switch main && git merge --squash passo/<NN>-<slug> && git commit`.
- **Conflito só no `Cargo.lock`:** aceitar o da `main` e rodar `cargo build` para regenerar.
- **Reverter um passo:** `git revert <commit do squash>`. Até o passo 15 (primeiro release) o esquema do banco pode ser alterado à vontade. Depois do release, só migrações novas, nunca editar as antigas.

## Grafo de dependências e ondas

```mermaid
graph TD
  P0[0 Fundação] --> P1[1 Especificação do legado]
  P0 --> P2[2 Oráculo e goldens]
  P1 --> P3[3 Domínio mc-core]
  P2 --> P3
  P3 --> P4[4 Cofre]
  P3 --> P5[5 Banco]
  P3 --> P6[6 Importadores de texto]
  P3 --> P7[7 QR, PDF e SEFAZ]
  P3 --> P9a[9a Regras: lançamentos e conciliação]
  P5 --> P8[8 Migração do legado]
  P9a --> P9b[9b Regras: análises e demo]
  P5 --> P12a[12a Casca: arquitetura e telas vazias]
  P5 --> P10[10 Sincronização e backup]
  P4 --> P10
  P8 --> P10
  P9b --> P11[11 Relatórios PDF/CSV]
  P12a --> P12b[12b Login, cofre e primeira execução]
  P4 --> P12b
  P8 --> P12b
  P9b --> P12b
  P12a --> P12c[12c Temas e conforto]
  P12a --> P13a[13a Contas e entradas]
  P12a --> P13b[13b Cartões, bancos, PIX]
  P12a --> P13c[13c Notas, lojas, gastos]
  P12a --> P13d[13d Extrato e saldos]
  P12a --> P13e[13e Dashboard e relatório]
  P12a --> P13f[13f Configurações]
  P12a --> P13g[13g Análises do mês e do ano]
  P12a --> P14[14 Integração Windows]
  P12b & P12c & P13a & P13b & P13c & P13d & P13e & P13f & P13g & P14 --> P15[15 MSI e release]
  P15 --> P16[16 Paridade, segurança e migração]
```

Dependências que não cabem no desenho: 6, 7 e 9a também dependem de 2 (goldens); 13a–13d dependem de 9a; 13c depende de 6 e 7; 13d depende de 6; 13e e 13g dependem de 9b e 11; 13f depende de 10; 14 depende de 9b, 10 e 11.

| Onda | Passos (paralelos dentro da onda) |
|---|---|
| 0 | 0 |
| 1 | 1, 2 |
| 2 | 3 |
| 3 | 4, 5, 6, 7, 9a |
| 4 | 8, 9b, 12a |
| 5 | 10, 11, 12b, 12c, 13a, 13b, 13c, 13d |
| 6 | 13e, 13f, 13g, 14 |
| 7 | 15 |
| 8 | 16 |

Caminho crítico: 0 → 1 → 3 → 9a → 9b → 11 → 13e/13g → 15 → 16 (o mesmo comprimento que 0 → 1 → 3 → 5 → 8 → 10 → 13f → 15 → 16).

**Regras para paralelismo sem conflito:**
- O passo 0 cria os módulos vazios de todos os crates e declara **todas** as dependências externas. Passos paralelos não editam `Cargo.toml`, `lib.rs` nem `main.rs`. Se precisarem de uma dependência nova, abrem um passo de ajuste `N.1` que entra na `main` antes.
- O passo 12a cria o arquivo de cada tela (`app/ui/telas/<tela>.slint` + `app/src/telas/<tela>.rs`), o registro de navegação e a interface `sistema` (bandeja, abrir com o Windows, notificações) com implementação vazia. Os passos 13x e 14 só preenchem os próprios arquivos.

**Modelo:** "forte" = o modelo mais capaz disponível (Opus); "padrão" = Sonnet.

---

## Passos

### Passo 0 — Fundação: repositório, toolchain e provas técnicas
- **Depende de:** respostas às perguntas para o autor · **Modelo:** forte · **Onda:** 0
- **Contexto:** não existe código Rust ainda; a máquina de desenvolvimento é Windows 11. Este passo cria o esqueleto do workspace (ver "Estrutura alvo") e prova as dependências de risco: SQLCipher compilando no Windows e Slint com fontes variáveis.
- **Tarefas:**
  1. Instalar `rustup` (toolchain estável MSVC), o Visual Studio Build Tools com a carga "Desenvolvimento para desktop com C++" e o **Strawberry Perl**. O `perl` do Git for Windows **não serve**: o OpenSSL recusa caminhos no estilo MSYS. Se precisar, apontar `OPENSSL_SRC_PERL` para o Strawberry.
  2. `git init minhas-contas-rs` na pasta escolhida; `git submodule add https://github.com/andrelnicolini/contas-simples reference` e fixar em `75135c1`.
  3. Workspace com os 7 crates `mc-*` e `app/`, com módulos vazios já declarados:
     - `mc-core`: `dinheiro, data, id, entidades, config, exemplo, demo, regras::{lancamentos, cartao, categorizacao, conciliacao, analises, avisos}`;
     - `mc-import`: `ofx, csv, texto, boleto, nfe, nfse, cupom, nfce, itens, qr, pdf, sefaz`;
     - `mc-legacy`: `formato, importar, exportar, descobrir`;
     - `mc-sync`: `pasta, backup`;
     - `mc-report`: `pdf, csv, graficos`.
  4. `[workspace.dependencies]` com todas as dependências previstas no plano (`serde`, `serde_json`, `chrono`, `chrono-tz`, `rusqlite`, `rusqlite_migration`, `argon2`, `chacha20poly1305`, `rand`, `secrecy`, `zeroize`, `zip`, `quick-xml`, `scraper`, `encoding_rs`, `image`, `rqrr`, `pdf-extract`, `lopdf`, `reqwest`, `slint`, `tray-icon`, `auto-launch`, `open`, `proptest`, `httpmock`, `tempfile` etc.), já listadas no `Cargo.toml` de cada crate que vai usá-las.
  5. `rust-toolchain.toml`, `rustfmt.toml`, lints do workspace (`unsafe_code = "forbid"` nos `mc-*`; `clippy::pedantic` em "warn" com exceções documentadas).
  6. Prova SQLCipher (`crates/mc-store/tests/prova_sqlcipher.rs`): cria um banco com chave crua, grava, fecha, reabre com a chave certa (lê) e com a errada (falha); faz uma cópia pela API de backup com o destino aberto com a mesma chave e confere que a cópia abre.
  7. Prova Slint (`app/`): janela "Minhas Contas" com **duas** fontes variáveis embutidas, trocando a fonte e o peso em tempo de execução.
  8. CI `.github/workflows/ci.yml` no `windows-latest` com `shell: pwsh`: fmt, clippy, test, com cache do cargo e Strawberry Perl.
  9. ADRs em `docs/adr/`: 0001 Slint, 0002 SQLCipher + envelope de chaves + `.mcbak`, 0003 centavos (e a exceção das parcelas) e datas, 0004 ids, `extras` e tipos do legado em `mc-legacy`.
  10. Copiar este plano para `plans/minhas-contas-rust.md` no repositório novo.
- **Verificação:** `cargo build --workspace` · `cargo test -p mc-store --test prova_sqlcipher` · `cargo run -p app` mostra a janela e troca a fonte · invariantes 1–4.
- **Critério de saída:** build e testes verdes no Windows local e no CI (se houver remoto); 4 ADRs escritos.
- **Plano B:** se o OpenSSL embutido não compilar mesmo com o Strawberry Perl, trocar para o SQLite3 Multiple Ciphers (sem OpenSSL) e registrar no ADR 0002.

### Passo 1 — Especificação do legado (dados, regras e telas)
- **Depende de:** 0 · **Modelo:** forte · **Onda:** 1 (paralelo com 2)
- **Contexto:** o app original guarda tudo em 17 coleções JSON e as regras estão espalhadas em ~4.100 linhas de JavaScript em `reference/index.html` (ver a tabela de linhas no Contexto global). Este passo **não escreve Rust**: produz a especificação que os passos 3, 5, 8, 9a, 9b e 13x vão seguir. Pode usar o agente `ecc:spec-miner`.
- **Tarefas:**
  1. `docs/legado/dados.md`: para cada coleção, todos os campos, tipos, obrigatoriedade, valores possíveis, referências (ex.: `catId → cats.id`) e onde são lidos e escritos (linhas). Marcar quais campos são **dinheiro**. Incluir `cfg` (todas as chaves de `CFG_PADRAO`; quais estão em `CFG_LOCAL`), perfis (o padrão sem prefixo), usuários, PIN e modo demo.
  2. `docs/legado/formatos.md`: backup automático v4 (com `perfil`), backup manual v4 (sem `perfil`), sync v5, store `anexos` do IndexedDB, exportações CSV (colunas, separador, BOM), exportação de configurações.
  3. `docs/legado/regras.md`: cada regra com entrada, saída, casos de borda e linha de origem: status de conta e de entrada, faturas e parcelas do cartão (piso decimal em `f64`), contas fixas, categorização aprendida, conciliação (`candidatos`, `ligar`, `autoConciliar`), saldo por banco, orçamentos, previsão de saldo negativo, lembretes, avisos e horário silencioso, resumo da semana, blocos do dashboard (calculados dentro de `renderPainel2`), relatório, anual, projeção, comparar, fechamento, motivos, comissões (viram entradas), migrações feitas em `carregar()`.
  4. `docs/legado/backup-v4.schema.json` (JSON Schema). A validação contra o backup demo acontece no passo 3, quando os goldens já existem.
  5. `docs/legado/telas.md`: as 22 telas (`data-view`), os diálogos e as funções transversais (busca Ctrl+K, atalhos, sons, filtros lembrados, tour, novidades, "Apagar tudo", PDF da tela), com uma tabela **tela/função → passo dono** (12a, 12b, 12c, 13a–13g, 14).
- **Verificação:** revisão cruzada: toda função listada existe no `index.html` (`rg -n "function <nome>" reference/index.html`), e toda `data-view` e todo `<dialog>` do HTML aparece em `telas.md` com um passo dono.
- **Critério de saída:** as 17 coleções e todas as chaves de `cfg` documentadas; nenhuma função de regra e nenhuma tela sem dono.

### Passo 2 — Oráculo de paridade e goldens
- **Depende de:** 0 · **Modelo:** padrão · **Onda:** 1 (paralelo com 1)
- **Contexto:** sem testes no original, a forma de garantir que o Rust faz o mesmo é **rodar o app original** e gravar as saídas. As funções e constantes de topo do `<script>` de `reference/index.html` ficam acessíveis pelo `page.evaluate` do Playwright, porque o código avaliado roda no escopo global. `uid()` usa `Date.now()` e `Math.random()`; `hoje()`, `diaNoMes` e `emSilencio` usam a hora local; há timers que gravam `cfg` sozinhos (`resumoSemana`, novidades).
- **Tarefas:**
  1. `tools/oraculo/` com `package.json` (Playwright + Chromium), `gerar.mjs` e `validar-schema.mjs` (valida goldens contra `docs/legado/*.schema.json`, se existirem).
  2. Contexto do navegador com `timezoneId: "America/Sao_Paulo"` e `locale: "pt-BR"`; `page.clock.install({ time })` antes de carregar; `Math.random` com semente fixa (via `addInitScript`); abrir `reference/index.html` por `file://`; depois de carregar, `page.clock.runFor(10000)` para os timers de abertura terminarem antes de qualquer leitura. Recarregar a página antes de cada grupo de goldens.
  3. Ligar o modo demo (`localStorage["contas-simples:demo"]="1"`) e recarregar. Exportar para `fixtures/golden/demo/<data>/`: snapshot do `localStorage`, `pacoteSync()` e o backup montado dentro do `evaluate` (`JSON.stringify({ versao: 4, perfil: nomePerfil(), ...db })`), porque `backupAuto` não roda fora do Electron.
  4. Fixtures sintéticas em `fixtures/entrada/`: OFX (2 bancos), CSV (com cabeçalho, sem cabeçalho, Crédito/Débito, linha de saldo, arquivo em windows-1252), linhas digitáveis de boleto (bancário e convênio), NF-e XML, NFS-e XML, texto de cupom, HTML de NFC-e de SP e de mais um estado, 2 PDFs de fatura/boleto, 2 imagens de QR de NFC-e. Nenhum dado real.
  5. Funções puras sobre cada fixture → `fixtures/golden/funcoes/<funcao>/<fixture>.json`: `parseOFX`, `parseCSV`, `lerTexto`, `parseValor`, `parseData`, `lerDinheiro`, `ehSaldo`, `lerBoleto`, `parseNFe`, `parseNFSe`, `parseCupomTexto`, `parseNFCeHtml`, `parseItens`, `chaveDesc`, o texto do pdf.js por PDF e o resultado de `lerQR` por imagem.
  6. Parcelas: 2.000 pares `(valor, n)` sorteados com semente fixa (valores de 0,01 a 50.000,00; n de 1 a 24) passados por `parcelas` → `fixtures/golden/regras/parcelas.json`.
  7. Regras sobre os dados demo → `fixtures/golden/regras/<data>/`: `statusConta` e `statusReceb` de cada item, faturas depois de `sincronizarFaturas`, `candidatos`/`autoConciliar` no extrato demo, `saldoBanco` de cada banco, `orcamentos(mês)`, `previsaoNegativa()`, `lembretesFontes()`, `lembreteSaldos()`, `textoAviso()`, `sugerirCat` para 20 descrições, e `gerarFixas` com a condição de `celular()` forçada.
  8. Dashboard e telas de análise: como os números são calculados dentro da renderização, gravar o **texto renderizado** de cada `[data-bloco]` do painel e das telas `relatorio`, `anual`, `projecao`, `comparar`, `fechamento` e `motivos` → `fixtures/golden/telas/<data>/<tela>.json`.
  9. CSVs: substituir `window.baixar` por uma função que captura nome e conteúdo, disparar as 3 exportações e gravar em `fixtures/golden/csv/<data>/`.
  10. Repetir os itens 3, 7, 8 e 9 para 3 datas fixas (15/12/2026 10:00, 01/01/2027 08:00, 31/12/2026 23:30) para pegar viradas de mês e de ano.
  11. `tools/oraculo/README.md`: como rodar e o que cada golden contém.
- **Verificação:** `node tools/oraculo/gerar.mjs` duas vezes seguidas gera arquivos idênticos (`git diff --exit-code fixtures/golden` depois da segunda vez).
- **Critério de saída:** goldens determinísticos versionados para todos os itens acima.

### Passo 3 — Domínio (`mc-core`): tipos e entidades
- **Depende de:** 1, 2 · **Modelo:** forte · **Onda:** 2
- **Contexto:** `mc-core` é puro (sem IO, sem banco) e segue `docs/legado/dados.md`. Dinheiro em `Centavos`, datas tipadas, ids preservados e `extras` para campos desconhecidos. Os tipos que leem o JSON antigo **não** ficam aqui (ficam em `mc-legacy`, passo 8).
- **Tarefas:**
  1. `dinheiro.rs`: `Centavos(i64)` com soma, subtração, porcentagem, formatação pt-BR (`R$ 1.234,56`) e leitura de texto digitado igual a `lerDinheiro`.
  2. `data.rs`: `AnoMes`, `add_meses`, `dia_no_mes` (dia 31 em fevereiro), `add_dias`; trait `Relogio` com `agora()`/`hoje()` em `America/Sao_Paulo` e um relógio fixo para testes.
  3. `id.rs`: `Id(String)` + gerador no formato de `uid()`.
  4. `entidades.rs`: uma struct por coleção (17), com campos de dinheiro em `Centavos` e `extras`.
  5. `config.rs`: `Config` tipada com os padrões de `CFG_PADRAO`, a lista `CFG_LOCAL` e `extras`.
  6. `Dados`: agregado com as 17 coleções (o equivalente ao objeto `db`).
  7. `exemplo.rs`: `Dados::exemplo()`, um conjunto pequeno e fixo que preenche as 17 coleções, para os testes dos passos 5, 10 e 12a.
  8. Portar para testes Rust os `console.assert` que tratam de dinheiro e datas.
- **Verificação:** `cargo test -p mc-core` · `node tools/oraculo/validar-schema.mjs` (o schema do passo 1 valida os backups demo do passo 2).
- **Critério de saída:** tipos cobrem todos os campos de `dados.md`; schema e goldens concordam.

### Passo 4 — Cofre (`mc-vault`): senha, chaves e recuperação
- **Depende de:** 3 · **Modelo:** forte · **Onda:** 3 (paralelo com 5, 6, 7, 9a)
- **Contexto:** cada perfil terá um banco SQLCipher. A chave do banco é aleatória e fica guardada **cifrada** em `perfis/<id>/chaves.json`, de duas formas: pela senha e por um código de recuperação. Trocar a senha só recifra a chave, sem reescrever o banco. As senhas do app antigo não migram (ver "Decisões").
- **Tarefas:**
  1. `chaves.json` versionado: parâmetros do Argon2id (padrão m=64 MiB, t=3, p=1, calibrados para ~0,5 s), sais, nonces e as duas cópias da chave cifradas com XChaCha20-Poly1305 (id do perfil como dado associado). Ao carregar, **recusar** parâmetros abaixo do mínimo (m=19 MiB, t=2).
  2. API: `criar(perfil, senha) -> (Cofre, CodigoRecuperacao)`, `desbloquear(senha)`, `trocar_senha`, `recuperar(codigo, nova_senha)`, `chave_banco() -> SecretBox<[u8; 32]>`, `exportar_envelope()` (cópia de `chaves.json` para o `.mcbak`).
  3. Código de recuperação: 24 caracteres em base32 em grupos (ex.: `ABCD-EFGH-…`), mostrado uma vez.
  4. Espera crescente após erros de senha (1 s, 2 s, 4 s… até 30 s) contada num arquivo **separado** (`tentativas.json`). O `chaves.json` só é regravado quando a senha muda, sempre de forma atômica (`.tmp` + rename).
  5. `zeroize` em tudo que é segredo.
- **Verificação:** `cargo test -p mc-vault` cobrindo: senha errada falha; troca de senha mantém a chave; recuperação funciona; `chaves.json` adulterado falha; parâmetros fracos são recusados; `tentativas.json` apagado não destrava nada que o `chaves.json` protege.
- **Critério de saída:** testes verdes e revisão com o agente `ecc:security-reviewer` sem achados críticos.

### Passo 5 — Banco (`mc-store`): esquema SQLCipher e repositórios
- **Depende de:** 3 · **Modelo:** padrão · **Onda:** 3
- **Contexto:** substitui o `localStorage`. Um arquivo `perfis/<id>/dados.db` por perfil, aberto com a chave crua vinda do cofre (este crate recebe a chave pronta e não conhece senha). Segue `docs/legado/dados.md`.
- **Tarefas:**
  1. Abrir com `PRAGMA key = "x'<hex>'"`, `journal_mode=WAL`, `foreign_keys=ON`, `secure_delete=ON`.
  2. Migração 001: uma tabela por coleção, com colunas tipadas para os campos usados em filtros e somas (dinheiro em `*_centavos INTEGER`, datas `TEXT` ISO) e coluna `extras TEXT NOT NULL DEFAULT '{}'`; `cfg(chave, valor_json)`; `meta(chave, valor)`; `anexos(id, dono_tipo, dono_id, nome, mime, dados BLOB, criado_em)`. Chaves estrangeiras só onde o legado garante integridade; o resto é validado no relatório de importação do passo 8.
  3. Repositórios por entidade (listar, buscar, inserir, atualizar, apagar) e `carregar_dados() -> Dados` / `gravar_dados(&Dados)` em transação.
  4. `copiar_cifrado(destino)`: cópia consistente pela API de backup do SQLite, com o destino aberto antes com a mesma chave.
  5. `verificar_integridade()` (`PRAGMA cipher_integrity_check` + `quick_check`) e índices para vencimento, mês, categoria e banco.
- **Verificação:** `cargo test -p mc-store` (ida e volta de `Dados::exemplo()`, chave errada falha, transação desfeita em erro, cópia cifrada abre com a chave e não abre sem).
- **Critério de saída:** `Dados::exemplo()` grava e volta idêntico; arquivo comprovadamente cifrado.

### Passo 6 — Importadores de texto (`mc-import`, parte 1)
- **Depende de:** 2, 3 · **Modelo:** padrão · **Onda:** 3
- **Contexto:** porta os leitores puros do original (linhas 3571–3645 e 4608–4830 de `reference/index.html`). Os goldens em `fixtures/golden/funcoes/` são a resposta certa. Mexe só em `crates/mc-import/src/{ofx,csv,texto,boleto,nfe,nfse,cupom,nfce,itens}.rs`.
- **Tarefas:** portar `lerTexto` (UTF-8 com volta para windows-1252, via `encoding_rs`), `parseOFX` (SGML sem fechamento de tags, FITID; o original **ignora o fuso** de `DTPOSTED`), `parseCSV` (cabeçalho por nome, sem cabeçalho, separadores `;` `,` tab, colunas Crédito/Débito, saldo, `ehSaldo`), `parseValor`/`parseData`, `lerBoleto` (linha digitável bancária e de convênio; o original **não** valida dígito verificador, então o Rust não pode recusar o que o original aceita), `parseNFe` e `parseNFSe` (XML com `quick-xml`), `parseCupomTexto`, `parseNFCeHtml` (`scraper`), `parseItens`. Saídas com `Centavos`. Testes por fixture contra os goldens e testes de propriedade (`proptest`) para nunca dar `panic` com entrada qualquer.
- **Verificação:** `cargo test -p mc-import` · todas as fixtures de texto iguais aos goldens.
- **Critério de saída:** todos os goldens de texto batem; nenhuma diferença sem registro em `docs/paridade.md`.

### Passo 7 — QR Code, PDF e consulta à SEFAZ (`mc-import`, parte 2)
- **Depende de:** 2, 3 · **Modelo:** padrão · **Onda:** 3
- **Contexto:** o original lê QR Code de foto com `jsQR` (uma redução para até 1.600 px), texto de PDF com `pdf.js` e busca a página da NFC-e na SEFAZ pelo processo Electron (`reference/main.js`, `nota:buscar`: só `http(s)` em domínio `.gov.br`, 20 s de tempo limite, até 3 MB, charset pelo cabeçalho ou pela tag `meta`). Mexe só em `crates/mc-import/src/{qr,pdf,sefaz}.rs`.
- **Tarefas:**
  1. `qr.rs`: `image` + `rqrr`, reduzindo para até 1.600 px como o original; testes com as imagens das fixtures.
  2. `pdf.rs`: extração de texto por linha (`pdf-extract`/`lopdf`). O que importa é o **resultado dos leitores** (boleto e fatura) ser igual ao do original, não o texto byte a byte.
  3. `sefaz.rs`: `reqwest` + `rustls`, lista de permissão `.gov.br`, limites iguais aos do original, `encoding_rs` para charset; teste com servidor HTTP local (`httpmock`); teste real com a SEFAZ marcado `#[ignore]`.
- **Verificação:** `cargo test -p mc-import` · `cargo test -p mc-import sefaz -- --ignored` (manual, com internet).
- **Critério de saída:** QR das fixtures lido; boletos e faturas em PDF das fixtures dão os mesmos dados que o original. Se a extração de PDF falhar em algum caso, registrar em `docs/paridade.md` e abrir passo de ajuste.

### Passo 8 — Migração do legado (`mc-legacy`)
- **Depende de:** 2, 3, 5 · **Modelo:** padrão · **Onda:** 4 (paralelo com 9b e 12a)
- **Contexto:** quem usa o app antigo tem backups automáticos em `Documentos/Minhas Contas/backups/minhas-contas-*.json` (v4, com `perfil` = **nome** do perfil, todos os perfis na mesma pasta, até 6 h de atraso), backups manuais (`minhas-contas-backup-AAAA-MM-DD.json`, v4 sem `perfil`) e talvez o arquivo de sincronização v5. Usuários, senhas e anexos **não** estão em nenhum deles.
- **Tarefas:**
  1. `formato.rs`: tipos que espelham o JSON antigo (reais em `f64`, ids e `extras`), com conversão para as entidades de `mc-core` e de volta.
  2. `importar.rs`: ler backup v4 (automático ou manual), sync v5 e snapshot do `localStorage` do oráculo, aplicando as mesmas migrações de `carregar()`; descartar `cfg.pin` e as chaves de `CFG_LOCAL` ligadas ao aparelho; gerar `dispositivo` novo.
  3. Relatório de migração: itens por coleção, referências quebradas, valores arredondados ao virar centavos.
  4. `exportar.rs`: `Dados` → sync v5 compatível com o APK (reais com 2 casas, ids e `extras` preservados, `CFG_LOCAL` fora).
  5. `descobrir.rs`: listar os backups da pasta padrão **agrupados por perfil**, com a data do mais novo de cada um.
- **Verificação:** `cargo test -p mc-legacy`: golden sync v5 → importar → exportar = igual (exceto `salvoEm` e `dispositivo`); backup demo → `Dados` → banco → `Dados` sem perda; pasta com backups de 2 perfis é agrupada certo.
- **Critério de saída:** ida e volta sem perda; relatório de migração legível. A falta dos anexos e das senhas fica registrada em `docs/paridade.md`.

### Passo 9a — Regras: lançamentos, cartão, categorização e conciliação
- **Depende de:** 2, 3 · **Modelo:** forte · **Onda:** 3
- **Contexto:** regras de negócio puras sobre `&Dados` + `Relogio`, sem banco. A especificação está em `docs/legado/regras.md`; a resposta certa, em `fixtures/golden/regras/`. Mexe só em `crates/mc-core/src/regras/{lancamentos,cartao,categorizacao,conciliacao}.rs`.
- **Tarefas:**
  1. `status_conta`, `status_receb`; `gerar_fixas` (no original só roda no celular desde a v1.36; manter por compatibilidade); comissões → entradas; banco padrão por categoria.
  2. `parcelas` com a exceção em `f64` (ver "Decisões"), `fatura_de`, `venc_fatura`, `sincronizar_faturas` (fatura vira conta a pagar e acompanha as compras enquanto não for paga).
  3. `chave_desc`, `aprender`, `sugerir_cat`.
  4. `candidatos`, `ligar`, `auto_conciliar` (deduplicação por FITID ou data+valor+descrição) e `saldo_banco`.
- **Verificação:** `cargo test -p mc-core regras` contra os goldens das 3 datas, incluindo as 2.000 parcelas do oráculo e um `proptest` comparando com a mesma fórmula.
- **Critério de saída:** todos os goldens de lançamentos, cartão, categorização e conciliação batem.

### Passo 9b — Regras: análises, avisos e modo demo
- **Depende de:** 9a · **Modelo:** padrão · **Onda:** 4
- **Contexto:** igual ao 9a, para as funções que só leem os dados e produzem números ou textos, mais o gerador de dados de demonstração. Mexe só em `crates/mc-core/src/regras/{analises,avisos}.rs` e `crates/mc-core/src/demo.rs`. Como no original os números do dashboard são calculados dentro da renderização, os goldens de `fixtures/golden/telas/` guardam o **texto** de cada bloco: o teste extrai os valores em reais e as porcentagens desse texto e compara com os números do Rust.
- **Tarefas:**
  1. `orcamentos(mês)`, `previsao_negativa`, `lembretes_fontes`, `lembrete_saldos`, `avisos_extras`, `texto_aviso`, `em_silencio` (horário que passa da meia-noite), `resumo_semana`.
  2. Um cálculo por bloco do dashboard (todos os de `BLOCOS`) e os números das telas relatório, anual, projeção, comparar, fechamento e motivos.
  3. `demo.rs`: portar `semearDemo` com relógio e sorteio injetáveis.
- **Verificação:** `cargo test -p mc-core regras::analises` · `cargo test -p mc-core regras::avisos` · `cargo test -p mc-core demo` (demo em Rust na data do golden = golden, comparando sem os ids).
- **Critério de saída:** todos os números e textos do dashboard, das telas de análise e dos avisos iguais aos do original.

### Passo 10 — Sincronização e backup (`mc-sync`)
- **Depende de:** 4, 5, 8 · **Modelo:** padrão · **Onda:** 5
- **Contexto:** o original sincroniza com o celular por uma pasta do Drive/OneDrive (`reference/main.js` `sync:*` e `index.html` 6328–6370) e faz backup automático em JSON. No app novo o backup é um `.mcbak` (ZIP com `manifesto.json`, cópia de `chaves.json` e `dados.db` cifrado). O arquivo de sincronização precisa continuar em JSON legível para o APK atual, então fica como **opção explícita**, desligada por padrão e com aviso de que esse arquivo não é cifrado.
- **Tarefas:**
  1. Sincronização com a semântica e as três decisões descritas em "Decisões": arquivo `minhas-contas-sync*.json` com `salvoEm` mais novo (ignorando arquivos pela metade), ignorar o próprio `dispositivo`, detectar conflito e devolver a escolha para a interface, backup antes de substituir, respeitar `syncCfg`, gravar 3 s depois da última mudança, gravação atômica, limite de 50 MB.
  2. Backup: `.mcbak` usando `copiar_cifrado` (passo 5) e `exportar_envelope` (passo 4); rodízio de 5 a 500 (padrão 30) **por perfil**; intervalo `backupHoras`; pasta escolhida com volta para a padrão se sumir (OneDrive desconectado).
  3. Restaurar um `.mcbak` numa pasta de dados vazia, com a senha da época do backup ou com o código de recuperação; "exportar JSON legível" com aviso.
- **Verificação:** `cargo test -p mc-sync` com pastas temporárias: conflito, arquivo velho, arquivo do mesmo aparelho, arquivo corrompido, rodízio por perfil, restauração numa pasta vazia com senha e com código de recuperação.
- **Critério de saída:** testes verdes e um arquivo de sincronização gerado pelo Rust aceito pelo `aplicarSync` do app original (rodado pelo oráculo).

### Passo 11 — Relatórios PDF e planilhas (`mc-report`)
- **Depende de:** 9b · **Modelo:** padrão · **Onda:** 5
- **Contexto:** o original "imprime a tela" em PDF (`printToPDF`) e gera um relatório automático **na primeira abertura de cada mês novo** (`pdf:auto`, pasta `Documentos/Minhas Contas/Relatorios`). No app novo os PDFs são gerados direto, a partir dos números do passo 9b.
- **Tarefas:**
  1. ADR 0005: motor de PDF. Prova com `typst` embutido (modelo `.typ` + fontes embutidas + gráficos em SVG) e com `printpdf`; escolher pela qualidade de tabela, acentos e tamanho do binário.
  2. PDFs do relatório do mês (seções configuráveis em Configurações › Relatórios), do anual e do fechamento, com gráficos em SVG gerados por código próprio. As outras telas não têm PDF; registrar em `docs/paridade.md`.
  3. Relatório automático do mês (`relAutoFeito`), sem perguntar onde salvar.
  4. CSVs iguais aos do original: lançamentos do período, notas e itens, relatório do mês (BOM UTF-8, separador `csvSep`, números com vírgula).
- **Verificação:** `cargo test -p mc-report` · CSVs **idênticos byte a byte** aos goldens de `fixtures/golden/csv/` · PDFs abertos e conferidos visualmente (registrar em `docs/paridade.md`).
- **Critério de saída:** CSVs idênticos; PDFs com todas as seções do original.

### Passo 12a — Casca do app: arquitetura, navegação e telas vazias
- **Depende de:** 3, 5 · **Modelo:** forte · **Onda:** 4
- **Contexto:** primeiro passo da interface Slint. Define a arquitetura que os passos 12b, 12c, 13a–13g e 14 vão seguir em paralelo. A lista de telas e de funções transversais, com o passo dono de cada uma, está em `docs/legado/telas.md`.
- **Tarefas:**
  1. Arquitetura: `AppEstado` (Rust) com `Store` + `Dados` em memória; adaptadores para `slint::VecModel`; comandos da interface → funções Rust; IO numa thread de trabalho com `slint::invoke_from_event_loop` para devolver o resultado. Documentar em `docs/adr/0006-arquitetura-ui.md`.
  2. Navegação: menu com `menuOrdem`/`menuCurto`, tela inicial configurável; serviços comuns: toasts, diálogo de confirmação, sons (`tocar`), atalhos de teclado (`ATALHOS`, com liga/desliga `atalhosOff`), busca rápida Ctrl+K, filtros lembrados por tela.
  3. **Esqueleto das 22 telas**: `app/ui/telas/<tela>.slint` + `app/src/telas/<tela>.rs` + registro de navegação.
  4. Interface `sistema` (`app/src/sistema/mod.rs`) com bandeja, abrir com o Windows, notificações, uma instância só e `--minimizado`, já chamada pelo `main.rs`, com implementação vazia (o passo 14 preenche).
  5. Variáveis globais de tema em Slint (cores, fonte, tamanho), com valores fixos (o passo 12c liga às configurações).
- **Verificação:** `cargo test -p app` (testes de estado sem janela, com `Dados::exemplo()`) · `cargo run -p app` navega pelas 22 telas vazias, abre a busca com Ctrl+K e mostra um toast.
- **Critério de saída:** todas as telas existem e são navegáveis; nenhum passo seguinte precisa mexer em `main.rs`, no registro de telas ou em `sistema/mod.rs`.

### Passo 12b — Login, cofre, primeira execução e modo demo
- **Depende de:** 12a, 4, 8, 9b · **Modelo:** forte · **Onda:** 5
- **Contexto:** o original tem perfis e usuários (cada usuário abre um perfil), PIN de tela, bloqueio por inatividade (`bloqueio` minutos), modo discreto (valores ocultos), modo demo, onboarding de 3 passos e tour guiado. No app novo cada perfil é um banco cifrado (passo 4). As senhas antigas não migram. Mexe só em `app/ui/telas/{acesso,primeira}.slint` e `app/src/acesso/`.
- **Tarefas:**
  1. **Primeira execução:** criar perfil e senha **ou** importar do app antigo: pedir antes para o usuário clicar em "Backup agora" no app antigo; listar os backups agrupados por perfil (passo 8); escolher quais perfis importar; criar uma senha nova para cada um; mostrar o relatório de migração e o código de recuperação, exigindo confirmação.
  2. Login (escolher perfil + senha), recuperação, troca de senha, vários perfis.
  3. PIN como desbloqueio rápido só enquanto o app está aberto (a chave continua em memória), com hash Argon2id guardado **dentro** do banco cifrado; bloqueio por inatividade; modo discreto.
  4. Modo demo: banco em memória preenchido por `mc-core::demo`.
  5. Onboarding de 3 passos e tour guiado.
- **Verificação:** `cargo test -p app acesso` · roteiro manual: criar perfil, sair, entrar, errar a senha (ver a espera), recuperar com o código, importar um backup demo de 2 perfis, abrir o demo.
- **Critério de saída:** login e cofre funcionando de ponta a ponta, incluindo a importação.

### Passo 12c — Temas, fontes e conforto
- **Depende de:** 12a · **Modelo:** padrão · **Onda:** 5
- **Contexto:** o original tem temas prontos (`TEMAS`: tema claro/escuro, cor de destaque, cor do menu e dos ícones), 24 fontes, tamanho de letra (mínimo 16 px), altura de linha, maiúsculas e zoom de 50% a 200%. Mexe só em `app/ui/tema/` e `app/src/tema.rs`.
- **Tarefas:** ligar as variáveis globais de tema do passo 12a às configurações; aplicar os temas de `TEMAS`; trocar entre as 24 fontes embutidas; tamanho, linha, maiúsculas e zoom.
- **Verificação:** `cargo run -p app`: trocar cada tema e 3 fontes, mudar o zoom, conferir que vale em todas as telas.
- **Critério de saída:** todas as opções de Configurações › Conforto e dos temas funcionam.

### Passos 13a–13g — Telas (paralelos entre si)
**Contexto comum:** a casca (passo 12a) já criou o arquivo de cada tela e os serviços comuns. Cada passo preenche **só as próprias telas** (`app/ui/telas/<tela>.slint` e `app/src/telas/<tela>.rs`) usando as regras de `mc-core` e o `Store`. A referência visual e de comportamento é o app original: abrir `reference/index.html` no navegador com o modo demo e comparar tela a tela. Paridade conferida pela lista em `docs/legado/telas.md`. Modelo: padrão.

- **13a — `contas`, `receb`, `entradas`, `categorias`, `comissoes`.** Depende de 12a, 9a. Onda 5. Inclui: filtros, marcar paga, contas de vários meses, ações em várias contas de uma vez, campos de dinheiro, sugestão de categoria, fontes de entrada, lançamento rápido (favoritos), comissões (cada venda vira uma entrada a receber).
- **13b — `cartoes`, `bancos`, `pix`.** Depende de 12a, 9a. Onda 5. Inclui: cartões e faturas, compras no cartão, cofrinhos/aplicações, contas bancárias e contas de quem eu pago, chaves PIX minhas e de terceiros.
- **13c — `notas`, `lojas`, `gastos`.** Depende de 12a, 9a, 6, 7. Onda 5. Inclui: o fluxo "Enviar nota, cupom ou fatura" (foto com QR → SEFAZ; PDF; XML; texto), "onde gastei" (lojas) e "com o que gastei" (itens). Anexos guardados na tabela `anexos` do banco.
- **13d — `extrato`, `saldos`.** Depende de 12a, 9a, 6. Onda 5. Inclui: importar OFX/CSV, lançamentos do extrato, conciliação, "Saldo: banco × app", saldos do fim do mês.
- **13e — `painel`, `relatorio`.** Depende de 12a, 9b, 11. Onda 6. Inclui: todos os blocos do dashboard com ordem configurável (`painelOrdem`), gráficos desenhados com `Path` do Slint, relatório do mês com botões de PDF e CSV.
- **13f — `config`, `sobre`.** Depende de 12a, 10. Onda 6. Inclui todas as seções de Configurações (Dashboard, Menu, Banco padrão por categoria, Lançamento rápido, Relatórios, Comportamento, Perfil, Backup, Sincronização, abrir com o Windows pela interface `sistema`), exportar/importar configurações, "Apagar tudo" (com confirmação dupla), Meu perfil (dados pessoais e endereços com CEP via ViaCEP), Ajuda e Novidades.
- **13g — `anual`, `comparar`, `projecao`, `fechamento`, `motivos`.** Depende de 12a, 9b, 11. Onda 6. Inclui os PDFs do anual e do fechamento.

**Verificação de cada um:** `cargo test -p app` · roteiro manual com o modo demo, lado a lado com o original, marcando cada item das telas em `docs/legado/telas.md`.
**Critério de saída de cada um:** todos os itens das suas telas marcados ou registrados em `docs/paridade.md`.

### Passo 14 — Integração com o Windows
- **Depende de:** 12a, 9b, 10, 11 · **Modelo:** padrão · **Onda:** 6 (paralelo com 13e–13g; mexe só em `app/src/sistema/` e `tools/dev-atalho.ps1`)
- **Contexto:** o original abre com o Windows (normal ou minimizado perto do relógio com `--minimizado`), tem ícone na bandeja, notificações de contas vencendo no `horaAviso` (fora do horário silencioso), resumo da semana, rotina de hora em hora (avisos, backup automático, relatório do mês novo), abre links `https` no navegador e verifica versão nova no GitHub. A interface `sistema` já foi criada vazia no passo 12a.
- **Tarefas:** bandeja (`tray-icon`: abrir/sair); `--minimizado`; abrir com o Windows (`auto-launch`, `HKCU\…\Run`, normal ou minimizado); notificações nativas com o AppUserModelID `com.andre.contassimples.rs`; `tools/dev-atalho.ps1`, que cria um atalho no Menu Iniciar com esse id para testar notificações antes do MSI; rotina de hora em hora (avisos, backup, relatório do mês novo; **sem** ler a sincronização em segundo plano); uma instância só (a segunda traz a janela para frente); abrir links externos (`open`); aviso de versão nova pelas releases do repositório novo.
- **Verificação:** roteiro manual no Windows: ligar/desligar "abrir com o Windows" e reiniciar; rodar `tools/dev-atalho.ps1` e receber a notificação no horário; tentar abrir duas instâncias.
- **Critério de saída:** todos os comportamentos acima conferidos.

### Passo 15 — Instalador MSI e release
- **Depende de:** 12b, 12c, 13a–13g, 14 · **Modelo:** padrão · **Onda:** 7
- **Contexto:** o original gera MSI com o `electron-builder` (`reference/.github/workflows/msi.yml`): instalação por usuário, atalhos "Minhas Contas" na área de trabalho e no Menu Iniciar.
- **Tarefas:** `cargo-wix` com **modelo WiX próprio** para instalação por usuário (o modelo padrão instala para a máquina toda); atalho no Menu Iniciar com a propriedade `System.AppUserModel.ID` = `com.andre.contassimples.rs`; atalho na área de trabalho; ícone (`reference/build/icon.ico` se o autor permitir, senão um ícone novo); `UpgradeCode` fixo; versão do `Cargo.toml`; build `--release` com LTO e `strip`; instalar o WiX Toolset explicitamente no CI; workflow de release por tag `v*` que anexa o MSI; desinstalar **não** apaga `%APPDATA%\MinhasContas`; nota sobre assinatura de código (sem certificado, o Windows mostra o aviso do SmartScreen).
- **Verificação:** instalar, abrir, receber uma notificação, atualizar para uma versão maior, desinstalar e conferir que os dados ficaram.
- **Critério de saída:** MSI instalável; tamanho do binário anotado no README.

### Passo 16 — Paridade, segurança e ensaio da migração
- **Depende de:** 15 · **Modelo:** forte · **Onda:** 8
- **Contexto:** última barreira antes de usar no dia a dia. Junta tudo o que foi registrado em `docs/paridade.md`.
- **Tarefas:**
  1. Roteiro completo lado a lado (original × novo) com o modo demo nas 22 telas.
  2. Ensaio com dados reais **fora do repositório**: o usuário importa o próprio backup e confere totais do mês, contas em aberto, faturas e saldos.
  3. Revisões com os agentes `ecc:security-reviewer` e `ecc:rust-reviewer`; corrigir achados críticos e altos.
  4. Desempenho: abrir em menos de 1 s com 10 mil lançamentos; gravar sem travar a tela.
  5. Depois da migração conferida, oferecer (com confirmação) apagar as cópias em texto puro: os backups JSON antigos em `Documentos/Minhas Contas/backups` (muitas vezes sincronizados com o OneDrive) e os dados do app antigo.
  6. `docs/migrar.md` para o usuário final: como sair do app antigo, o que acontece com os anexos e as senhas, e como manter a sincronização com o celular.
- **Verificação:** todos os invariantes · checklist de `docs/paridade.md` 100% resolvido ou aceito pelo usuário.
- **Critério de saída:** o usuário aprova o uso diário.

---

## Riscos principais

| Risco | Impacto | Mitigação |
|---|---|---|
| OpenSSL embutido não compila no Windows | Bloqueia o passo 0 | Strawberry Perl (não o do Git); plano B: SQLite3 Multiple Ciphers |
| Extração de texto de PDF diferente do pdf.js | Boletos/faturas em PDF lidos pior | Comparar o resultado final dos leitores; registrar casos em `docs/paridade.md` |
| Sincronização com o APK exige arquivo JSON legível | Dados expostos na nuvem | Opção desligada por padrão, com aviso; o Android nativo futuro usa arquivo cifrado |
| Arredondamento das parcelas diferente do APK | Faturas regravadas a cada sincronização | Exceção em `f64` copiando a fórmula do JS, testada contra 2.000 casos do oráculo |
| Senha esquecida | Perda dos dados | Código de recuperação obrigatório; `.mcbak` restaura com ele |
| Pasta de dados perdida (disco) | Backups ilegíveis | O `.mcbak` leva a cópia de `chaves.json`; restauração testada numa pasta vazia |
| Anexos e senhas do app antigo não migram | Comprovantes ficam no app antigo; senha nova por perfil | Documentar; manter o app antigo instalado para consulta |
| Notificações do Windows sem atalho com o id do app | Avisos não aparecem | Atalho de desenvolvimento (passo 14) e no MSI (passo 15) |
| Paridade visual do dashboard em Slint | Muito trabalho de interface | Goldens garantem os números; a aparência é conferida por roteiro e pode evoluir depois |
| Licença | Dúvida sobre o que pode ser distribuído | Definir com o autor antes do passo 0 |

## Protocolo de mutação do plano

- **Dividir** um passo: criar `Na`, `Nb` com dependências explícitas e registrar no log abaixo.
- **Inserir** um passo de ajuste: numerar como `N.1` e dizer quem depende dele.
- **Pular** um passo: só com motivo e com as saídas dele substituídas por outra fonte.
- **Reordenar:** só se o grafo continuar válido (nenhum passo antes das próprias dependências).
- **Abandonar** o plano: registrar o motivo e o último passo concluído.
- Toda mudança vai para o log abaixo, com data e motivo.

## Log de mudanças do plano

| Data | Mudança | Motivo |
|---|---|---|
| 2026-12-21 | Plano criado (23 passos, 9 ondas) | Proposta inicial |
| 2026-12-21 | Revisão adversarial: 1 crítico, 5 altos, 6 médios, 3 baixos. Correções: `.mcbak` leva a cópia das chaves e restaura numa pasta vazia; senhas antigas não migram (usuários não estão nos backups); backups agrupados por perfil; demo movido para o 9b e conciliação adicionada ao 9a; goldens novos (parcelas, CSV, texto dos blocos, `gerarFixas` forçado) e oráculo determinístico (`clock.install`, fuso e idioma fixos); tipos do JSON antigo movidos para `mc-legacy`; exceção das parcelas em `f64`; passo 13g e donos para busca, atalhos, sons, filtros, tour, "Apagar tudo", exportar configurações e resumo da semana; decisões de sincronização fixadas; passo 12 dividido em 12a/12b/12c; dependências declaradas no passo 0; Strawberry Perl, AppUserModelID próprio, modelo WiX por usuário; contador de tentativas separado, parâmetros mínimos do Argon2 e PIN dentro do banco; correções de fatos (24 fontes, ~17 asserts, OFX ignora fuso, boleto sem dígito verificador, NFS-e em XML, relatório na primeira abertura do mês) | Revisão do ECC Blueprint |
| 2026-12-21 | Agora com 26 passos em 9 ondas | Divisão do 12 e inclusão do 13g |
| 2026-12-21 | Versão para o autor: tirados os detalhes da máquina de quem propôs; decisões abertas viraram perguntas ao autor | Envio como sugestão no repositório |

## Adaptações ao executar (Fechou a Conta!)

| Data | Mudança | Motivo |
|---|---|---|
| 2026-12-21 | App renomeado para **Fechou a Conta!**; crates `fc-*` no lugar de `mc-*`; repositório `fechou-a-conta-rs`; backup `.fcbak`; pasta `%APPDATA%\FechouAConta\` | Novo nome do app (v1.44.0) |
| 2026-12-21 | `reference/` fixado em `9c50d09` (v1.44.0), não em `75135c1` | Inclui o leitor único de documentos (CT-e, DARF/guias, boletos, recibos) e o OCR, que entram no escopo do `fc-import` e da tela 13c |
| 2026-12-21 | `reqwest` com `native-tls` (SChannel do Windows) em vez de `rustls` | `rustls` 0.13 usa `aws-lc-rs`, que pede CMake/NASM para compilar; o SChannel já vem no Windows |
| 2026-12-21 | `rusqlite` 0.43 (não 0.44) | `rusqlite_migration` 2.9 exige 0.43 e só pode haver uma `libsqlite3-sys` |
| 2026-12-21 | Estilo Slint fixo `fluent-light` | O padrão segue o tema escuro do Windows |
| 2026-12-21 | Tabelas guardam a entidade inteira em `dados` (JSON nativo, dinheiro em centavos) e as colunas de filtro/soma (`venc`, `valor_centavos`, `cat_id`…) são **colunas geradas** pelo SQLite a partir dele; `ordem INTEGER PRIMARY KEY` com índice não único em `id` | Uma fonte só (as colunas nunca divergem do JSON), nenhum campo se perde, e um id repetido no backup antigo não impede a importação |
| 2026-12-21 | Constantes do original (`CFG_PADRAO`, `CFG_LOCAL`, categorias e fontes iniciais) lidas de `fixtures/golden/constantes.json`, gravado pelo oráculo | Mesmos valores do original sem copiar à mão |
| 2026-12-21 | Argon2id com parâmetros fixos (64 MiB, t=3) em vez de calibrados | Calibrar se o desbloqueio ficar lento em PCs fracos |
| 2026-12-22 | Tour guiado sai do 12c e vai para o 13f; sons saem do 12c e vão para o 14 | O tour aponta para as telas, que só ficam prontas no 13; os sons tocam junto com as notificações |
| 2026-12-22 | O painel de aparência (12c) fica em `app/ui/aparencia.slint` e aparece em Configurações até o 13f montar as seções | O 12c precisava de uma tela para conferir as opções |
| 2026-12-22 | O 13a sai em partes: parte 1 é "Contas a pagar" (cartões, formulário, blocos com filtros, pagar com desconto, desfazer, editar, copiar, excluir); parte 2 traz lote, "Todas as próximas", ações em várias e o painel lateral; depois receb, entradas, categorias e comissões | Cada parte é conferida na janela antes de seguir; as telas se redesenham pelo `telas::mostrar`, chamado a cada mudança do estado |

Plano original: Carlos Guilherme Klein — https://gist.github.com/carlosguilhermeklein/34a57d470310017b2a457efe62d505d8
