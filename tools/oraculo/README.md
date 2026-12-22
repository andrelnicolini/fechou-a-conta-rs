# Oráculo de paridade

Roda o app original (`reference/index.html`) num Chromium automatizado e grava as respostas dele em `fixtures/golden/`. A versão em Rust só é aceita quando dá as mesmas respostas (ou quando a diferença está registrada em `docs/paridade.md`).

```powershell
cd tools/oraculo
npm install
npx playwright install chromium
node fixtures.mjs   # (re)gera fixtures/entrada: arquivos sintéticos, nenhum dado real
node gerar.mjs      # (re)gera fixtures/golden
```

**Determinismo:** fuso `America/Sao_Paulo`, idioma `pt-BR`, relógio fixo (`page.clock.setFixedTime`), `Math.random` com semente fixa e modo demo. Rodar duas vezes seguidas gera arquivos idênticos. Os goldens nunca são editados à mão.

| Pasta | O que tem |
|---|---|
| `funcoes/<função>/<arquivo>.json` | Cada leitor sobre cada arquivo de `fixtures/entrada/`: `lerTexto`, `parseOFX`, `parseCSV`, `parseNFe`, `parseNFSe`, `parseCTe`, `parseNFCeHtml`, `parseCupomTexto`, `parseItens`, `tipoPorTexto`, `dadosDoTexto`, `textoPdfLegivel`, `lerBoleto`, `linhaDigitavel`, `lerDocumento`; e valores soltos (`parseValor`, `lerDinheiro`, `parseData`, `ehSaldo`, `chaveDesc`, `chaveValida`) |
| `regras/parcelas.json` | 2.000 pares (valor, nº de parcelas) sorteados com semente fixa e as parcelas calculadas |
| `demo/<data>/` | `localStorage` do modo demo, `pacoteSync()` (sync v5) e o backup v4 |
| `regras/<data>/` | `statusConta`, `statusReceb`, faturas, parcelas das compras, `candidatos` e conciliação, `saldoBanco`, `orcamentos`, `previsaoNegativa`, `lembretesFontes`, `lembreteSaldos`, `textoAviso`, `sugerirCat` (20 descrições), `gerarFixas` (com a condição do celular forçada) |
| `telas/<data>/<tela>.json` | Texto mostrado em cada bloco do dashboard e nas telas relatório, anual, projeção, comparar, fechamento e motivos (os números são calculados dentro da renderização) |
| `csv/<data>/` | As 3 exportações CSV (relatório do mês, lançamentos, notas e itens) |

Datas fixas: 15/12/2026 10:00, 01/01/2027 08:00 e 31/12/2026 23:30 (viradas de mês e de ano).

**Ainda não cobre:** imagens de QR Code (`lerQR`) e OCR; entram quando os leitores de imagem forem portados (passo 7).
