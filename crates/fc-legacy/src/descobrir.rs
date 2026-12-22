//! Acha os backups do app antigo e agrupa por perfil, para a tela de primeira execução oferecer a importação.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, NaiveDateTime};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tipo {
    /// `minhas-contas-AAAA-MM-DD_HHMMSS.json`, gravado sozinho pelo app do PC (tem o nome do perfil).
    Automatico,
    /// `minhas-contas-backup-AAAA-MM-DD.json`, exportado à mão (sem perfil).
    Manual,
    /// `minhas-contas-sync*.json`, da pasta de sincronização.
    Sync,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Achado {
    pub caminho: PathBuf,
    pub tipo: Tipo,
    /// Quando foi gravado (pelo nome do arquivo ou pelo `salvoEm`).
    pub quando: Option<NaiveDateTime>,
}

/// `Documentos/Minhas Contas/backups`, onde o app antigo grava os backups automáticos.
#[must_use]
pub fn pasta_padrao() -> Option<PathBuf> {
    directories::UserDirs::new()?.document_dir().map(|d| d.join("Minhas Contas").join("backups"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cabecalho {
    perfil: Option<String>,
    salvo_em: Option<String>,
}

/// Backups da pasta agrupados por perfil (`None` = backup manual ou sync, sem nome de perfil), do mais novo
/// para o mais antigo. Arquivos que não abrem como JSON (pela metade, corrompidos) ficam de fora.
#[must_use]
pub fn backups_por_perfil(pasta: &Path) -> BTreeMap<Option<String>, Vec<Achado>> {
    let mut grupos: BTreeMap<Option<String>, Vec<Achado>> = BTreeMap::new();
    let Ok(dir) = std::fs::read_dir(pasta) else { return grupos };
    for e in dir.flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        let Some(miolo) = nome.strip_prefix("minhas-contas-").and_then(|n| n.strip_suffix(".json")) else { continue };
        let (tipo, quando) = if let Some(d) = miolo.strip_prefix("backup-") {
            (Tipo::Manual, NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))
        } else if miolo.starts_with("sync") {
            (Tipo::Sync, None)
        } else {
            (Tipo::Automatico, NaiveDateTime::parse_from_str(miolo, "%Y-%m-%d_%H%M%S").ok())
        };
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        let Ok(cab) = serde_json::from_slice::<Cabecalho>(&bytes) else { continue };
        let quando = quando.or_else(|| {
            cab.salvo_em.as_deref().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.naive_local())
        });
        let perfil = if tipo == Tipo::Automatico { cab.perfil } else { None };
        grupos.entry(perfil).or_default().push(Achado { caminho: e.path(), tipo, quando });
    }
    for v in grupos.values_mut() {
        v.sort_by_key(|a| std::cmp::Reverse(a.quando));
    }
    grupos
}
