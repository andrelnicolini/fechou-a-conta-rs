//! Cofre: senha, chave do banco e código de recuperação (ADR 0002).
//!
//! Cada perfil tem uma chave de banco aleatória, guardada só cifrada em `<pasta>/chaves.json`. Trocar a senha
//! recifra a chave sem reescrever o banco. Este crate não abre o banco: entrega a chave para o `fc-store`.

pub mod chaves;
pub mod recuperacao;
pub mod senha;

use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use secrecy::{ExposeSecret, SecretBox, SecretString};

pub use chaves::Kdf;
use chaves::{Envelope, Vaga};
pub use recuperacao::CodigoRecuperacao;
use senha::Tentativas;

#[derive(Debug, thiserror::Error)]
pub enum ErroCofre {
    #[error("senha ou código de recuperação errado")]
    SenhaErrada,
    #[error("muitas tentativas: espere {segundos} s")]
    Espere { segundos: u64 },
    #[error("este perfil já tem senha")]
    JaExiste,
    #[error("este perfil ainda não tem senha")]
    NaoExiste,
    #[error("o arquivo de chaves foi alterado ou está corrompido")]
    Adulterado,
    #[error("parâmetros de proteção fracos demais no arquivo de chaves")]
    ParametrosFracos,
    #[error("falha ao cifrar")]
    Cifra,
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("erro de JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Perfil destravado: guarda a chave do banco enquanto o app está aberto (zerada ao sair da memória).
pub struct Cofre {
    perfil: String,
    chave: SecretBox<[u8; 32]>,
}

impl Cofre {
    /// Cria a chave do banco e o `chaves.json` de um perfil novo. O código de recuperação volta uma única vez.
    ///
    /// # Errors
    /// `JaExiste` se a pasta já tem `chaves.json` (nunca sobrescreve: perderia o acesso ao banco).
    pub fn criar(pasta: &Path, perfil: &str, senha: &SecretString) -> Result<(Self, CodigoRecuperacao), ErroCofre> {
        Self::criar_com(pasta, perfil, senha, Kdf::PADRAO)
    }

    /// Como `criar`, escolhendo os parâmetros do Argon2id (nunca abaixo de `Kdf::MINIMO`).
    ///
    /// # Errors
    /// Ver `criar`; `ParametrosFracos` abaixo do mínimo.
    pub fn criar_com(
        pasta: &Path,
        perfil: &str,
        senha: &SecretString,
        kdf: Kdf,
    ) -> Result<(Self, CodigoRecuperacao), ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        if arquivo.exists() {
            return Err(ErroCofre::JaExiste);
        }
        let mut chave = SecretBox::new(Box::new([0u8; 32]));
        rand::rng().fill_bytes(secrecy::ExposeSecretMut::expose_secret_mut(&mut chave));
        let codigo = CodigoRecuperacao::gerar();
        let e = Envelope::novo(
            perfil,
            kdf,
            chave.expose_secret(),
            senha.expose_secret().as_bytes(),
            codigo.normalizado().as_bytes(),
        )?;
        std::fs::create_dir_all(pasta)?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)?;
        Ok((Self { perfil: perfil.to_owned(), chave }, codigo))
    }

    /// # Errors
    /// `Espere` depois de erros recentes, `SenhaErrada`, `Adulterado`, `ParametrosFracos`, `NaoExiste`.
    pub fn desbloquear(pasta: &Path, perfil: &str, senha: &SecretString) -> Result<Self, ErroCofre> {
        Self::abrir(pasta, perfil, Vaga::Senha, senha.expose_secret().as_bytes())
    }

    /// Esqueceu a senha: abre com o código de recuperação e grava a nova senha.
    ///
    /// # Errors
    /// Como `desbloquear`.
    pub fn recuperar(pasta: &Path, perfil: &str, codigo: &str, nova_senha: &SecretString) -> Result<Self, ErroCofre> {
        let c = Self::abrir(pasta, perfil, Vaga::Recuperacao, recuperacao::normalizar(codigo).as_bytes())?;
        c.trocar_senha(pasta, nova_senha)?;
        Ok(c)
    }

    /// Recifra a chave com a senha nova; o banco e o código de recuperação continuam os mesmos.
    ///
    /// # Errors
    /// Se o `chaves.json` não puder ser lido ou gravado.
    pub fn trocar_senha(&self, pasta: &Path, nova: &SecretString) -> Result<(), ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        let mut e = Envelope::de_bytes(&std::fs::read(&arquivo)?, &self.perfil)?;
        e.trocar(Vaga::Senha, nova.expose_secret().as_bytes(), self.chave.expose_secret())?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)
    }

    /// Gera um código de recuperação novo (o antigo deixa de valer).
    ///
    /// # Errors
    /// Se o `chaves.json` não puder ser lido ou gravado.
    pub fn novo_codigo(&self, pasta: &Path) -> Result<CodigoRecuperacao, ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        let mut e = Envelope::de_bytes(&std::fs::read(&arquivo)?, &self.perfil)?;
        let codigo = CodigoRecuperacao::gerar();
        e.trocar(Vaga::Recuperacao, codigo.normalizado().as_bytes(), self.chave.expose_secret())?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)?;
        Ok(codigo)
    }

    #[must_use]
    pub fn chave_banco(&self) -> &SecretBox<[u8; 32]> {
        &self.chave
    }

    #[must_use]
    pub fn perfil(&self) -> &str {
        &self.perfil
    }

    /// Cópia do `chaves.json` para ir dentro do `.fcbak`.
    ///
    /// # Errors
    /// Se o arquivo não puder ser lido.
    pub fn exportar_envelope(pasta: &Path) -> Result<Vec<u8>, ErroCofre> {
        Ok(std::fs::read(pasta.join(chaves::ARQUIVO))?)
    }

    fn abrir(pasta: &Path, perfil: &str, vaga: Vaga, segredo: &[u8]) -> Result<Self, ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        if !arquivo.exists() {
            return Err(ErroCofre::NaoExiste);
        }
        let e = Envelope::de_bytes(&std::fs::read(&arquivo)?, perfil)?;
        let agora = agora();
        Tentativas::conferir(pasta, agora)?;
        match e.abrir(vaga, segredo) {
            Ok(k) => {
                Tentativas::acertou(pasta);
                let mut chave = SecretBox::new(Box::new([0u8; 32]));
                secrecy::ExposeSecretMut::expose_secret_mut(&mut chave).copy_from_slice(k.as_ref());
                Ok(Self { perfil: perfil.to_owned(), chave })
            }
            Err(ErroCofre::SenhaErrada) => {
                Tentativas::errou(pasta, agora)?;
                Err(ErroCofre::SenhaErrada)
            }
            Err(outro) => Err(outro),
        }
    }
}

fn agora() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Grava em `.tmp`, força para o disco e troca pelo arquivo final: nunca deixa um arquivo pela metade.
pub(crate) fn gravar_atomico(destino: &Path, bytes: &[u8]) -> Result<(), ErroCofre> {
    let tmp = destino.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, destino)?;
    Ok(())
}
