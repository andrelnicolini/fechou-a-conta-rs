<div align="center">

<img src="app/ui/imagens/icone.png" alt="Logo do Fechou a Conta!" width="112">

# Fechou a Conta!

**Suas contas em dia, num lugar só.**

Controle financeiro pessoal para Windows: contas a pagar, entradas, cartões, bancos, notas fiscais e relatórios, com os dados cifrados no seu próprio computador.

<img src="docs/prints/dashboard.png" alt="Dashboard do Fechou a Conta!" width="100%">

</div>

Esta é a versão nativa em Rust do Fechou a Conta!, sem navegador embutido.

> **Versão 0.2.2, em fase final de testes.** Logo e tela de entrada novos. Transferências, aplicações e comissões não contam mais em dobro. O tablet Android segue com o app original, só para consulta: quem manda é o notebook.

Todos os prints usam os dados de exemplo do app.

## O que ele faz

Você lança uma vez, e a informação aparece em todas as telas que a usam: contas, extrato, saldos, Dashboard e relatórios.

- **Dashboard:** quanto você tem hoje, o que falta pagar e receber, com quanto fecha o mês e os próximos vencimentos. Dali se abrem os relatórios do mês e do ano, a projeção de 3 meses e a comparação entre meses, com PDF e planilha CSV.
- **Minhas contas:** o que foi pago e o que está agendado, na mesma lista: vermelho em aberto ou atrasado, laranja perto de vencer, verde pago. Tem parcelas, cadastro em lote e desconto com motivo.
- **Recebidos:** salários, vendas e Pix, pela data em que o dinheiro caiu. As comissões ficam numa tela só delas e não mexem no saldo do banco.
- **Bancos:** um cartão para cada conta, com o saldo, as aplicações e os cartões de crédito ou vale ligados a ela, mais as faturas e as chaves Pix.
- **Transferir:** o dinheiro sai da conta e entra na aplicação (ou o contrário, ou entre duas contas), e os dois saldos mudam juntos. No dia 1º, digite o saldo final de cada aplicação e o app calcula quanto ela rendeu, sem contar aportes e resgates como rendimento.
- **Saldos e extratos:** gastos e entradas digitados direto no extrato, importação do arquivo do banco (CSV ou OFX) com prévia, conciliação e fechamento do mês.
- **Notas fiscais:** lê NF-e, NFC-e, NFS-e, CT-e, DARF e outras guias, boletos, faturas e recibos em XML, PDF ou foto. Tudo pode ser conferido e editado antes de salvar.
- **Do seu jeito:** tema claro, escuro ou automático, 20 temas prontos, 24 fontes, avisos, metas e orçamentos.

O app só **registra**: ele não se conecta ao banco e não faz pagamentos nem transferências de verdade.

| | |
|---|---|
| ![Minhas contas](docs/prints/contas.png) | ![Meus bancos](docs/prints/bancos.png) |
| ![Relatório do mês](docs/prints/relatorio.png) | ![Configurações](docs/prints/configuracoes.png) |

## Privacidade e segurança

- Cada perfil tem o seu banco de dados **cifrado** (SQLCipher), aberto com a senha. Para recuperar o acesso, há a pergunta secreta e o Windows Hello.
- Um **PIN** opcional bloqueia o app depois de um tempo sem uso.
- O **backup** é automático e também cifrado (`.fcbak`), na pasta que você escolher. Dá para manter uma segunda cópia no OneDrive ou no Google Drive.
- A **sincronização com o tablet** é opcional e usa uma pasta sua (Google Drive, OneDrive…). Esse arquivo **não é cifrado**, porque o app do tablet só lê assim.
- O app não tem servidor. Ele usa a internet só para buscar o endereço pelo CEP (ViaCEP), consultar na SEFAZ a nota do QR Code e ver se há versão nova no GitHub.

## Instalação

Baixe o `.msi` mais novo em [Releases](https://github.com/andrelnicolini/fechou-a-conta-rs/releases/latest), para Windows de 64 bits.

- Instala só para o seu usuário, sem pedir administrador, com atalhos no Menu Iniciar e na área de trabalho.
- Sem certificado de assinatura, o Windows pode mostrar o aviso do SmartScreen: **Mais informações › Executar assim mesmo**.
- Uma versão maior substitui a anterior. O X deixa o app perto do relógio: antes de atualizar, feche por lá, em **Sair**. Desinstalar **não** apaga os dados, que ficam em `%APPDATA%\andrelnicolini\Fechou a Conta`.

**Já usa o app original?** Na tela de entrada, escolha **Trazer do app antigo** para importar os seus dados.

## Tecnologia

| Parte | Tecnologia |
|---|---|
| Interface | [Slint](https://slint.dev/) |
| Dados | SQLite com [SQLCipher](https://www.zetetic.net/sqlcipher/); valores em centavos inteiros |
| Senha e chaves | Argon2id e XChaCha20-Poly1305 |
| PDF dos relatórios | [Typst](https://typst.app/) |
| Leitura de fotos | OCR do próprio Windows, sem internet |
| Ícones e fontes | [Lucide](https://lucide.dev/) e Google Fonts, embutidos |

## Desenvolvimento

Precisa do Rust (toolchain MSVC), do Visual Studio Build Tools (C++) e do **Strawberry Perl**, que o OpenSSL do SQLCipher usa ao compilar.

```powershell
git clone https://github.com/andrelnicolini/fechou-a-conta-rs
cd fechou-a-conta-rs
cargo test --workspace
cargo run -p fechou-a-conta
```

Para gerar o instalador, use o [WiX Toolset 3.14](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm) (basta descompactar o `wix314-binaries.zip`) e o `cargo install cargo-wix`:

```powershell
cd app
cargo wix -p fechou-a-conta --bin-path C:\caminho\do\wix314
```

O `.msi` sai em `target/wix/`. No GitHub, o `ci.yml` confere o código a cada envio para a `main`, e o `release.yml` roda os testes e gera o `.msi` quando chega uma tag `v*` igual à versão do `Cargo.toml`.

| Pasta | O que tem |
|---|---|
| `app/` | o programa e as telas |
| `crates/` | regras, cofre, banco, importação, sincronização e relatórios |
| `docs/` | [decisões de arquitetura](docs/adr/), [diferenças do original](docs/paridade.md) e [visual](docs/redesenho.md) |
| `reference/` | o app original (submódulo de um repositório privado), usado para conferir que as contas batem; não é preciso para compilar nem testar |

## Créditos

Desenvolvido por **André Luiz Nicolini**. O [plano da reescrita em Rust](plans/fechou-a-conta-rust.md) foi proposto por **Carlos Guilherme Klein** na issue nº 1 do app original.

[![Feito com Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev/)

## Licença

Copyright © 2026 **André Luiz Nicolini**. Todos os direitos reservados.

O código está público só para consulta. Copiar, modificar ou redistribuir exige autorização. Veja a [LICENSE](LICENSE). Os componentes de terceiros seguem as próprias licenças.
