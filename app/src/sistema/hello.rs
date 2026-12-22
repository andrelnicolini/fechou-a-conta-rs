//! Windows Hello (PIN, digital ou rosto) para recuperar o acesso: uma chave do Hello por perfil, guardada pelo
//! Windows (no chip de segurança, quando há). Assinar um desafio fixo pede o Hello e dá sempre os mesmos bytes
//! (RSA com PKCS#1 v1.5), que abrem uma cópia da chave do banco no `chaves.json`. Sem o gesto do Hello, nenhum
//! programa consegue a assinatura. Tudo aqui bloqueia: chamar fora da thread da interface.

use windows::Security::Credentials::{KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus};
use windows::Security::Cryptography::{BinaryStringEncoding, CryptographicBuffer};
use windows::core::{Array, HSTRING};

fn nome(perfil: &str) -> HSTRING {
    HSTRING::from(format!("Fechou a Conta! — {perfil}"))
}

/// O Windows tem o Hello configurado (PIN, digital ou rosto)?
#[must_use]
pub fn disponivel() -> bool {
    KeyCredentialManager::IsSupportedAsync().and_then(|o| o.join()).unwrap_or(false)
}

fn texto(s: KeyCredentialStatus) -> String {
    match s {
        KeyCredentialStatus::UserCanceled => "Cancelado no Windows Hello.".into(),
        KeyCredentialStatus::NotFound => "Este computador não tem a chave do Windows Hello deste perfil.".into(),
        KeyCredentialStatus::UserPrefersPassword => "O Windows Hello foi trocado pela senha do Windows.".into(),
        KeyCredentialStatus::SecurityDeviceLocked => "O Windows Hello está bloqueado. Tente mais tarde.".into(),
        _ => "O Windows Hello não respondeu.".into(),
    }
}

/// Assinatura do perfil. `criar`: gera uma chave nova do Hello (ligar a recuperação); senão, usa a que existe.
///
/// # Errors
/// Hello cancelado, ausente ou com erro (texto para mostrar).
pub fn assinar(perfil: &str, criar: bool) -> Result<Vec<u8>, String> {
    let erro = |e: windows::core::Error| format!("O Windows Hello não respondeu: {}.", e.message());
    let n = nome(perfil);
    let credencial = if criar {
        let r = KeyCredentialManager::RequestCreateAsync(&n, KeyCredentialCreationOption::ReplaceExisting)
            .and_then(|o| o.join())
            .map_err(erro)?;
        if r.Status().map_err(erro)? != KeyCredentialStatus::Success {
            return Err(texto(r.Status().map_err(erro)?));
        }
        r.Credential().map_err(erro)?
    } else {
        let r = KeyCredentialManager::OpenAsync(&n).and_then(|o| o.join()).map_err(erro)?;
        if r.Status().map_err(erro)? != KeyCredentialStatus::Success {
            return Err(texto(r.Status().map_err(erro)?));
        }
        r.Credential().map_err(erro)?
    };
    let desafio = CryptographicBuffer::ConvertStringToBinary(
        &HSTRING::from(format!("fechou-a-conta/hello/v1|{perfil}")),
        BinaryStringEncoding::Utf8,
    )
    .map_err(erro)?;
    let s = credencial.RequestSignAsync(&desafio).and_then(|o| o.join()).map_err(erro)?;
    if s.Status().map_err(erro)? != KeyCredentialStatus::Success {
        return Err(texto(s.Status().map_err(erro)?));
    }
    let mut bytes = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&s.Result().map_err(erro)?, &mut bytes).map_err(erro)?;
    Ok(bytes.to_vec())
}

/// Apaga a chave do Hello do perfil (desligar a recuperação pelo Windows). Sem chave, não faz nada.
pub fn apagar(perfil: &str) {
    let _ = KeyCredentialManager::DeleteAsync(&nome(perfil)).and_then(|o| o.join());
}
