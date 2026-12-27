//! Cofre: senha, chave do banco e os jeitos de recuperar o acesso (ADR 0002): pergunta secreta e Windows Hello.
//!
//! Cada perfil tem uma chave de banco aleatória, guardada só cifrada em `<pasta>/chaves.json`. Trocar a senha
//! recifra a chave sem reescrever o banco. Este crate não abre o banco: entrega a chave para o `fc-store`.

pub mod chaves;
pub mod pergunta;
mod recuperacao;
pub mod senha;

use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rand::Rng;
use secrecy::{ExposeSecret, SecretBox, SecretString};

pub use chaves::Kdf;
use chaves::{Envelope, Vaga};
use senha::Tentativas;

#[derive(Debug, thiserror::Error)]
pub enum ErroCofre {
    #[error("senha ou resposta errada")]
    SenhaErrada,
    #[error("este perfil não tem esse jeito de recuperar o acesso")]
    SemEsseJeito,
    #[error("a resposta precisa de pelo menos {} letras", pergunta::MINIMO)]
    RespostaCurta,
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
    /// Cria a chave do banco e o `chaves.json` de um perfil novo, já com a pergunta secreta.
    ///
    /// # Errors
    /// `JaExiste` se a pasta já tem `chaves.json` (nunca sobrescreve: perderia o acesso ao banco); `RespostaCurta`.
    pub fn criar(
        pasta: &Path,
        perfil: &str,
        senha: &SecretString,
        pergunta: &str,
        resposta: &str,
    ) -> Result<Self, ErroCofre> {
        Self::criar_com(pasta, perfil, senha, Kdf::PADRAO, pergunta, resposta)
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
        pergunta: &str,
        resposta: &str,
    ) -> Result<Self, ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        if arquivo.exists() {
            return Err(ErroCofre::JaExiste);
        }
        let resposta = resposta_valida(resposta)?;
        let mut chave = SecretBox::new(Box::new([0u8; 32]));
        rand::rng().fill_bytes(secrecy::ExposeSecretMut::expose_secret_mut(&mut chave));
        let mut e = Envelope::novo(perfil, kdf, chave.expose_secret(), senha.expose_secret().as_bytes())?;
        e.definir_pergunta(pergunta.trim(), resposta.as_bytes(), chave.expose_secret())?;
        std::fs::create_dir_all(pasta)?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)?;
        Ok(Self { perfil: perfil.to_owned(), chave })
    }

    /// O que dá para mostrar antes de entrar: a pergunta secreta, se tem Windows Hello e se ainda é do código antigo.
    ///
    /// # Errors
    /// `NaoExiste`, `Adulterado`.
    pub fn jeitos(pasta: &Path, perfil: &str) -> Result<Jeitos, ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        if !arquivo.exists() {
            return Err(ErroCofre::NaoExiste);
        }
        let e = Envelope::de_bytes(&std::fs::read(&arquivo)?, perfil)?;
        Ok(Jeitos {
            pergunta: e.pergunta.map(|p| p.texto),
            hello: e.hello.is_some(),
            codigo_antigo: e.recuperacao.is_some(),
        })
    }

    /// # Errors
    /// `Espere` depois de erros recentes, `SenhaErrada`, `Adulterado`, `ParametrosFracos`, `NaoExiste`.
    pub fn desbloquear(pasta: &Path, perfil: &str, senha: &SecretString) -> Result<Self, ErroCofre> {
        Self::abrir(pasta, perfil, Vaga::Senha, senha.expose_secret().as_bytes())
    }

    /// Esqueceu a senha: abre com a resposta da pergunta secreta e grava a nova senha.
    ///
    /// # Errors
    /// Como `desbloquear`; `SemEsseJeito` se o perfil não tem pergunta.
    pub fn recuperar_pergunta(
        pasta: &Path,
        perfil: &str,
        resposta: &str,
        nova: &SecretString,
    ) -> Result<Self, ErroCofre> {
        let c = Self::abrir(pasta, perfil, Vaga::Pergunta, pergunta::normalizar(resposta).as_bytes())?;
        c.trocar_senha(pasta, nova)?;
        Ok(c)
    }

    /// Esqueceu a senha: abre com a assinatura do Windows Hello e grava a nova senha.
    ///
    /// # Errors
    /// Como `desbloquear`; `SemEsseJeito` se o Hello não foi ligado neste perfil.
    pub fn recuperar_hello(
        pasta: &Path,
        perfil: &str,
        assinatura: &[u8],
        nova: &SecretString,
    ) -> Result<Self, ErroCofre> {
        let c = Self::abrir(pasta, perfil, Vaga::Hello, assinatura)?;
        c.trocar_senha(pasta, nova)?;
        Ok(c)
    }

    /// Perfil antigo que ainda não escolheu a pergunta: abre com o código de recuperação de antes.
    ///
    /// # Errors
    /// Como `desbloquear`; `SemEsseJeito` se o perfil já não tem código.
    pub fn recuperar_codigo(pasta: &Path, perfil: &str, codigo: &str, nova: &SecretString) -> Result<Self, ErroCofre> {
        let c = Self::abrir(pasta, perfil, Vaga::Recuperacao, recuperacao::normalizar(codigo).as_bytes())?;
        c.trocar_senha(pasta, nova)?;
        Ok(c)
    }

    /// Recifra a chave com a senha nova; o banco e os jeitos de recuperar continuam os mesmos.
    ///
    /// # Errors
    /// Se o `chaves.json` não puder ser lido ou gravado.
    pub fn trocar_senha(&self, pasta: &Path, nova: &SecretString) -> Result<(), ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        let mut e = Envelope::de_bytes(&std::fs::read(&arquivo)?, &self.perfil)?;
        e.trocar(Vaga::Senha, nova.expose_secret().as_bytes(), self.chave.expose_secret())?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)
    }

    /// Escolhe (ou troca) a pergunta secreta. O código de recuperação antigo, se havia, deixa de valer.
    ///
    /// # Errors
    /// `RespostaCurta`; se o `chaves.json` não puder ser lido ou gravado.
    pub fn definir_pergunta(&self, pasta: &Path, texto: &str, resposta: &str) -> Result<(), ErroCofre> {
        let resposta = resposta_valida(resposta)?;
        self.mexer(pasta, |e, k| e.definir_pergunta(texto.trim(), resposta.as_bytes(), k))
    }

    /// Liga o Windows Hello: a assinatura (sempre a mesma para a mesma chave do Hello) abre mais uma cópia.
    ///
    /// # Errors
    /// Se o `chaves.json` não puder ser lido ou gravado.
    pub fn definir_hello(&self, pasta: &Path, assinatura: &[u8]) -> Result<(), ErroCofre> {
        self.mexer(pasta, |e, k| e.trocar(Vaga::Hello, assinatura, k))
    }

    /// Desliga o Windows Hello neste perfil.
    ///
    /// # Errors
    /// Se o `chaves.json` não puder ser lido ou gravado.
    pub fn tirar_hello(&self, pasta: &Path) -> Result<(), ErroCofre> {
        self.mexer(pasta, |e, _| {
            e.hello = None;
            Ok(())
        })
    }

    fn mexer(
        &self,
        pasta: &Path,
        f: impl FnOnce(&mut Envelope, &[u8; 32]) -> Result<(), ErroCofre>,
    ) -> Result<(), ErroCofre> {
        let arquivo = pasta.join(chaves::ARQUIVO);
        let mut e = Envelope::de_bytes(&std::fs::read(&arquivo)?, &self.perfil)?;
        f(&mut e, self.chave.expose_secret())?;
        gravar_atomico(&arquivo, &serde_json::to_vec_pretty(&e)?)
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

/// Jeitos de entrar de um perfil, lidos sem a senha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Jeitos {
    pub pergunta: Option<String>,
    pub hello: bool,
    /// Perfil criado com o código de recuperação: precisa escolher a pergunta ao entrar.
    pub codigo_antigo: bool,
}

fn resposta_valida(r: &str) -> Result<zeroize::Zeroizing<String>, ErroCofre> {
    let n = pergunta::normalizar(r);
    if n.chars().count() < pergunta::MINIMO { Err(ErroCofre::RespostaCurta) } else { Ok(n) }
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

#[cfg(test)]
mod testes {
    use super::*;

    /// Perfil da versão 1 (senha + código): o código ainda recupera até a pergunta ser escolhida.
    #[test]
    fn perfil_antigo_troca_o_codigo_pela_pergunta() {
        let dir = tempfile::tempdir().unwrap();
        let chave = [9u8; 32];
        let mut e = Envelope::novo("p1", Kdf::MINIMO, &chave, b"senha").unwrap();
        e.recuperacao = Some(chaves::selar_para_teste("p1", Kdf::MINIMO, b"ABCDEFGHIJKL", &chave));
        e.versao = 1;
        gravar_atomico(&dir.path().join(chaves::ARQUIVO), &serde_json::to_vec(&e).unwrap()).unwrap();
        assert!(Cofre::jeitos(dir.path(), "p1").unwrap().codigo_antigo);

        let nova: SecretString = "nova".to_owned().into();
        let c = Cofre::recuperar_codigo(dir.path(), "p1", "abcd-efgh-ijkl", &nova).unwrap();
        assert_eq!(*c.chave_banco().expose_secret(), chave);
        c.definir_pergunta(dir.path(), pergunta::PERGUNTAS[0], "Rex Pastor").unwrap();
        let j = Cofre::jeitos(dir.path(), "p1").unwrap();
        assert!(!j.codigo_antigo && j.pergunta.is_some());
        assert!(matches!(
            Cofre::recuperar_codigo(dir.path(), "p1", "ABCDEFGHIJKL", &nova),
            Err(ErroCofre::SemEsseJeito)
        ));
        let v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(chaves::ARQUIVO)).unwrap()).unwrap();
        assert_eq!(v["versao"], 2);
        assert!(v.get("recuperacao").is_none());
    }
}
