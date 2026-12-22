# Dados do app original (v1.44.0)

Fonte: `reference/index.html`, conferido contra `fixtures/golden/demo/*/backup.json`. **💰** = dinheiro (vira `Centavos` no Rust). Datas `AAAA-MM-DD`, meses `AAAA-MM`, hora local. Ids = texto de `uid()` (`Date.now().toString(36) + Math.random()…`), **preservados**.

## Armazenamento

- 17 coleções JSON no `localStorage`, chaves em `KEYS` (linha ~2522): `contas` usa `contas-simples` (sem sufixo, herança da 1ª versão); as outras `contas-simples:<nome>`.
- **Perfis:** lista em `contas-simples:perfis` (`[{id, nome}]`; padrão `{id: "", nome: "Principal"}`); ativo em `contas-simples:perfil`. Perfil ≠ "" prefixa as chaves com `perfil-<id>:`.
- **Demo:** `contas-simples:demo = "1"` prefixa tudo com `demo:`; `semearDemo()` roda quando `!cfg.demoPronto`.
- **Usuários** (`contas-simples:usuarios`, só no localStorage, fora de backup e sync): `{id, nome, usuario, perfil, sal, hash, pergunta, salR, hashR}`; `hash = PBKDF2-SHA256(senha, sal, 150.000) hex`; `hashR` idem sobre a resposta normalizada.
- **PIN:** `cfg.pin` (SHA-256 com sal; `CFG_LOCAL`, não sincroniza). Só tranca a tela.
- **Anexos:** IndexedDB `minhas-contas`, store `anexos`, chave = id do anexo, valor = `Blob`. Fora de backup e sync.
- Tudo é regravado inteiro a cada `salvar(...)`; mudar qualquer coleção ≠ `cfg` liga `cfg.mudouDesdeSync`.

## Coleções

| Coleção | Campos (tipo) | Notas |
|---|---|---|
| `contas` | `id`, `desc`, `valor`💰, `venc`, `paga`(bool), `catId?`→cats, `bancoId?`→bancos, `obs?`, `fixaId?`→fixas, `cartaoId?`+`fatura?`(AAAA-MM) = fatura de cartão, `pagaEm?`(data), `valorOriginal?`💰 + `motivoDesc?` (pagou com desconto: `valor` passa a ser o pago), `docFatura?`(bool), `anexos?[]` `{id, nome, tipo, doc: produto\|servico\|fatura}`, `nota?` | `nota` = `{loja, cnpj, cidade, modelo, chave, url, numero?, emissao?, lida?, itens[]: {desc, qtd(num), un?, valor💰}}`; `modelo` ∈ NF-e, NFC-e, NFS-e, CT-e, Fatura, Boleto, Guia, Recibo, Nota |
| `receb` (entradas) | `id`, `desc`, `valor`💰, `data`, `recebido`(bool), `origem`(nome em plats), `bancoId?`, `catId?`, `obs?`; comissão: `comissao: true`, `produto`, `venda`💰, `pct`(num) | Rendimento de aplicação usa `origem = ORIGEM_REND` |
| `bancos` | `id`, `nome`, `tipo`, `agencia`, `conta`, `saldoInicial`💰, `encerrado?`, `cor?`, `saldoExtrato?` `{data, valor💰}`, `saldoReal?` `{data, valor💰}` | |
| `aplic` (cofrinhos/aplicações) | `id`, `nome`, `tipo`, `bancoId?`, `meta?`💰, `prazo?`(data), `movs[]` `{data, valor💰}` | `valor` negativo = resgate |
| `pix` | `id`, `nome`, `tipo`(E-mail, Telefone, CPF, CNPJ, Aleatória), `chave`, `banco`, `dono`(minha\|favorecido), `favId?`→favs | |
| `favs` (quem eu pago) | `id`, `nome`, `banco`, `agencia`, `conta`, … | as chaves PIX ficam em `pix` com `favId` |
| `extrato` | `id`, `bancoId`, `data`, `desc`, `valor`💰(± ), `fitid?`, `conc` = `null` ou `{tipo: conta\|receb, id, antes: {ok, bancoId}}` | `antes` permite desfazer |
| `cats` | `id`, `nome`, `cor`, `icone`, `limite?`💰 (orçamento mensal), `paiId?` (subcategoria) | criadas de `CATS_PADRAO` na 1ª abertura |
| `plats` (fontes de entrada) | `id`, `nome`, `cor`, `icone`, `lembrete?`(dia do mês) | de `PLATS_PADRAO` |
| `fixas` | `id`, `desc`, `valor`💰, `dia`, `catId?`, `bancoId?`, `geradoAte`(AAAA-MM), `ativo` | `gerarFixas` só roda no celular |
| `regras` (categorização aprendida) | `chave` (= `chaveDesc(desc)`), `catId` | |
| `cartoes` | `id`, `nome`, `fecha`(dia), `vence`(dia), `limite?`💰, `bancoId?`, `cor?` | |
| `compras` (no cartão) | `id`, `cartaoId`, `desc`, `catId?`, `valor`💰, `data`, `parcelas`(int) | faturas viram `contas` por `sincronizarFaturas` |
| `lojas` | `id`, `nome`, `cnpj`, `catId?` | |
| `saldos` (fim do mês) | `id`, `ref`(id de banco ou aplicação), `mes`, `fim?`💰, … | `saldoReg(ref, m)` |
| `eu` (Meu perfil) | lista com 1 objeto: dados pessoais, `avatar`, endereços e contatos | `euDados()` |
| `cfg` | ~110 chaves; padrão em `CFG_PADRAO` + `VISUAL_PADRAO` + `OPC_PADRAO` (linhas ~2600–2633). Locais (não sincronizam): `CFG_LOCAL` = pin, pastaSync, ultimaSync, dispositivo, pastaBackup, ultimoBackup, ultimoAviso, syncHist, mudouDesdeSync, pastaRel, relAutoFeito, ultimoExport, versaoVista, atualizacaoVista, vistaContas | marcadores de migração: `fontesV2`, `coresV2`, `biV1`, `visualV3`, `lojasV1`, `demoPronto` |

Campos de dinheiro em `cfg`: `orcTotal`, `metaMes`, `limiteNeg`, `rendaLimite` (conferir no passo 3).

## Migrações feitas em `carregar()` (linha ~2660)

1. `cats` vazio → `CATS_PADRAO` (salva já, para os ids não mudarem). `plats` vazio → `PLATS_PADRAO`; sem `fontesV2`, ganha Salário, Férias e 13º antes de "Outra".
2. Tira do `extrato` linhas de saldo (`ehSaldo`) não conciliadas.
3. `origem` de entradas que não existe em `plats` vira plataforma nova.
4. Categorias sem cor/ícone ganham `CORES_CAT[i]` / `ICONES_CAT[nome]`; sem `coresV2`, troca cores antigas (`CORES_CAT_V1` → `CORES_CAT`).
5. `menuOrdem`/`painelOrdem`: blocos novos no fim; sem `biV1`, `bi` e `medidor` logo depois de `alertas`.
6. Sem `dispositivo`, gera um. Sem `visualV3`: `maiusculas = false`, `tamanho ≥ 16`, `linha ≥ 1,5`.
