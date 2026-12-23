//! Sincronização com o APK por uma pasta do Drive/OneDrive (opção explícita, desligada por padrão: o arquivo
//! é JSON legível, **sem cifra**, porque o APK atual só lê assim).
//!
//! Mesma semântica do original (`pacoteSync`/`aplicarSync` e `sync:*` do `main.js`), com as três decisões
//! do plano: depois de aplicar, `mudouDesdeSync` fica falso; o `dispositivo` é sempre novo (quem cria o perfil
//! garante); a leitura é só ao abrir e no botão (quem chama garante). Fazer o backup antes de `aplicar` também é
//! de quem chama (`backup::fazer`).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use fc_core::config::CFG_LOCAL;
use fc_core::entidades::Dados;
use fc_legacy::exportar::pacote_sync;
use fc_legacy::formato::{ErroFormato, dados_de_legado, dados_para_legado};
use serde_json::{Map, Value};

/// Nome do arquivo que o PC grava. O celular pode salvar como "minhas-contas-sync (1).json".
pub const ARQUIVO: &str = "minhas-contas-sync.json";
/// Maior arquivo aceito, para ler e para gravar.
pub const LIMITE: u64 = 50_000_000;
/// Espera depois da última mudança antes de gravar.
pub const ATRASO: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub enum ErroSync {
    #[error("pasta de sincronização indisponível")]
    Pasta,
    #[error("o outro aparelho salvou dados novos na pasta")]
    HaNovo,
    #[error("o arquivo {0} está incompleto, talvez ainda baixando; se continuar assim, apague-o da pasta")]
    Incompleto(String),
    #[error("dados grandes demais para a sincronização (mais de 50 MB)")]
    Grande,
    #[error("erro de arquivo: {0}")]
    Io(#[from] std::io::Error),
    #[error("arquivo inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Formato(#[from] ErroFormato),
}

fn eh_arquivo_sync(nome: &str) -> bool {
    nome.to_lowercase().starts_with("minhas-contas-sync")
        && Path::new(nome).extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// Grava o pacote v5 em `pasta/minhas-contas-sync.json` (arquivo temporário + troca de nome). Devolve o `salvoEm`.
/// Nunca por cima do que o outro aparelho salvou e este ainda não viu, a não ser que seja o pacote que a pessoa
/// mandou trocar: `trocar` é o `salvoEm` dele.
///
/// # Errors
/// `HaNovo` ou `Incompleto` se gravar apagaria dados do outro aparelho, `Pasta` se a pasta não existe (OneDrive
/// desconectado), `Grande` acima de 50 MB, ou erro de arquivo.
pub fn escrever(pasta: &Path, d: &Dados, agora: DateTime<Utc>, trocar: Option<&str>) -> Result<String, ErroSync> {
    if !pasta.is_dir() {
        return Err(ErroSync::Pasta);
    }
    let (lido, incompleto) = ler(pasta);
    if let Some(nome) = incompleto {
        return Err(ErroSync::Incompleto(nome));
    }
    let salvo = lido.as_ref().and_then(|(_, v)| v.get("salvoEm")).and_then(Value::as_str);
    if lido.as_ref().is_some_and(|l| decidir(d, l).is_some()) && salvo != trocar {
        return Err(ErroSync::HaNovo);
    }
    // com os relógios diferentes, o que se grava agora ainda tem de ser o mais novo
    let agora = [salvo, ultima(d)]
        .into_iter()
        .flatten()
        .filter_map(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|s| s.with_timezone(&Utc) + Duration::from_millis(1))
        .fold(agora, DateTime::max);
    let pacote = pacote_sync(d, agora);
    let salvo_em = pacote.get("salvoEm").and_then(Value::as_str).unwrap_or_default().to_owned();
    let json = serde_json::to_vec(&pacote)?;
    if json.len() as u64 > LIMITE {
        return Err(ErroSync::Grande);
    }
    let destino = pasta.join(ARQUIVO);
    let tmp = pasta.join(format!("{ARQUIVO}.tmp"));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&json)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, &destino)?;
    Ok(salvo_em)
}

/// O arquivo `minhas-contas-sync*.json` com o `salvoEm` mais novo. Arquivo pela metade (ainda sincronizando),
/// grande demais ou sem `salvoEm` é ignorado. `None` se a pasta não existe ou não tem nenhum válido.
#[must_use]
pub fn ler_mais_novo(pasta: &Path) -> Option<(PathBuf, Value)> {
    ler(pasta).0
}

/// O pacote mais novo e o nome de um arquivo da sincronização que não deu para ler (se houver).
fn ler(pasta: &Path) -> (Option<(PathBuf, Value)>, Option<String>) {
    let mut melhor: Option<(PathBuf, Value, String)> = None;
    let mut incompleto = None;
    let Ok(arquivos) = fs::read_dir(pasta) else { return (None, None) };
    for e in arquivos.flatten() {
        let nome = e.file_name().to_string_lossy().into_owned();
        if !eh_arquivo_sync(&nome) || e.path().is_dir() {
            continue;
        }
        let pequeno = e.metadata().is_ok_and(|m| m.len() <= LIMITE);
        let lido = pequeno.then(|| fs::read(e.path()).ok()).flatten();
        let Some(v) = lido.and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            incompleto = Some(nome);
            continue;
        };
        let Some(salvo) = v.get("salvoEm").and_then(Value::as_str).map(str::to_owned) else { continue };
        if melhor.as_ref().is_none_or(|m| salvo > m.2) {
            melhor = Some((e.path(), v, salvo));
        }
    }
    (melhor.map(|(p, v, _)| (p, v)), incompleto)
}

/// Quantos itens de cada coleção, para a interface mostrar no conflito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contagem {
    pub contas: usize,
    pub receb: usize,
    pub bancos: usize,
    pub compras: usize,
    pub aplic: usize,
    pub extrato: usize,
}

fn contar(v: &Value) -> Contagem {
    let n = |k: &str| v.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    Contagem {
        contas: n("contas"),
        receb: n("receb"),
        bancos: n("bancos"),
        compras: n("compras"),
        aplic: n("aplic"),
        extrato: n("extrato"),
    }
}

/// O que fazer com um arquivo de sincronização lido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decisao {
    /// Não é um arquivo da sincronização do Fechou a Conta!
    Invalido,
    /// Gravado por este mesmo aparelho: nada a fazer.
    MesmoAparelho,
    /// Não é mais novo que a última sincronização: só carregar se o usuário escolheu o arquivo à mão.
    Velho { salvo_em: String },
    /// Os dois lados mudaram desde a última sincronização: a interface pergunta qual manter.
    Conflito { salvo_em: String, este: Contagem, outro: Contagem },
    /// Mais novo: a interface confirma e chama `aplicar`.
    Novo { salvo_em: String },
}

/// Compara o pacote com os dados deste aparelho (a parte de decidir do `aplicarSync`).
#[must_use]
pub fn avaliar(d: &Dados, pacote: &Value) -> Decisao {
    let Some(salvo_em) = pacote.get("salvoEm").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
    else {
        return Decisao::Invalido;
    };
    if !pacote.get("contas").is_some_and(Value::is_array) {
        return Decisao::Invalido;
    }
    let disp = pacote.get("dispositivo").and_then(Value::as_str);
    if disp.is_some() && disp == d.cfg.dispositivo.as_deref() {
        return Decisao::MesmoAparelho;
    }
    let velho = ultima(d).is_some_and(|u| salvo_em.as_str() <= u);
    if d.cfg.mudou_desde_sync == Some(true) && !velho {
        return conflito(d, pacote, salvo_em);
    }
    if velho { Decisao::Velho { salvo_em } } else { Decisao::Novo { salvo_em } }
}

fn ultima(d: &Dados) -> Option<&str> {
    d.cfg.extras.get("ultimaSync").and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn conflito(d: &Dados, pacote: &Value, salvo_em: String) -> Decisao {
    let este = contar(&Value::Object(dados_para_legado(d)));
    Decisao::Conflito { salvo_em, este, outro: contar(pacote) }
}

/// `Novo` ou `Conflito` se o pacote lido é do outro aparelho e este ainda não viu; senão, `None`.
fn decidir(d: &Dados, (arquivo, pacote): &(PathBuf, Value)) -> Option<Decisao> {
    match avaliar(d, pacote) {
        // o arquivo que este aparelho grava voltou com outro conteúdo: o relógio do outro está atrasado, ou a
        // pasta mudou. Não dá para saber qual é o mais novo, então a pessoa escolhe
        Decisao::Velho { salvo_em }
            if arquivo.file_name().is_some_and(|n| n.eq_ignore_ascii_case(ARQUIVO))
                && ultima(d) != Some(&*salvo_em) =>
        {
            Some(conflito(d, pacote, salvo_em))
        }
        x @ (Decisao::Novo { .. } | Decisao::Conflito { .. }) => Some(x),
        _ => None,
    }
}

/// O que o outro aparelho salvou na pasta e este ainda não viu.
#[must_use]
pub fn novidade(pasta: &Path, d: &Dados) -> Option<(Value, Decisao)> {
    let lido = ler(pasta).0?;
    let decisao = decidir(d, &lido)?;
    Some((lido.1, decisao))
}

/// Substitui os dados deste aparelho pelos do pacote (a parte de gravar do `aplicarSync`): cada coleção que
/// veio como lista troca a daqui; a configuração vem junto se o pacote trouxe e "Levar as configurações" não
/// está desligado aqui, mas as chaves deste aparelho (`CFG_LOCAL`) ficam. Depois: `ultimaSync` = `salvoEm` e
/// `mudouDesdeSync` falso (decisão 1 do plano).
///
/// # Errors
/// Se o pacote não couber nas entidades (o `Dados` deste aparelho não muda).
pub fn aplicar(d: &mut Dados, pacote: &Value) -> Result<(), ErroSync> {
    let mut local = dados_para_legado(d);
    let cfg_local = match local.remove("cfg") {
        Some(Value::Object(c)) => c,
        _ => Map::new(),
    };
    let mut novo = local;
    for (k, v) in &mut novo {
        if let Some(lista @ Value::Array(_)) = pacote.get(k) {
            v.clone_from(lista);
        }
    }
    let levar =
        pacote.get("cfg").is_some_and(Value::is_object) && cfg_local.get("syncCfg") != Some(&Value::Bool(false));
    let mut cfg = if levar { pacote["cfg"].as_object().cloned().unwrap_or_default() } else { cfg_local.clone() };
    for k in CFG_LOCAL {
        cfg.remove(k);
        if let Some(v) = cfg_local.get(k) {
            cfg.insert(k.into(), v.clone());
        }
    }
    cfg.insert("ultimaSync".into(), pacote.get("salvoEm").cloned().unwrap_or(Value::Null));
    cfg.insert("mudouDesdeSync".into(), Value::Bool(false));
    novo.insert("cfg".into(), Value::Object(cfg));
    *d = dados_de_legado(Value::Object(novo))?;
    Ok(())
}

/// Gravar 3 s depois da última mudança: `mudou()` a cada alteração, `pronto()` diz se já pode gravar.
#[derive(Debug, Default)]
pub struct Atraso {
    ultima: Option<Instant>,
}

impl Atraso {
    pub fn mudou(&mut self, agora: Instant) {
        self.ultima = Some(agora);
    }

    /// Verdadeiro uma vez, quando passaram 3 s sem mudança; depois volta a esperar a próxima.
    pub fn pronto(&mut self, agora: Instant) -> bool {
        match self.ultima {
            Some(t) if agora.duration_since(t) >= ATRASO => {
                self.ultima = None;
                true
            }
            _ => false,
        }
    }

    /// Acabou de chegar uma sincronização: não devolve na hora o que acabou de receber.
    pub fn cancelar(&mut self) {
        self.ultima = None;
    }
}
