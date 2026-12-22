# ADR 0002 — SQLCipher, envelope de chaves e backup `.fcbak`

**Situação:** aceita (2026-12-21); prova do SQLCipher pendente do Strawberry Perl.

**Contexto.** Hoje os dados ficam em JSON às claras; a senha e o PIN só trancam a tela.

**Decisão.**
- Um banco SQLite cifrado (SQLCipher, via `rusqlite` com `bundled-sqlcipher-vendored-openssl`) por perfil.
- Envelope: chave de dados aleatória de 32 bytes por perfil, guardada cifrada (XChaCha20-Poly1305) duas vezes: com Argon2id(senha) e com Argon2id(código de recuperação). Trocar a senha regrava só o envelope.
- Backup `.fcbak` = ZIP com `manifesto.json`, cópia de `chaves.json` e `dados.db` cifrado (cópia pela API de backup do SQLite, destino aberto com a mesma chave). Restaura numa pasta vazia com a senha da época ou o código de recuperação.

**Plano B.** Se o OpenSSL embutido não compilar, trocar para o SQLite3 Multiple Ciphers (sem OpenSSL) e registrar aqui.

**Consequências.** Compilar no Windows exige o Strawberry Perl (o `perl` do Git não tem `Locale::Maketext::Simple`). Senha esquecida sem o código de recuperação = dados perdidos, por desenho.
