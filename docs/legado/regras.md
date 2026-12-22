# Regras do app original (v1.44.0)

Linhas de `reference/index.html`. Golden = arquivo em `fixtures/golden/` que fixa o comportamento.

## Base

| Regra | Linha | Comportamento | Golden |
|---|---|---|---|
| `round2` | 2451 | `Math.round(n * 100) / 100` (arredondamento do JS: meio para +∞, com erro de `f64`) | — |
| `soma` | 2471 | soma em `f64` e `round2` no fim | — |
| `hoje` | 2462 | data local `AAAA-MM-DD` | — |
| `dias(de, ate)` | 2470 | `round((ate − de) / 86.400.000)` sobre datas UTC | — |
| `addMeses` | 2477 | mantém o dia; se não existe, último dia do mês (31/01 + 1 = 28/02) | — |
| `addDias` | 2482 | aritmética em UTC | — |
| `diaNoMes(ym, d)` | 2937 | dia `d` limitado ao último dia do mês | — |
| `lerDinheiro` | 2484 | tira `R$` e espaços; com vírgula: pontos são milhar; sem vírgula, `1.234` = 1234; `NaN` se inválido | `funcoes/lerDinheiro/soltos.json` |
| `parseValor` | 3571 | valores de extrato/nota (aceita parênteses, sinal) | `funcoes/parseValor/soltos.json` |
| `parseData` | 3616 | `dd/mm/aa(aa)` com `/ . -`; ISO; senão `null` | `funcoes/parseData/soltos.json` |
| mês financeiro | ~2915 | `cfg.diaInicio` (1–28): o "mês M" vai de D/M até D−1/M+1 (`faixaMes`, `noMes`, `mesDe`) | telas |

## Lançamentos

| Regra | Linha | Comportamento | Golden |
|---|---|---|---|
| `statusConta` | 2857 | paga → `paga`; `dias(hoje, venc) < 0` → `vencida`; `≤ cfg.alerta` → `vence`; senão `aberta` | `regras/<data>/statusConta.json` |
| `statusReceb` | 2862 | recebido → `recebido`; `data < hoje` → `atrasado`; senão `previsto` | `regras/<data>/statusReceb.json` |
| pagamento com desconto | 4798 | ao pagar com valor menor: `valorOriginal` = valor da conta, `valor` = pago, `motivoDesc` obrigatório; `economia = valorOriginal − valor`; desfazer devolve o original | — |
| contas fixas `gerarFixas` | 2940 | **só no celular**; cria contas das fixas ativas até o mês seguinte, avançando `geradoAte` (mês excluído não volta) | `regras/<data>/gerarFixas.json` |
| comissões | 4578 | cada venda vira entrada `comissao: true`, `valor = venda × pct / 100` | — |

## Cartão

| Regra | Linha | Comportamento | Golden |
|---|---|---|---|
| `faturaDe` | 3027 | compra antes do dia de fechamento → fatura do mês; senão do mês seguinte | — |
| `vencFatura` | 3029 | vence no mesmo mês se `vence > fecha`, senão no seguinte | — |
| `parcelas` | 3030 | `base = floor(valor / n × 100) / 100` em `f64`; a última = `round2(valor − base × (n−1))`; acha o cartão em `db.cartoes` | `regras/parcelas.json` (2.000 casos), `regras/<data>/parcelasDemo.json` |
| `sincronizarFaturas` | 3039 | soma as parcelas por cartão+mês; cria/atualiza a conta `💳 Fatura <cartão> (mmm/aa)` enquanto não paga; apaga fatura sem compras e não paga; categoria = a que tem "cartao" no nome | `regras/<data>/faturas.json` |

## Categorização

| Regra | Linha | Comportamento | Golden |
|---|---|---|---|
| `chaveDesc` | 2956 | sem acento, minúsculas, sem dígitos e `/.,:;()*#_-`, espaços colapsados, até 60 caracteres | `funcoes/chaveDesc/soltos.json` |
| `aprender` | 2957 | chave ≥ 3 letras: cria ou troca a regra | — |
| `sugerirCat` | 2965 | regras cuja chave contém ou está contida na da descrição (e cuja categoria existe); a mais longa ganha | `regras/<data>/sugerirCat.json` |

## Conciliação e saldos

| Regra | Linha | Comportamento | Golden |
|---|---|---|---|
| `candidatos(l)` | 3682 | saída → contas, entrada → receb; não usados; mesmo valor absoluto; `|dias| ≤ cfg.janela`; mais perto primeiro | `regras/<data>/candidatos.json` |
| `ligar` | 3692 | guarda `antes {ok, bancoId}`; marca paga/recebida (salvo `pagarAoConciliar === false`); `bancoId` do extrato | — |
| `autoConciliar` | 3699 | só liga quando o lançamento tem um único candidato e esse candidato não serve a outro lançamento pendente | `regras/<data>/extratoConciliado.json` |
| `saldoBanco(b, ate)` | 2903 | `saldoInicial + recebidos − pagas − aplicações` até `ate`, ignorando o que é anterior a `b.dataSaldo` | `regras/<data>/saldoBanco.json` |
| `ehSaldo` | 3623 | descrição começa com "saldo" ou "s a l d o" | `funcoes/ehSaldo/soltos.json` |

## Análises e avisos

| Regra | Linha | Golden |
|---|---|---|
| `gastoCat`, `orcamentos(m)` | 3296, 3300 | `regras/<data>/orcamentos.json` |
| `lembretesFontes` (fontes com `lembrete` sem entrada no mês) | 3303 | `regras/<data>/lembretesFontes.json` |
| `textoAviso` (texto da notificação diária) | 3319 | `regras/<data>/textoAviso.json` |
| `emSilencio` (horário silencioso `silencioDe`–`silencioAte`) | 3336 | — |
| `previsaoNegativa` | 3423 | `regras/<data>/previsaoNegativa.json` |
| `lembreteSaldos` (saldos do fim do mês que faltam) | 3434 | `regras/<data>/lembreteSaldos.json` |
| `backupAuto` (intervalo, rodízio) | 3309 | — (Electron) |
| `renderPainel2` — todos os blocos do dashboard; os números são calculados dentro da renderização | 3881 | `telas/<data>/painel.json` |
| `lancamentosMes`, `renderRelatorio` | 3951, 3957 | `telas/<data>/relatorio.json`, `csv/<data>/relatorio-MES.csv` |
| `renderAnual` | 4150 | `telas/<data>/anual.json` |
| `renderProjecao`, `renderComparar`, `renderFechamento` | 3074, 3098, 3145 | `telas/<data>/{projecao,comparar,fechamento}.json` |
| `renderMotivos` | 5954 | `telas/<data>/motivos.json` |
| `resumoSemana` | 6854 | — |
| `rotina` (de hora em hora: avisos, backup, relatório do mês novo na 1ª abertura do mês) | 6883 | — |

## Leitores

| Leitor | Linha | Golden |
|---|---|---|
| `lerTexto` (UTF-8, senão windows-1252) | 3677 | `funcoes/lerTexto/*` |
| `parseCSV`, `parseOFX` | 3641, 3666 | `funcoes/parseCSV/*`, `funcoes/parseOFX/*` |
| `parseNFe` (NF-e e NFC-e em XML) | 2974 | `funcoes/parseNFe/*` |
| `parseNFSe` (ABRASF e nacional) | 4864 | `funcoes/parseNFSe/*` |
| `parseCTe` | 5089 | `funcoes/parseCTe/*` |
| `lerBoleto` (47 e 48 dígitos; fator de vencimento com a virada de 22/02/2025; **sem** conferir dígito verificador) | 4644 | `funcoes/lerBoleto/boletos.json` |
| `parseCupomTexto`, `parseNFCeHtml`, `lerCupom` (QR → SEFAZ) | 4729, 4760, 4779 | `funcoes/parseCupomTexto/*`, `funcoes/parseNFCeHtml/*` |
| `tipoPorTexto`, `dadosDoTexto`, `lerDocumento` (leitor único, OCR Tesseract) | 4958, 4972, 5035 | `funcoes/{tipoPorTexto,dadosDoTexto,lerDocumento}/*` |
| `chaveValida` (dígito verificador mod 11 da chave de 44) | ~4920 | `funcoes/chaveValida/soltos.json` |
| `textoPdfLegivel` (pdf.js, linhas agrupadas por y) | 4708 | `funcoes/textoPdfLegivel/*` |
| `parseItens` (itens digitados) | 5428 | `funcoes/parseItens/texto-itens.json` |
| `lerQR` (jsQR, imagem reduzida até 1.600 px) | 2996 | pendente (passo 7) |
