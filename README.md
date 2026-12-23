<div align="center">

<img src="app/ui/imagens/icone.png" alt="Logo do Fechou a Conta!" width="112">

# Fechou a Conta!

**Suas contas em dia, num lugar só.**

Controle financeiro pessoal para Windows: contas a pagar, entradas, cartões, bancos, notas fiscais e relatórios, com os dados cifrados no seu próprio computador.

<img src="docs/prints/dashboard.png" alt="Dashboard do Fechou a Conta!" width="100%">

</div>

Esta é a versão nativa em Rust do [Fechou a Conta!](https://github.com/andrelnicolini/fechou-a-conta), sem navegador embutido.

> **Em fase final de testes (versão 0.1.0).** Todas as telas estão prontas; falta a revisão final. Até lá, o [app original](https://github.com/andrelnicolini/fechou-a-conta) continua sendo o oficial. O tablet Android segue com o app original.

Todos os prints usam os dados de exemplo do app.

## O que ele faz

- **Dashboard:** entradas, saídas, sobra do mês, renda comprometida, fluxo dia a dia e próximos vencimentos.
- **Contas a pagar e a receber:** parcelas agrupadas, cadastro em lote, situação por cor, desconto com motivo e comissões.
- **Cartões e bancos:** faturas com limite usado, saldo de cada conta, chaves Pix (só cadastro, o app não faz pagamentos), cofrinhos e aplicações.
- **Notas fiscais:** lê NF-e, NFC-e, NFS-e, CT-e, DARF e outras guias, boletos, faturas e recibos em XML, PDF ou foto. Tudo pode ser conferido e editado antes de salvar.
- **Movimento:** saldos do mês, conciliação com o extrato do banco e fechamento do mês.
- **Relatórios:** do mês e do ano, projeção de 3 meses, comparação entre meses, PDF e planilha CSV.
- **Do seu jeito:** tema claro, escuro ou automático, 9 temas prontos, 24 fontes, avisos, metas e orçamentos.

| | |
|---|---|
| ![Contas a pagar](docs/prints/contas.png) | ![Cartões](docs/prints/cartoes.png) |
| ![Relatório do mês](docs/prints/relatorio.png) | ![Configurações](docs/prints/configuracoes.png) |

## Privacidade e segurança

- Cada perfil tem o seu banco de dados **cifrado** (SQLCipher), aberto com a senha. Para recuperar o acesso, há a pergunta secreta e o Windows Hello.
- Um **PIN** opcional bloqueia o app depois de um tempo sem uso.
- O **backup** é automático e também cifrado (`.fcbak`), na pasta que você escolher.
- A **sincronização com o tablet** é opcional e usa uma pasta sua (Google Drive, OneDrive…). Esse arquivo **não é cifrado**, porque o app do tablet só lê assim.
- O app não tem servidor. Ele usa a internet só para buscar o endereço pelo CEP (ViaCEP), consultar na SEFAZ a nota do QR Code e ver se há versão nova no GitHub.

## Instalação

Ainda não há instalador publicado desta versão. Quando houver, ele estará em [Releases](https://github.com/andrelnicolini/fechou-a-conta-rs/releases), como `FechouAConta-X.Y.Z.msi`, para Windows de 64 bits.

- Instala só para o seu usuário, sem pedir administrador, com atalhos no Menu Iniciar e na área de trabalho.
- Sem certificado de assinatura, o Windows pode mostrar o aviso do SmartScreen: **Mais informações › Executar assim mesmo**.
- Uma versão maior substitui a anterior. Desinstalar **não** apaga os dados, que ficam em `%APPDATA%\andrelnicolini\Fechou a Conta`.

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
git clone --recurse-submodules https://github.com/andrelnicolini/fechou-a-conta-rs
cd fechou-a-conta-rs
cargo test --workspace
cargo run -p fechou-a-conta
```

Para gerar o instalador, use o [WiX Toolset 3.14](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm) (basta descompactar o `wix314-binaries.zip`) e o `cargo install cargo-wix`:

```powershell
cd app
cargo wix -p fechou-a-conta --bin-path C:\caminho\do\wix314
```

O `.msi` sai em `target/wix/`. No GitHub, o `ci.yml` confere o código a cada envio para a `main`, e o `release.yml` gera o `.msi` quando chega uma tag `v*` igual à versão do `Cargo.toml`.

| Pasta | O que tem |
|---|---|
| `app/` | o programa e as telas |
| `crates/` | regras, cofre, banco, importação, sincronização e relatórios |
| `docs/` | [decisões de arquitetura](docs/adr/), [diferenças do original](docs/paridade.md) e [visual](docs/redesenho.md) |
| `reference/` | o app original (submódulo, só leitura), para conferir que as contas batem |

## Créditos

Desenvolvido por **André Luiz Nicolini**. O [plano da reescrita em Rust](plans/fechou-a-conta-rust.md) foi proposto por **Carlos Guilherme Klein** na [issue nº 1 do app original](https://github.com/andrelnicolini/fechou-a-conta/issues/1).

[![Feito com Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev/)

## Licença

Copyright © 2026 **André Luiz Nicolini**. Todos os direitos reservados.

O código está público só para consulta. Copiar, modificar ou redistribuir exige autorização. Veja a [LICENSE](LICENSE). Os componentes de terceiros seguem as próprias licenças.
