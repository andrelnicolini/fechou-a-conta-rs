//! `chaves.json`: a chave do banco cifrada uma vez por jeito de entrar (senha, resposta da pergunta secreta,
//! assinatura do Windows Hello). Argon2id deriva a chave de cada cópia; XChaCha20-Poly1305 cifra, com perfil, cópia
//! e parâmetros como dado associado. Arquivos da versão 1 trazem a cópia do código de recuperação, que só é lida
//! até a pessoa escolher a pergunta secreta.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use rand::Rng;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::ErroCofre;

pub(crate) const ARQUIVO: &str = "chaves.json";
const VERSAO: u32 = 2;
/// Rótulo do dado associado: fixo desde a versão 1, para as cópias antigas continuarem abrindo.
const ROTULO: &str = "fechou-a-conta/chaves/v1";

/// Parâmetros do Argon2id (memória em KiB).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kdf {
    pub m: u32,
    pub t: u32,
    pub p: u32,
}

impl Kdf {
    /// 64 MiB, 3 passadas: cerca de meio segundo num notebook comum.
    /// shortcut: valor fixo em vez de calibrado na máquina; calibrar se o desbloqueio ficar lento em PCs fracos.
    pub const PADRAO: Self = Self { m: 64 * 1024, t: 3, p: 1 };
    /// Abaixo disso o arquivo é recusado (recomendação mínima da OWASP para Argon2id).
    pub const MINIMO: Self = Self { m: 19 * 1024, t: 2, p: 1 };

    fn validar(self) -> Result<Self, ErroCofre> {
        // o teto impede que um chaves.json adulterado trave o app pedindo memória ou tempo absurdos
        let ok = (Self::MINIMO.m..=1024 * 1024).contains(&self.m)
            && (Self::MINIMO.t..=20).contains(&self.t)
            && (1..=16).contains(&self.p);
        if ok { Ok(self) } else { Err(ErroCofre::ParametrosFracos) }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Copia {
    sal: String,
    nonce: String,
    cifra: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Pergunta {
    pub texto: String,
    pub copia: Copia,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Envelope {
    pub versao: u32,
    pub perfil: String,
    pub kdf: Kdf,
    pub senha: Copia,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pergunta: Option<Pergunta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hello: Option<Copia>,
    /// Só em arquivos antigos (código de recuperação); some ao escolher a pergunta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recuperacao: Option<Copia>,
}

#[derive(Clone, Copy)]
pub(crate) enum Vaga {
    Senha,
    Pergunta,
    Hello,
    Recuperacao,
}

impl Envelope {
    pub(crate) fn novo(perfil: &str, kdf: Kdf, chave: &[u8; 32], senha: &[u8]) -> Result<Self, ErroCofre> {
        let kdf = kdf.validar()?;
        Ok(Self {
            versao: VERSAO,
            perfil: perfil.to_owned(),
            kdf,
            senha: selar(perfil, kdf, Vaga::Senha, senha, chave)?,
            pergunta: None,
            hello: None,
            recuperacao: None,
        })
    }

    pub(crate) fn de_bytes(b: &[u8], perfil: &str) -> Result<Self, ErroCofre> {
        let mut e: Self = serde_json::from_slice(b).map_err(|_| ErroCofre::Adulterado)?;
        if !(1..=VERSAO).contains(&e.versao) || e.perfil != perfil {
            return Err(ErroCofre::Adulterado);
        }
        e.kdf.validar()?;
        e.versao = VERSAO;
        Ok(e)
    }

    pub(crate) fn abrir(&self, vaga: Vaga, segredo: &[u8]) -> Result<Zeroizing<[u8; 32]>, ErroCofre> {
        let c = match vaga {
            Vaga::Senha => Some(&self.senha),
            Vaga::Pergunta => self.pergunta.as_ref().map(|p| &p.copia),
            Vaga::Hello => self.hello.as_ref(),
            Vaga::Recuperacao => self.recuperacao.as_ref(),
        }
        .ok_or(ErroCofre::SemEsseJeito)?;
        let sal: [u8; 16] = b64(&c.sal)?;
        let nonce: [u8; 24] = b64(&c.nonce)?;
        let cifra = B64.decode(&c.cifra).map_err(|_| ErroCofre::Adulterado)?;
        let k = derivar(self.kdf, segredo, &sal)?;
        let aead = XChaCha20Poly1305::new(&Key::from(*k));
        let aberto = Zeroizing::new(
            aead.decrypt(&XNonce::from(nonce), Payload { msg: &cifra, aad: &aad(&self.perfil, self.kdf, vaga) })
                .map_err(|_| ErroCofre::SenhaErrada)?,
        );
        let mut chave = Zeroizing::new([0u8; 32]);
        if aberto.len() != 32 {
            return Err(ErroCofre::Adulterado);
        }
        chave.copy_from_slice(&aberto);
        Ok(chave)
    }

    pub(crate) fn trocar(&mut self, vaga: Vaga, segredo: &[u8], chave: &[u8; 32]) -> Result<(), ErroCofre> {
        let nova = selar(&self.perfil, self.kdf, vaga, segredo, chave)?;
        match vaga {
            Vaga::Senha => self.senha = nova,
            Vaga::Hello => self.hello = Some(nova),
            // a pergunta tem texto: usar `definir_pergunta`; a recuperação antiga só é lida
            Vaga::Pergunta | Vaga::Recuperacao => return Err(ErroCofre::Cifra),
        }
        Ok(())
    }

    pub(crate) fn definir_pergunta(&mut self, texto: &str, resposta: &[u8], chave: &[u8; 32]) -> Result<(), ErroCofre> {
        let copia = selar(&self.perfil, self.kdf, Vaga::Pergunta, resposta, chave)?;
        self.pergunta = Some(Pergunta { texto: texto.to_owned(), copia });
        self.recuperacao = None;
        Ok(())
    }
}

fn selar(perfil: &str, kdf: Kdf, vaga: Vaga, segredo: &[u8], chave: &[u8; 32]) -> Result<Copia, ErroCofre> {
    let mut sal = [0u8; 16];
    let mut nonce = [0u8; 24];
    rand::rng().fill_bytes(&mut sal);
    rand::rng().fill_bytes(&mut nonce);
    let k = derivar(kdf, segredo, &sal)?;
    let aead = XChaCha20Poly1305::new(&Key::from(*k));
    let cifra = aead
        .encrypt(&XNonce::from(nonce), Payload { msg: chave, aad: &aad(perfil, kdf, vaga) })
        .map_err(|_| ErroCofre::Cifra)?;
    Ok(Copia { sal: B64.encode(sal), nonce: B64.encode(nonce), cifra: B64.encode(cifra) })
}

#[cfg(test)]
pub(crate) fn selar_para_teste(perfil: &str, kdf: Kdf, segredo: &[u8], chave: &[u8; 32]) -> Copia {
    selar(perfil, kdf, Vaga::Recuperacao, segredo, chave).unwrap()
}

fn derivar(kdf: Kdf, segredo: &[u8], sal: &[u8; 16]) -> Result<Zeroizing<[u8; 32]>, ErroCofre> {
    let params = Params::new(kdf.m, kdf.t, kdf.p, Some(32)).map_err(|_| ErroCofre::ParametrosFracos)?;
    let mut k = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(segredo, sal, k.as_mut())
        .map_err(|_| ErroCofre::Cifra)?;
    Ok(k)
}

fn aad(perfil: &str, kdf: Kdf, vaga: Vaga) -> Vec<u8> {
    let v = match vaga {
        Vaga::Senha => "senha",
        Vaga::Pergunta => "pergunta",
        Vaga::Hello => "hello",
        Vaga::Recuperacao => "recuperacao",
    };
    format!("{ROTULO}|{perfil}|{v}|m={},t={},p={}", kdf.m, kdf.t, kdf.p).into_bytes()
}

fn b64<const N: usize>(s: &str) -> Result<[u8; N], ErroCofre> {
    B64.decode(s).ok().and_then(|v| v.try_into().ok()).ok_or(ErroCofre::Adulterado)
}
