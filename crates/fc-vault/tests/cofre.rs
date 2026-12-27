//! Comportamento do cofre (passo 4 do plano).

use base64::Engine;
use fc_vault::{Cofre, ErroCofre, Jeitos, Kdf};
use secrecy::{ExposeSecret, SecretString};

fn s(x: &str) -> SecretString {
    x.to_owned().into()
}

const PERGUNTA: &str = "Em que cidade sua mãe nasceu?";

fn criar(pasta: &std::path::Path) -> Cofre {
    Cofre::criar_com(pasta, "p1", &s("senha certa"), Kdf::MINIMO, PERGUNTA, "São Paulo").unwrap()
}

fn limpa_tentativas(pasta: &std::path::Path) {
    let _ = std::fs::remove_file(pasta.join("tentativas.json"));
}

#[test]
fn senha_certa_abre_errada_nao() {
    let dir = tempfile::tempdir().unwrap();
    let c = criar(dir.path());
    let chave = *c.chave_banco().expose_secret();
    let aberto = Cofre::desbloquear(dir.path(), "p1", &s("senha certa")).unwrap();
    assert_eq!(*aberto.chave_banco().expose_secret(), chave);
    assert!(matches!(Cofre::desbloquear(dir.path(), "p1", &s("senha errada")), Err(ErroCofre::SenhaErrada)));
    // logo depois do erro, nem a senha certa entra: tem que esperar. A espera do 1º erro é de 1 s contado em
    // segundos inteiros e pode acabar durante o Argon2; com 5 erros (16 s) o teste não depende do relógio.
    let arq = dir.path().join("tentativas.json");
    let mut t: serde_json::Value = serde_json::from_slice(&std::fs::read(&arq).unwrap()).unwrap();
    t["erros"] = 5.into();
    std::fs::write(&arq, t.to_string()).unwrap();
    assert!(matches!(Cofre::desbloquear(dir.path(), "p1", &s("senha certa")), Err(ErroCofre::Espere { .. })));
    // apagar tentativas.json zera a espera, mas a senha errada continua errada
    std::fs::remove_file(dir.path().join("tentativas.json")).unwrap();
    assert!(matches!(Cofre::desbloquear(dir.path(), "p1", &s("outra")), Err(ErroCofre::SenhaErrada)));
    std::fs::remove_file(dir.path().join("tentativas.json")).unwrap();
    assert!(Cofre::desbloquear(dir.path(), "p1", &s("senha certa")).is_ok());
    assert!(!dir.path().join("tentativas.json").exists());
}

#[test]
fn trocar_senha_mantem_a_chave() {
    let dir = tempfile::tempdir().unwrap();
    let c = criar(dir.path());
    c.trocar_senha(dir.path(), &s("nova")).unwrap();
    let aberto = Cofre::desbloquear(dir.path(), "p1", &s("nova")).unwrap();
    assert_eq!(aberto.chave_banco().expose_secret(), c.chave_banco().expose_secret());
    assert!(matches!(Cofre::desbloquear(dir.path(), "p1", &s("senha certa")), Err(ErroCofre::SenhaErrada)));
}

#[test]
fn pergunta_secreta_grava_senha_nova() {
    let dir = tempfile::tempdir().unwrap();
    let c = criar(dir.path());
    assert_eq!(
        Cofre::jeitos(dir.path(), "p1").unwrap(),
        Jeitos { pergunta: Some(PERGUNTA.into()), hello: false, codigo_antigo: false }
    );
    let r = Cofre::recuperar_pergunta(dir.path(), "p1", "  sao   PAULO ", &s("depois de esquecer")).unwrap();
    assert_eq!(r.chave_banco().expose_secret(), c.chave_banco().expose_secret());
    assert!(Cofre::desbloquear(dir.path(), "p1", &s("depois de esquecer")).is_ok());
    assert!(matches!(Cofre::recuperar_pergunta(dir.path(), "p1", "Rio", &s("x")), Err(ErroCofre::SenhaErrada)));
    limpa_tentativas(dir.path());
    // trocar a pergunta invalida a resposta antiga
    r.definir_pergunta(dir.path(), "Qual foi o seu primeiro carro?", "Fusca azul").unwrap();
    assert!(matches!(Cofre::recuperar_pergunta(dir.path(), "p1", "sao paulo", &s("x")), Err(ErroCofre::SenhaErrada)));
    limpa_tentativas(dir.path());
    assert!(Cofre::recuperar_pergunta(dir.path(), "p1", "fusca azul", &s("x")).is_ok());
    assert!(matches!(r.definir_pergunta(dir.path(), PERGUNTA, " a "), Err(ErroCofre::RespostaCurta)));
}

#[test]
fn windows_hello_liga_recupera_e_desliga() {
    let dir = tempfile::tempdir().unwrap();
    let c = criar(dir.path());
    let assinatura = [7u8; 256];
    assert!(matches!(Cofre::recuperar_hello(dir.path(), "p1", &assinatura, &s("x")), Err(ErroCofre::SemEsseJeito)));
    c.definir_hello(dir.path(), &assinatura).unwrap();
    assert!(Cofre::jeitos(dir.path(), "p1").unwrap().hello);
    assert!(matches!(Cofre::recuperar_hello(dir.path(), "p1", &[8u8; 256], &s("x")), Err(ErroCofre::SenhaErrada)));
    limpa_tentativas(dir.path());
    let r = Cofre::recuperar_hello(dir.path(), "p1", &assinatura, &s("nova")).unwrap();
    assert_eq!(r.chave_banco().expose_secret(), c.chave_banco().expose_secret());
    r.tirar_hello(dir.path()).unwrap();
    assert!(!Cofre::jeitos(dir.path(), "p1").unwrap().hello);
}

#[test]
fn arquivo_adulterado_ou_fraco_e_recusado() {
    let dir = tempfile::tempdir().unwrap();
    criar(dir.path());
    let arq = dir.path().join("chaves.json");
    let original: serde_json::Value = serde_json::from_slice(&std::fs::read(&arq).unwrap()).unwrap();
    let grava = |v: &serde_json::Value| std::fs::write(&arq, serde_json::to_vec(v).unwrap()).unwrap();
    let tenta = || Cofre::desbloquear(dir.path(), "p1", &s("senha certa"));

    let mut v = original.clone();
    v["kdf"]["m"] = 8.into();
    grava(&v);
    assert!(matches!(tenta(), Err(ErroCofre::ParametrosFracos)));

    let mut v = original.clone();
    v["kdf"]["t"] = 4.into(); // parâmetros fazem parte do dado associado: mudar invalida
    grava(&v);
    assert!(tenta().is_err());

    let mut v = original.clone();
    v["perfil"] = "outro".into();
    grava(&v);
    assert!(matches!(tenta(), Err(ErroCofre::Adulterado)));

    let mut v = original.clone();
    v["senha"]["nonce"] = original["pergunta"]["copia"]["nonce"].clone();
    grava(&v);
    let _ = std::fs::remove_file(dir.path().join("tentativas.json"));
    assert!(tenta().is_err());

    grava(&original);
    let _ = std::fs::remove_file(dir.path().join("tentativas.json"));
    assert!(tenta().is_ok());
}

#[test]
fn nunca_sobrescreve_nem_aceita_parametros_fracos() {
    let dir = tempfile::tempdir().unwrap();
    criar(dir.path());
    assert!(matches!(
        Cofre::criar_com(dir.path(), "p1", &s("x"), Kdf::MINIMO, PERGUNTA, "Rex Pastor"),
        Err(ErroCofre::JaExiste)
    ));
    let outro = tempfile::tempdir().unwrap();
    assert!(matches!(
        Cofre::criar_com(outro.path(), "p1", &s("x"), Kdf { m: 1024, t: 1, p: 1 }, PERGUNTA, "Rex Pastor"),
        Err(ErroCofre::ParametrosFracos)
    ));
    assert!(!outro.path().join("chaves.json").exists());
    assert!(matches!(Cofre::desbloquear(outro.path(), "p1", &s("x")), Err(ErroCofre::NaoExiste)));
}

#[test]
fn chaves_json_nao_tem_a_chave_em_claro() {
    let dir = tempfile::tempdir().unwrap();
    let c = criar(dir.path());
    let bytes = Cofre::exportar_envelope(dir.path()).unwrap();
    let chave = c.chave_banco().expose_secret();
    assert!(!bytes.windows(32).any(|w| w == chave));
    let texto = String::from_utf8(bytes).unwrap();
    assert!(!texto.contains(&base64::engine::general_purpose::STANDARD.encode(chave)));
}
