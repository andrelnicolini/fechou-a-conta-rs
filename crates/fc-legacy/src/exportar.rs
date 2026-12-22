//! `Dados` → pacote de sincronização v5, o arquivo que o APK do tablet lê.

use chrono::{DateTime, SecondsFormat, Utc};
use fc_core::config::CFG_LOCAL;
use fc_core::entidades::Dados;
use serde_json::{Map, Value};

use crate::formato::dados_para_legado;

/// Igual ao `pacoteSync()` do original: `{versao: 5, salvoEm, dispositivo, ...db, cfg}`, com `cfg` sem as
/// chaves deste aparelho (`CFG_LOCAL`) ou `null` quando "Levar as configurações junto" está desligado.
#[must_use]
pub fn pacote_sync(d: &Dados, agora: DateTime<Utc>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("versao".into(), 5.into());
    m.insert("salvoEm".into(), agora.to_rfc3339_opts(SecondsFormat::Millis, true).into());
    m.insert("dispositivo".into(), d.cfg.dispositivo.clone().map_or(Value::Null, Value::String));
    let mut colecoes = dados_para_legado(d);
    let cfg = match colecoes.remove("cfg") {
        Some(Value::Object(mut c)) if c.get("syncCfg") != Some(&Value::Bool(false)) => {
            for k in CFG_LOCAL {
                c.remove(k);
            }
            Value::Object(c)
        }
        _ => Value::Null,
    };
    m.extend(colecoes);
    m.insert("cfg".into(), cfg);
    m
}

/// Backup v4 como o do original (`{versao: 4, perfil, ...db}`), para quem quiser voltar ao app antigo.
#[must_use]
pub fn backup_v4(d: &Dados, perfil: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("versao".into(), 4.into());
    m.insert("perfil".into(), perfil.into());
    m.extend(dados_para_legado(d));
    m
}
