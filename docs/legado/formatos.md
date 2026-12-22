# Formatos de arquivo do app original

| Formato | Conteúdo | Onde |
|---|---|---|
| **Backup automático v4** | `{versao: 4, perfil: <nome do perfil>, ...db}` (as 17 coleções) em `Documentos/Minhas Contas/backups/minhas-contas-AAAA-MM-DD_HHMMSS.json`; rodízio de `backupManter` arquivos (padrão 30, de 5 a 500) a cada `backupHoras` (padrão 6 h); todos os perfis na mesma pasta | `backupAuto` (Electron) |
| **Backup manual v4** | `{versao: 4, ...db}` sem `perfil`, `JSON.stringify(…, null, 2)`, nome `minhas-contas-backup-AAAA-MM-DD.json` | `btExport` (~6459) |
| **Sync v5** | `{versao: 5, salvoEm: ISO, dispositivo, ...db, cfg: <cfg sem CFG_LOCAL> \| null se syncCfg === false}` em `minhas-contas-sync.json` na pasta escolhida; lê o `minhas-contas-sync*.json` com `salvoEm` mais novo e ignora o do próprio `dispositivo`; o conteúdo substitui o local; conflito = `mudouDesdeSync && !(ultimaSync && salvoEm <= ultimaSync)` (pergunta qual lado fica) | `pacoteSync` (~6657), `aplicarSync` (~6671) |
| **Configurações** | `{tipo: "minhas-contas-configuracoes", versao: VERSAO_APP, cfg}` | ~5759 |
| **CSV relatório do mês** | BOM + cabeçalho `Data;Tipo;Descrição;Categoria/Fonte;Banco;Valor;Situação`; todas as células entre aspas; separador `cfg.csvSep` (padrão `;`); valor `1234,56`; linhas `\r\n` | `btCsv` (~6437); golden `csv/*/relatorio-MES.csv` |
| **CSV lançamentos** | BOM; separador `;`; números `toFixed(2)` com vírgula; aspas só quando há `;`, `,`, `"` ou quebra; linhas `\n` | `exportarPlanilha` (~5978); golden `minhas-contas_DATA_a_DATA.csv` |
| **CSV notas e itens** | idem, uma linha por item | golden `notas-e-itens_DATA_a_DATA.csv` |
| **Anexos** | IndexedDB `minhas-contas`/`anexos`: id → Blob | `guardarAnexo`, `lerAnexo` |
| **Extratos lidos** | OFX (SGML; `DTPOSTED` sem fuso; `TRNAMT` aceita vírgula; `LEDGERBAL` = saldo) e CSV (separador detectado entre `;`, tab e `,`; cabeçalho procurado nas 20 primeiras linhas; UTF-8 com volta para windows-1252) | `parseOFX`, `parseCSV`, `lerTexto` |
