# ADR 0001 — Interface nativa em Slint

**Situação:** aceita (2026-12-21)

**Contexto.** O app atual roda em Electron: leva um navegador inteiro (instalador de ~80 MB) e o código fica legível na pasta do app.

**Decisão.** Interface em Slint (`.slint` declarativo, compilado no binário), sem webview. As 24 fontes variáveis do app original são convertidas de `.woff2` para `.ttf` por `tools/fontes` e embutidas. Estilo fixo `fluent-light`; os temas do app vêm por propriedades globais.

**Prova (passo 0).** Janela "Fechou a Conta!" com Inter e Lora embutidas, trocando fonte e peso (100–900) em execução; acentos conferidos.

**Consequências.** Gráficos do dashboard desenhados com `Path`. Paridade visual exata com o HTML não é meta: os números são garantidos pelos goldens; a aparência é conferida por roteiro.

**Atualização (0.9.0, 2026-12-27).** Ficou só a Jost (e a cópia dela em maiúsculas): os temas e a escolha de fonte saíram.
