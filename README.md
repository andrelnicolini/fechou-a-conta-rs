# Fechou a Conta! — versão nativa em Rust

Reescrita do [Fechou a Conta!](https://github.com/andrelnicolini/fechou-a-conta) como app nativo para Windows, sem navegador embutido:

- interface em **Slint** (sem HTML);
- dados num **SQLite criptografado** (SQLCipher), um banco por perfil, com a chave protegida pela senha (e recuperável pela pergunta secreta ou pelo Windows Hello);
- valores em **centavos inteiros**;
- importa os backups do app atual e continua sincronizando com o APK do tablet.

> **Em construção.** Passo 0 de 26 (fundação). O app atual continua sendo o oficial até esta versão ficar pronta.

## Plano

O plano completo está em [`plans/fechou-a-conta-rust.md`](plans/fechou-a-conta-rust.md). Ele foi proposto por **Carlos Guilherme Klein** ([issue nº 1 do app original](https://github.com/andrelnicolini/fechou-a-conta/issues/1)); as adaptações feitas ao executar estão no fim do arquivo. As decisões de arquitetura ficam em [`docs/adr/`](docs/adr/).

## Como compilar (Windows)

Precisa do Rust (toolchain MSVC), do Visual Studio Build Tools (C++) e do **Strawberry Perl**, que o OpenSSL do SQLCipher usa ao compilar.

```powershell
git clone --recurse-submodules https://github.com/andrelnicolini/fechou-a-conta-rs
cargo test --workspace
cargo run -p fechou-a-conta
```

## Instalador (MSI)

Com o [WiX Toolset 3.14](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm) (basta descompactar o `wix314-binaries.zip`) e o `cargo install cargo-wix`:

```powershell
cd app
cargo wix -p fechou-a-conta --bin-path C:\caminho\do\wix314
```

O `.msi` sai em `target/wix/`. Ele instala só para o usuário (em `%LOCALAPPDATA%\Programs\Fechou a Conta`, sem pedir administrador), cria os atalhos no Menu Iniciar e na área de trabalho e, ao desinstalar, **não** apaga os dados (`%APPDATA%\andrelnicolini\Fechou a Conta`). Uma versão maior substitui a anterior. Ao enviar uma tag `v*` igual à versão do `Cargo.toml`, o workflow `release.yml` gera o `.msi` e o anexa à release.

Tamanho na versão 0.1.0: programa com 88 MB (as fontes, o gerador de PDF e o SQLCipher vão dentro dele) e instalador com 35 MB. Sem certificado de assinatura de código, o Windows pode mostrar o aviso do SmartScreen na primeira vez: **Mais informações › Executar assim mesmo**.

`reference/` é o app original (submódulo, somente leitura), usado para conferir que a versão nova faz as mesmas contas.

## Licença

Todos os direitos reservados. Veja [LICENSE](LICENSE).
