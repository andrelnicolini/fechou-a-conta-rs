//! Acesso: perfis cifrados (um cofre + um banco por pasta), entrar, recuperar, PIN, modo demo e importação do app
//! antigo. Sem Slint, para testar sem janela; `acesso/tela.rs` liga isto à interface. Ver ADR 0002 e passo 12b.

pub mod historico;
pub mod tela;

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use argon2::{Algorithm, Argon2, Params, Version};
use chrono::{NaiveDate, NaiveDateTime};
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_legacy::importar::Relatorio;
use fc_store::Base;
use fc_vault::{Cofre, Jeitos, Kdf};
use rand::Rng;
use secrecy::SecretString;

/// Arquivo do banco cifrado dentro da pasta do perfil (ao lado do `chaves.json` do cofre).
const BANCO: &str = "dados.db";
/// Chave da tabela `meta` com o PIN: fora do `cfg`, para nunca ir para backup nem sincronização.
const META_PIN: &str = "pin";
/// Onde está o último backup, fora do banco: serve justamente quando o banco não abre.
const ULTIMO_BACKUP: &str = "ultimo-backup.txt";
/// Onde ficam as pastas dos perfis trocados por um backup restaurado: `<perfil>-<GUARDADA_EM>`.
const SUBSTITUIDOS: &str = ".substituidos";
const GUARDADA_EM: &str = "%Y-%m-%d_%H%M%S";
/// Original: 5 PINs errados em seguida travam por 30 s.
const PIN_ERROS: u32 = 5;
const PIN_ESPERA: Duration = Duration::from_secs(30);

/// Pergunta secreta escolhida e a resposta digitada.
pub type Resposta = (String, String);

/// Erro já com o texto para mostrar ao usuário.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Erro(pub String);

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<fc_vault::ErroCofre> for Erro {
    fn from(e: fc_vault::ErroCofre) -> Self {
        use fc_vault::ErroCofre as E;
        Self(match e {
            E::SenhaErrada => "Senha errada.".into(),
            E::Espere { segundos } => format!("Muitas tentativas erradas. Espere {segundos} s e tente de novo."),
            E::JaExiste => "Já existe um perfil com esse nome.".into(),
            E::NaoExiste => "Esse perfil não existe neste computador.".into(),
            E::SemEsseJeito => "Este perfil não tem esse jeito de recuperar o acesso.".into(),
            E::RespostaCurta => format!("A resposta precisa de pelo menos {} letras.", fc_vault::pergunta::MINIMO),
            outro => format!("Não deu para abrir o perfil: {outro}."),
        })
    }
}

impl From<fc_sync::backup::ErroBackup> for Erro {
    fn from(e: fc_sync::backup::ErroBackup) -> Self {
        Self(format!("Não deu para fazer o backup: {e}."))
    }
}

impl From<fc_store::ErroBase> for Erro {
    fn from(e: fc_store::ErroBase) -> Self {
        Self(format!("Não deu para abrir os dados do perfil: {e}."))
    }
}

impl From<fc_legacy::formato::ErroFormato> for Erro {
    fn from(e: fc_legacy::formato::ErroFormato) -> Self {
        Self(format!("Esse arquivo não é um backup do app antigo: {e}."))
    }
}

/// O último backup do perfil desta pasta, se o arquivo ainda está lá.
#[must_use]
pub fn ultimo_backup(pasta: &Path) -> Option<PathBuf> {
    let p = PathBuf::from(std::fs::read_to_string(pasta.join(ULTIMO_BACKUP)).ok()?);
    p.is_file().then_some(p)
}

/// O perfil não abriu depois de a senha conferir: diz o que houve e o que fazer.
fn nao_abriu(e: fc_store::ErroBase, pasta: &Path) -> Erro {
    use fc_store::ErroBase as E;
    let houve = match e {
        E::VersaoNova => {
            return Erro(
                "Este perfil foi usado numa versão mais nova do app. Instale a versão nova para abrir.".into(),
            );
        }
        E::Ausente => "o arquivo com os dados não está na pasta do perfil",
        e if e.danificado() => "o arquivo dos dados está danificado",
        outro => return outro.into(),
    };
    let onde = ultimo_backup(pasta).map_or_default(|p| format!(" O último está em {}.", p.display()));
    Erro(format!("A senha está certa, mas {houve}. Use “Restaurar um backup” para recuperar.{onde}"))
}

/// Pasta com um subdiretório por perfil. `FC_DADOS` troca a pasta (testes e desenvolvimento).
#[must_use]
pub fn raiz() -> PathBuf {
    if let Some(p) = std::env::var_os("FC_DADOS") {
        return PathBuf::from(p);
    }
    directories::ProjectDirs::from("br", "andrelnicolini", "Fechou a Conta")
        .map_or_else(|| PathBuf::from("perfis"), |d| d.data_dir().join("perfis"))
}

/// Pasta padrão dos backups `.fcbak`: `Documentos/Fechou a Conta/backups` (o app antigo usa `Minhas Contas`, com
/// JSON sem cifra: as duas não se misturam). Com `FC_DADOS`, fica dentro dela, para os testes não mexerem nos Documentos.
#[must_use]
pub fn pasta_backups_padrao() -> PathBuf {
    if let Some(p) = std::env::var_os("FC_DADOS") {
        return PathBuf::from(p).join("backups");
    }
    directories::UserDirs::new()
        .and_then(|u| u.document_dir().map(|d| d.join("Fechou a Conta").join("backups")))
        .unwrap_or_else(|| raiz().with_file_name("backups"))
}

/// O nome do perfil vira nome de pasta: sem caracteres proibidos no Windows nem nomes reservados.
///
/// # Errors
/// O motivo, para mostrar ao usuário.
pub fn nome_valido(nome: &str) -> Result<&str, Erro> {
    let n = nome.trim();
    let erro = |m: &str| Err(Erro(m.into()));
    if n.is_empty() {
        return erro("Dê um nome ao perfil.");
    }
    if n.chars().count() > 40 {
        return erro("O nome do perfil pode ter até 40 letras.");
    }
    if n.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)) || n.ends_with('.') {
        return erro("O nome do perfil não pode ter < > : \" / \\ | ? * nem terminar com ponto.");
    }
    let base = n.split('.').next().unwrap_or(n).to_ascii_uppercase();
    let reservado = ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str())
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit());
    if reservado {
        return erro("Esse nome é reservado pelo Windows; escolha outro.");
    }
    Ok(n)
}

/// # Errors
/// Senha curta (o original pede 6) ou repetição diferente.
pub fn senha_valida(senha: &str, repete: &str) -> Result<(), Erro> {
    if senha.chars().count() < 6 {
        return Err(Erro("A senha precisa ter pelo menos 6 caracteres.".into()));
    }
    if senha != repete {
        return Err(Erro("As duas senhas estão diferentes.".into()));
    }
    Ok(())
}

/// Troca a senha de um perfil conferindo a atual, com a mesma trava de tentativas da entrada (Configurações ›
/// Segurança). Pesado (Argon2): rode fora da interface.
///
/// # Errors
/// Senha atual errada (com espera depois de vários erros), erro de disco.
pub fn trocar_senha(raiz: &Path, perfil: &str, atual: &SecretString, nova: &SecretString) -> Result<(), Erro> {
    let pasta = raiz.join(nome_valido(perfil)?);
    Ok(desbloquear(&pasta, perfil, atual)?.trocar_senha(&pasta, nova)?)
}

/// Confere a senha sem abrir o banco: quem esqueceu o PIN troca ou tira o PIN com a senha. Pesado, como `trocar_senha`.
///
/// # Errors
/// Senha errada (com espera depois de vários erros), perfil inexistente.
pub fn senha_confere(raiz: &Path, perfil: &str, senha: &SecretString) -> Result<(), Erro> {
    let pasta = raiz.join(nome_valido(perfil)?);
    desbloquear(&pasta, perfil, senha)?;
    Ok(())
}

/// Abre o cofre com a senha; a senha errada fica no histórico de acessos.
fn desbloquear(pasta: &Path, perfil: &str, senha: &SecretString) -> Result<Cofre, Erro> {
    Ok(anotando(pasta, historico::SENHA_ERRADA, Cofre::desbloquear(pasta, perfil.trim(), senha))?)
}

fn anotando<T>(pasta: &Path, errou: &str, r: Result<T, fc_vault::ErroCofre>) -> Result<T, fc_vault::ErroCofre> {
    r.inspect_err(|e| {
        if matches!(e, fc_vault::ErroCofre::SenhaErrada) {
            historico::anotar(pasta, errou);
        }
    })
}

/// O que está escrito num `.fcbak` (perfil e data), para conferir antes de restaurar.
///
/// # Errors
/// Se o arquivo não é um backup do Fechou a Conta.
pub fn ler_manifesto(arquivo: &Path) -> Result<fc_sync::backup::Manifesto, Erro> {
    fc_sync::backup::manifesto(arquivo)
        .map_err(|e| Erro(format!("Esse arquivo não é um backup do Fechou a Conta ({e}).")))
}

/// Restaura um `.fcbak` na pasta do perfil escrito nele e devolve o nome do perfil. Se o perfil já existe, a pasta de
/// agora não é apagada: vai para `.substituidos/<perfil>-<data>` (fora da lista de perfis). O perfil restaurado abre
/// com a senha que tinha no dia do backup (ou com a pergunta secreta / código de recuperação daquele dia).
///
/// # Errors
/// Arquivo que não é backup, nome de perfil inválido, erro de disco (aí a pasta de antes volta para o lugar).
pub fn restaurar_backup(raiz: &Path, arquivo: &Path) -> Result<String, Erro> {
    let m = ler_manifesto(arquivo)?;
    let nome = nome_valido(&m.perfil)?.to_owned();
    let pasta = raiz.join(&nome);
    let erro = |e: &dyn fmt::Display| Erro(format!("Não deu para restaurar o backup: {e}."));
    let guardada = if pasta.exists() {
        let quando = chrono::Local::now().format(GUARDADA_EM);
        let destino = raiz.join(SUBSTITUIDOS).join(format!("{nome}-{quando}"));
        std::fs::create_dir_all(raiz.join(SUBSTITUIDOS)).map_err(|e| erro(&e))?;
        std::fs::rename(&pasta, &destino).map_err(|e| erro(&e))?;
        Some(destino)
    } else {
        None
    };
    if let Err(e) = fc_sync::backup::restaurar(arquivo, &pasta) {
        let _ = std::fs::remove_dir_all(&pasta);
        if let Some(g) = guardada {
            let _ = std::fs::rename(&g, &pasta);
        }
        return Err(erro(&e));
    }
    Ok(nome)
}

/// As pastas que `restaurar_backup` guardou deste perfil, da mais antiga para a mais nova.
#[must_use]
pub fn guardadas(raiz: &Path, perfil: &str) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(raiz.join(SUBSTITUIDOS)) else { return Vec::new() };
    let mut v: Vec<PathBuf> = dir
        .flatten()
        .filter(|e| {
            // "Casa" não pode levar junto as de "Casa-2"
            let nome = e.file_name();
            let quando = nome.to_str().and_then(|n| n.strip_prefix(perfil)?.strip_prefix('-'));
            quando.is_some_and(|q| NaiveDateTime::parse_from_str(q, GUARDADA_EM).is_ok())
        })
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// Bytes dos arquivos destas pastas.
#[must_use]
pub fn tamanho_de(pastas: &[PathBuf]) -> u64 {
    let arquivos = pastas.iter().filter_map(|p| std::fs::read_dir(p).ok()).flatten().flatten();
    arquivos.filter_map(|a| a.metadata().ok()).filter(std::fs::Metadata::is_file).map(|m| m.len()).sum()
}

/// Perfis criados neste computador, em ordem alfabética. Um que perdeu o arquivo dos dados continua na lista: ao
/// entrar, o app explica e mostra onde está o último backup.
#[must_use]
pub fn perfis(raiz: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(raiz) else { return Vec::new() };
    let mut v: Vec<String> = dir
        .flatten()
        .filter_map(|e| Some((e.path(), e.file_name().into_string().ok()?)))
        .filter(|(p, nome)| p.join(BANCO).exists() || Cofre::jeitos(p, nome).is_ok())
        .map(|(_, nome)| nome)
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Id no formato do `uid()` do original.
#[must_use]
pub fn novo_id() -> Id {
    let ms =
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let mut b = [0u8; 8];
    rand::rng().fill_bytes(&mut b);
    Id::novo(ms, u64::from_le_bytes(b))
}

/// Perfil vazio com o que o `carregar()` do original cria sozinho (categorias, fontes, dispositivo).
#[must_use]
pub fn dados_novos() -> Dados {
    fc_legacy::importar::importar(serde_json::json!({ "contas": [] }), &mut || novo_id())
        .expect("perfil vazio sempre importa")
        .0
}

/// Modo demo: dados de exemplo só em memória (nunca gravados, nunca misturados com um perfil).
#[must_use]
pub fn dados_demo(hoje: NaiveDate) -> Dados {
    let mut d = dados_novos();
    fc_core::demo::semear_demo(&mut d, hoje, &mut || novo_id());
    d.cfg.demo_pronto = Some(true);
    d
}

/// Põe em `meta` o texto das linhas que não puderam ser lidas e tira elas das coleções, para avisar uma vez só.
fn guardar_ilegiveis(base: &mut Base, ruins: &[fc_store::Ilegivel], dados: &Dados) -> Result<(), fc_store::ErroBase> {
    let mut todas: Vec<fc_store::Ilegivel> =
        base.ler_meta("ilegiveis")?.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    todas.extend(ruins.iter().filter(|r| !todas.contains(r)).cloned().collect::<Vec<_>>());
    base.gravar_meta("ilegiveis", Some(&serde_json::to_string(&todas)?))?;
    base.gravar_dados(dados)
}

/// Perfil aberto: chave do banco em memória e conexão com o banco cifrado.
pub struct Sessao {
    cofre: Cofre,
    pasta: PathBuf,
    base: Base,
    /// O que está gravado agora: só as coleções diferentes disto são reescritas.
    gravado: Box<Dados>,
    /// Registros que esta versão não conseguiu ler ao abrir (ficaram guardados à parte, em `meta`).
    pub ilegiveis: usize,
}

impl fmt::Debug for Sessao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sessao").field("perfil", &self.cofre.perfil()).finish_non_exhaustive()
    }
}

impl Sessao {
    /// Cria a pasta, o cofre (com a pergunta secreta) e o banco de um perfil novo com `dados`.
    ///
    /// # Errors
    /// Nome inválido, perfil que já existe, resposta curta, erro de disco.
    pub fn criar(
        raiz: &Path,
        nome: &str,
        senha: &SecretString,
        dados: &Dados,
        pergunta: &Resposta,
    ) -> Result<Self, Erro> {
        Self::criar_com(raiz, nome, senha, dados, Kdf::PADRAO, pergunta)
    }

    pub(crate) fn criar_com(
        raiz: &Path,
        nome: &str,
        senha: &SecretString,
        dados: &Dados,
        kdf: Kdf,
        (pergunta, resposta): &Resposta,
    ) -> Result<Self, Erro> {
        let nome = nome_valido(nome)?;
        let pasta = raiz.join(nome);
        if pasta.exists() {
            return Err(Erro("Já existe um perfil com esse nome.".into()));
        }
        let r = (|| {
            let cofre = Cofre::criar_com(&pasta, nome, senha, kdf, pergunta, resposta)?;
            let mut base = Base::abrir(&pasta.join(BANCO), cofre.chave_banco())?;
            base.gravar_dados(dados)?;
            Ok(Self { cofre, pasta: pasta.clone(), base, gravado: Box::new(dados.clone()), ilegiveis: 0 })
        })();
        if r.is_err() {
            // a pasta acabou de ser criada por esta chamada: sem limpar, o nome ficaria preso a um perfil pela metade
            let _ = std::fs::remove_dir_all(&pasta);
        }
        r
    }

    /// # Errors
    /// Senha errada (com espera depois de vários erros), perfil inexistente, banco corrompido.
    pub fn entrar(raiz: &Path, nome: &str, senha: &SecretString) -> Result<(Self, Dados), Erro> {
        let pasta = raiz.join(nome_valido(nome)?);
        let cofre = desbloquear(&pasta, nome, senha)?;
        Self::abrir(cofre, pasta, historico::ENTROU)
    }

    /// Jeitos de recuperar o acesso de um perfil (lidos sem a senha).
    ///
    /// # Errors
    /// Nome inválido, perfil inexistente ou `chaves.json` estragado.
    pub fn jeitos(raiz: &Path, nome: &str) -> Result<Jeitos, Erro> {
        Ok(Cofre::jeitos(&raiz.join(nome_valido(nome)?), nome.trim())?)
    }

    /// Esqueceu a senha: entra com a resposta da pergunta secreta (ou, num perfil antigo que ainda não escolheu a
    /// pergunta, com o código de recuperação) e grava a senha nova.
    ///
    /// # Errors
    /// Como `entrar`.
    pub fn recuperar(raiz: &Path, nome: &str, resposta: &str, nova: &SecretString) -> Result<(Self, Dados), Erro> {
        let pasta = raiz.join(nome_valido(nome)?);
        let j = Cofre::jeitos(&pasta, nome.trim())?;
        let cofre = if j.pergunta.is_none() && j.codigo_antigo {
            Cofre::recuperar_codigo(&pasta, nome.trim(), resposta, nova)
        } else {
            Cofre::recuperar_pergunta(&pasta, nome.trim(), resposta, nova)
        };
        let cofre = anotando(&pasta, historico::RESPOSTA_ERRADA, cofre)?;
        Self::abrir(cofre, pasta, historico::SENHA_NOVA)
    }

    /// Esqueceu a senha: entra com a assinatura do Windows Hello e grava a senha nova.
    ///
    /// # Errors
    /// Como `entrar`.
    pub fn recuperar_hello(
        raiz: &Path,
        nome: &str,
        assinatura: &[u8],
        nova: &SecretString,
    ) -> Result<(Self, Dados), Erro> {
        let pasta = raiz.join(nome_valido(nome)?);
        let cofre = Cofre::recuperar_hello(&pasta, nome.trim(), assinatura, nova)?;
        Self::abrir(cofre, pasta, historico::SENHA_NOVA)
    }

    fn abrir(cofre: Cofre, pasta: PathBuf, como: &str) -> Result<(Self, Dados), Erro> {
        let r = Base::abrir_existente(&pasta.join(BANCO), cofre.chave_banco()).and_then(|mut base| {
            let (dados, ruins) = base.carregar_o_que_der()?;
            if !ruins.is_empty() {
                guardar_ilegiveis(&mut base, &ruins, &dados)?;
            }
            Ok((base, dados, ruins.len()))
        });
        let (base, dados, ilegiveis) = r.map_err(|e| nao_abriu(e, &pasta))?;
        historico::anotar(&pasta, como);
        Ok((Self { cofre, pasta, base, gravado: Box::new(dados.clone()), ilegiveis }, dados))
    }

    #[must_use]
    pub fn perfil(&self) -> &str {
        self.cofre.perfil()
    }

    /// # Errors
    /// Erro de SQL; o banco fica como estava.
    pub fn salvar(&mut self, d: &Dados) -> Result<(), Erro> {
        if *self.gravado != *d {
            self.base
                .gravar_mudancas(d, Some(&self.gravado))
                .map_err(|e| Erro(format!("Não deu para salvar as mudanças: {e}.")))?;
            *self.gravado = d.clone();
        }
        Ok(())
    }

    /// Os dados como estão gravados agora.
    #[must_use]
    pub fn gravado(&self) -> &Dados {
        &self.gravado
    }

    /// Um valor que é só deste computador (tabela `meta`: não vai para o tablet).
    #[must_use]
    pub fn local(&self, chave: &str) -> Option<String> {
        self.base.ler_meta(chave).ok().flatten()
    }

    /// # Errors
    /// Erro de SQL.
    pub fn definir_local(&self, chave: &str, valor: Option<&str>) -> Result<(), Erro> {
        Ok(self.base.gravar_meta(chave, valor)?)
    }

    /// Apaga os arquivos que nenhuma conta nem produto usa mais.
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn apagar_anexos_orfaos(&self, d: &Dados) -> Result<usize, Erro> {
        let produtos = fc_core::regras::produtos::produtos(d);
        let das_contas = d.contas.iter().flat_map(|c| c.anexos.iter().flatten()).map(|a| a.id.as_str());
        let usados: Vec<&str> = das_contas.chain(produtos.iter().filter_map(|p| p.foto.as_deref())).collect();
        Ok(fc_store::anexos::apagar_orfaos(self.base.conexao(), &usados)?)
    }

    /// Guarda o arquivo de uma conta ou de um produto (cifrado, dentro do banco do perfil).
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn guardar_anexo(&self, id: &str, conta: &str, nome: &str, mime: &str, dados: &[u8]) -> Result<(), Erro> {
        let a = fc_store::anexos::Anexo {
            id: id.into(),
            dono_tipo: "conta".into(),
            dono_id: conta.into(),
            nome: nome.into(),
            mime: mime.into(),
            dados: dados.to_vec(),
            criado_em: chrono::Local::now().to_rfc3339(),
        };
        Ok(fc_store::anexos::guardar(self.base.conexao(), &a)?)
    }

    /// Os bytes de um arquivo guardado; `None` se não está neste aparelho.
    ///
    /// # Errors
    /// Erro de SQL.
    pub fn ler_anexo(&self, id: &str) -> Result<Option<Vec<u8>>, Erro> {
        Ok(fc_store::anexos::ler(self.base.conexao(), id)?.map(|a| a.dados))
    }

    /// # Errors
    /// Se o `chaves.json` não puder ser lido.
    pub fn jeitos_atuais(&self) -> Result<Jeitos, Erro> {
        Ok(Cofre::jeitos(&self.pasta, self.cofre.perfil())?)
    }

    /// Escolhe ou troca a pergunta secreta (o código de recuperação antigo deixa de valer).
    ///
    /// # Errors
    /// Resposta curta; se o `chaves.json` não puder ser gravado.
    pub fn definir_pergunta(&self, pergunta: &str, resposta: &str) -> Result<(), Erro> {
        Ok(self.cofre.definir_pergunta(&self.pasta, pergunta, resposta)?)
    }

    /// # Errors
    /// Se o `chaves.json` não puder ser gravado.
    pub fn definir_hello(&self, assinatura: &[u8]) -> Result<(), Erro> {
        Ok(self.cofre.definir_hello(&self.pasta, assinatura)?)
    }

    /// # Errors
    /// Se o `chaves.json` não puder ser gravado.
    pub fn tirar_hello(&self) -> Result<(), Erro> {
        Ok(self.cofre.tirar_hello(&self.pasta)?)
    }

    /// Backup `.fcbak` deste perfil em `destino`, com rodízio (`manter`, de 5 a 500). Devolve o arquivo criado.
    ///
    /// # Errors
    /// Erro de disco, do banco ou do ZIP (o arquivo pela metade não fica).
    pub fn backup(
        &self,
        destino: &Path,
        manter: usize,
        agora: chrono::DateTime<chrono::Local>,
    ) -> Result<PathBuf, Erro> {
        let arq = fc_sync::backup::fazer(
            &self.base,
            self.cofre.chave_banco(),
            &self.pasta,
            destino,
            self.perfil(),
            agora,
            manter,
        )?;
        // só ajuda a achar o backup se o banco estragar: não conseguir anotar não estraga o backup
        let _ = std::fs::write(self.pasta.join(ULTIMO_BACKUP), arq.display().to_string());
        Ok(arq)
    }

    /// Comprovantes guardados no banco ("O que está guardado").
    #[must_use]
    pub fn qtd_anexos(&self) -> Option<usize> {
        fc_store::anexos::contar(self.base.conexao()).ok()
    }

    /// Tamanho do banco cifrado em bytes, com o `-wal` (onde ficam as gravações recentes até o SQLite juntar).
    #[must_use]
    pub fn tamanho(&self) -> Option<u64> {
        let banco = std::fs::metadata(self.pasta.join(BANCO)).ok()?.len();
        let wal = std::fs::metadata(self.pasta.join(format!("{BANCO}-wal"))).map_or(0, |m| m.len());
        Some(banco + wal)
    }

    #[must_use]
    pub fn tem_pin(&self) -> bool {
        matches!(self.base.ler_meta(META_PIN), Ok(Some(_)))
    }

    /// Cria, troca (`Some`) ou tira (`None`) o PIN. O PIN só destrava a tela: a chave já está em memória.
    ///
    /// # Errors
    /// PIN fora de 4 a 8 números, erro de SQL.
    #[allow(dead_code, reason = "Configurações › Comportamento (passo 13f)")]
    pub fn definir_pin(&self, pin: Option<&str>) -> Result<(), Erro> {
        let Some(pin) = pin else { return Ok(self.base.gravar_meta(META_PIN, None)?) };
        if !(4..=8).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Erro("O PIN precisa ter de 4 a 8 números.".into()));
        }
        let mut sal = [0u8; 16];
        rand::rng().fill_bytes(&mut sal);
        let valor = format!("{}:{}", hex(&sal), hex(&hash_pin(pin, &sal)));
        Ok(self.base.gravar_meta(META_PIN, Some(&valor))?)
    }

    #[must_use]
    pub fn pin_confere(&self, pin: &str) -> bool {
        let Ok(Some(guardado)) = self.base.ler_meta(META_PIN) else { return false };
        let Some((sal, hash)) = guardado.split_once(':') else { return false };
        let Some(sal) = de_hex(sal) else { return false };
        let certo = hex(&hash_pin(pin, &sal)) == hash;
        if !certo {
            historico::anotar(&self.pasta, historico::PIN_ERRADO);
        }
        certo
    }

    /// A pasta do perfil neste computador.
    #[must_use]
    pub fn pasta(&self) -> &Path {
        &self.pasta
    }
}

/// Argon2id com os parâmetros mínimos do cofre: o PIN tem poucos dígitos, quem segura a força bruta é a trava.
fn hash_pin(pin: &str, sal: &[u8]) -> [u8; 32] {
    let Kdf { m, t, p } = Kdf::MINIMO;
    let params = Params::new(m, t, p, Some(32)).expect("parâmetros fixos válidos");
    let mut out = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(pin.as_bytes(), sal, &mut out)
        .expect("sal de 16 bytes");
    out
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    b.iter().fold(String::with_capacity(b.len() * 2), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn de_hex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

/// Trava de tentativas do PIN (em memória, como no original).
#[derive(Debug, Default)]
pub struct TravaPin {
    erros: u32,
    ate: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResultadoPin {
    Certo,
    Errado,
    Espere(u64),
}

impl TravaPin {
    pub fn tentar(&mut self, agora: Instant, certo: impl FnOnce() -> bool) -> ResultadoPin {
        if let Some(ate) = self.ate {
            if agora < ate {
                return ResultadoPin::Espere((ate - agora).as_secs().max(1));
            }
            *self = Self::default();
        }
        if certo() {
            *self = Self::default();
            return ResultadoPin::Certo;
        }
        self.erros += 1;
        if self.erros >= PIN_ERROS {
            self.ate = Some(agora + PIN_ESPERA);
            return ResultadoPin::Espere(PIN_ESPERA.as_secs());
        }
        ResultadoPin::Errado
    }
}

/// Um perfil do app antigo achado na pasta de backups (só o backup mais novo de cada um).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Antigo {
    /// `None`: backup manual ou de sincronização, sem nome de perfil.
    pub perfil: Option<String>,
    pub caminho: PathBuf,
    pub quando: Option<NaiveDateTime>,
}

/// Backups do app antigo agrupados por perfil, o mais novo de cada grupo.
#[must_use]
pub fn backups_antigos(pasta: &Path) -> Vec<Antigo> {
    fc_legacy::descobrir::backups_por_perfil(pasta)
        .into_iter()
        .filter_map(|(perfil, achados)| {
            achados.into_iter().next().map(|a| Antigo { perfil, caminho: a.caminho, quando: a.quando })
        })
        .collect()
}

/// Lê um backup do app antigo: os dados convertidos e o relatório do que foi encontrado.
///
/// # Errors
/// Arquivo que não abre ou não é do app.
pub fn ler_antigo(caminho: &Path) -> Result<(Dados, Relatorio), Erro> {
    let bytes = std::fs::read(caminho).map_err(|e| Erro(format!("Não deu para ler {}: {e}.", caminho.display())))?;
    let v = serde_json::from_slice(&bytes).map_err(|_| Erro("Esse arquivo não é um backup do app antigo.".into()))?;
    let (d, rel, _) = fc_legacy::importar::importar(v, &mut || novo_id())?;
    Ok((d, rel))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn senha(s: &str) -> SecretString {
        SecretString::from(s.to_owned())
    }

    fn resposta() -> Resposta {
        (fc_vault::pergunta::PERGUNTAS[0].into(), "Rex Pastor".into())
    }

    #[test]
    fn nomes_de_perfil() {
        assert_eq!(nome_valido("  Casa  "), Ok("Casa"));
        for ruim in ["", "a/b", "x:y", "fim.", "CON", "com1", "Lpt9.txt", &"x".repeat(41)] {
            assert!(nome_valido(ruim).is_err(), "{ruim:?}");
        }
        assert!(nome_valido("Comércio").is_ok());
        assert!(senha_valida("12345", "12345").is_err());
        assert!(senha_valida("123456", "123457").is_err());
        assert!(senha_valida("123456", "123456").is_ok());
    }

    #[test]
    fn restaurar_guarda_a_pasta_de_antes_e_abre_com_a_senha_da_epoca() {
        let raiz = tempfile::tempdir().unwrap();
        let mut d = dados_novos();
        d.cfg.extras.insert("nome".into(), "Antes".into());
        let s = Sessao::criar_com(raiz.path(), "Casa", &senha("segredo1"), &d, Kdf::MINIMO, &resposta()).unwrap();
        let bk = raiz.path().join("bk");
        std::fs::create_dir_all(&bk).unwrap();
        let arq = s.backup(&bk, 30, chrono::Local::now()).unwrap();
        assert_eq!(ler_manifesto(&arq).unwrap().perfil, "Casa");
        let mut s = s;
        d.cfg.extras.insert("nome".into(), "Depois".into());
        s.salvar(&d).unwrap();
        drop(s);
        trocar_senha(raiz.path(), "Casa", &senha("segredo1"), &senha("segredo2")).unwrap();

        assert_eq!(restaurar_backup(raiz.path(), &arq).unwrap(), "Casa");
        assert_eq!(perfis(raiz.path()), ["Casa"], "a pasta guardada não aparece como perfil");
        let g = guardadas(raiz.path(), "Casa");
        assert!(g.len() == 1 && tamanho_de(&g) > 0);
        assert!(guardadas(raiz.path(), "Cas").is_empty(), "as de outro perfil não aparecem");
        let (s, volta) = Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")).unwrap();
        assert_eq!(volta.cfg.extras.get("nome").and_then(|v| v.as_str()), Some("Antes"));
        drop(s);
        assert!(Sessao::entrar(raiz.path(), "Casa", &senha("segredo2")).is_err(), "a senha é a da época do backup");

        let lixo = raiz.path().join("nao-e-backup.fcbak");
        std::fs::write(&lixo, b"oi").unwrap();
        assert!(restaurar_backup(raiz.path(), &lixo).is_err());
        assert_eq!(perfis(raiz.path()), ["Casa"], "um arquivo ruim não mexe em nada");
    }

    #[test]
    fn acesso_cria_entra_recupera_e_guarda_pin() {
        let raiz = tempfile::tempdir().unwrap();
        let mut d = dados_novos();
        assert!(!d.cats.is_empty(), "perfil novo já vem com as categorias padrão");
        d.cfg.extras.insert("nome".into(), "Ana".into());
        let mut s = Sessao::criar_com(raiz.path(), "Casa", &senha("segredo1"), &d, Kdf::MINIMO, &resposta()).unwrap();
        assert_eq!(perfis(raiz.path()), ["Casa"]);
        assert!(Sessao::criar_com(raiz.path(), "Casa", &senha("outra123"), &d, Kdf::MINIMO, &resposta()).is_err());

        assert!(!s.tem_pin());
        assert!(s.definir_pin(Some("12a4")).is_err());
        s.definir_pin(Some("2468")).unwrap();
        assert!(s.pin_confere("2468") && !s.pin_confere("1357"));
        d.cfg.extras.insert("nome".into(), "Ana Maria".into());
        s.salvar(&d).unwrap();
        drop(s);

        assert_eq!(Sessao::entrar(raiz.path(), "Casa", &senha("errada")).unwrap_err(), Erro("Senha errada.".into()));
        // a trava depois da senha errada dura ~2 s (o tempo exato está testado no fc-vault); com a máquina
        // ocupada a próxima tentativa pode já chegar depois dela, então aqui só se espera ela passar
        let mut tentativas = 0;
        let (s, lido) = loop {
            match Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")) {
                Ok(x) => break x,
                Err(e) if e.0.starts_with("Muitas tentativas") && tentativas < 20 => {
                    tentativas += 1;
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(e) => panic!("{e}"),
            }
        };
        assert_eq!(lido.cfg.extras["nome"], "Ana Maria");
        assert!(s.tem_pin() && s.pin_confere("2468"), "PIN fica no banco cifrado");
        assert!(
            lido.cfg.extras.get("pin").is_none_or(serde_json::Value::is_null),
            "PIN nunca vai para o cfg (backup e sync)"
        );
        drop(s);

        let (s, _) = Sessao::recuperar(raiz.path(), "Casa", "rex  PASTOR", &senha("nova-senha")).unwrap();
        s.definir_pin(None).unwrap();
        assert!(!s.tem_pin());
        drop(s);
        assert!(Sessao::entrar(raiz.path(), "Casa", &senha("nova-senha")).is_ok());

        // Configurações › Segurança: trocar a senha pede a atual; a senha também vale no lugar do PIN
        trocar_senha(raiz.path(), "Casa", &senha("nova-senha"), &senha("terceira")).unwrap();
        senha_confere(raiz.path(), "Casa", &senha("terceira")).unwrap();
        assert_eq!(senha_confere(raiz.path(), "Casa", &senha("nova-senha")).unwrap_err(), Erro("Senha errada.".into()));
    }

    #[test]
    fn dados_estragados_dizem_onde_esta_o_backup() {
        let raiz = tempfile::tempdir().unwrap();
        let d = dados_demo(NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        let s = Sessao::criar_com(raiz.path(), "Casa", &senha("segredo1"), &d, Kdf::MINIMO, &resposta()).unwrap();
        let arq = s.backup(&raiz.path().join("bk"), 30, chrono::Local::now()).unwrap();
        // uma linha ilegível: o resto abre, e ela não se perde nem avisa de novo
        s.base
            .conexao()
            .execute("UPDATE contas SET dados = json_set(dados, '$.venc', 'ontem') WHERE ordem = 1", [])
            .unwrap();
        drop(s);
        let (s, lido) = Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")).unwrap();
        assert_eq!((s.ilegiveis, lido.contas.len()), (1, d.contas.len() - 1));
        assert!(s.local("ilegiveis").unwrap().contains("ontem"));
        drop(s);
        let (s, _) = Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")).unwrap();
        assert_eq!(s.ilegiveis, 0);
        drop(s);

        let banco = raiz.path().join("Casa").join(BANCO);
        std::fs::write(&banco, vec![7u8; 8192]).unwrap();
        let e = Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")).unwrap_err().0;
        assert!(e.contains("danificado") && e.contains(&arq.display().to_string()), "{e}");
        std::fs::remove_file(&banco).unwrap();
        let e = Sessao::entrar(raiz.path(), "Casa", &senha("segredo1")).unwrap_err().0;
        assert!(e.contains("não está na pasta") && !banco.exists(), "{e}");
    }

    #[test]
    fn trava_do_pin() {
        let mut t = TravaPin::default();
        let t0 = Instant::now();
        for _ in 0..4 {
            assert_eq!(t.tentar(t0, || false), ResultadoPin::Errado);
        }
        assert_eq!(t.tentar(t0, || false), ResultadoPin::Espere(30));
        assert_eq!(t.tentar(t0 + Duration::from_secs(10), || true), ResultadoPin::Espere(20));
        assert_eq!(t.tentar(t0 + Duration::from_secs(31), || true), ResultadoPin::Certo);
    }

    #[test]
    fn demo_e_importacao_do_antigo() {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        let demo = dados_demo(hoje);
        assert!(!demo.contas.is_empty() && demo.cfg.demo_pronto == Some(true));

        let pasta = tempfile::tempdir().unwrap();
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/golden/demo/2026-12-15/backup.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(golden).unwrap()).unwrap();
        for (perfil, arquivo) in
            [("Casa", "minhas-contas-2026-12-14_101500.json"), ("Loja", "minhas-contas-2026-12-15_090000.json")]
        {
            v["perfil"] = perfil.into();
            std::fs::write(pasta.path().join(arquivo), v.to_string()).unwrap();
        }
        std::fs::write(pasta.path().join("minhas-contas-2026-12-01_080000.json"), v.to_string()).unwrap();
        let achados = backups_antigos(pasta.path());
        assert_eq!(achados.len(), 2, "um por perfil, o mais novo");
        let loja = achados.iter().find(|a| a.perfil.as_deref() == Some("Loja")).unwrap();
        let (d, rel) = ler_antigo(&loja.caminho).unwrap();
        assert_eq!(d.contas.len(), demo.contas.len());
        assert!(rel.to_string().contains("Perfil: Loja"));
        assert!(ler_antigo(&pasta.path().join("nao-existe.json")).is_err());
    }
}
