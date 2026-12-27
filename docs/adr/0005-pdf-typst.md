# ADR 0005 — PDFs com Typst embutido

**Situação:** aceita (2026-12-21)

**Contexto.** O original "imprime a tela" com o Chromium do Electron (`printToPDF`). Sem webview, o app novo gera os PDFs direto, a partir dos números do passo 9b: relatório do mês, anual e fechamento, com tabelas longas, gráficos e acentos. Regra do projeto: nada de texto cortado.

**Provas (passo 11, mesmo conteúdo: título, tabela de 5 categorias com total em negrito, gráfico de barras em SVG).**

| | Typst 0.15.1 (`typst` + `typst-pdf`) | printpdf 0.14 |
|---|---|---|
| Tabela, alinhamento à direita, quebra de linha e de página | automáticos | posição de cada texto calculada à mão; sem quebra de linha nem de página |
| Acentos e `#*_$ [x]` nos dados | certos (dados entram por `json()`, sem escapar nada) | certos |
| Inter variável do app (`app/fonts/inter.ttf`) | regular e negrito | só o peso padrão |
| Gráficos | SVG direto (`image()`) | desenhar com operações de linha |
| Tamanho (executável de prova, release + LTO) | 36 MB (14 MB compactado) | 2,4 MB (1 MB compactado) |
| Tempo de um relatório | ~15 ms | — |

**Decisão.** Typst embutido em `fc-report`. Cada PDF é um modelo `.typ` compilado no binário (`include_str!`) que lê os números de um `dados.json` virtual; os gráficos são SVG gerados por código próprio (`graficos.rs`). Fontes: as mesmas TTF que o app já embute (Inter), sem as fontes do `typst-assets`. Nada é lido do disco nem da rede: o `World` só conhece o modelo, o JSON e os SVG.

**Consequências.** O executável fica ~34 MB maior; o instalador continua bem menor que o do Electron (~80 MB). O `typst` não tem recursos para desligar (bibliografia, realce de código e plugins vêm juntos). Os modelos são texto e podem ser revistos sem mexer em Rust; os números continuam garantidos pelos goldens do passo 9b, e o PDF é conferido visualmente.

**Atualização (0.9.0, 2026-12-27).** A letra dos PDFs passou de Inter para a Jost em maiúsculas do app (`app/fonts/maiusculas/jost.ttf`).
