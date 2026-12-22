//! Passo 5: ida e volta, chave errada, transação, cópia cifrada e integridade.

use fc_core::entidades::{Conta, Dados};
use fc_store::{Base, ErroBase, repositorios as repo};
use secrecy::SecretBox;

fn chave(b: u8) -> SecretBox<[u8; 32]> {
    SecretBox::new(Box::new([b; 32]))
}

#[test]
fn exemplo_grava_e_volta_identico() {
    let dir = tempfile::tempdir().unwrap();
    let arq = dir.path().join("dados.db");
    let d = Dados::exemplo();
    Base::abrir(&arq, &chave(7)).unwrap().gravar_dados(&d).unwrap();
    let b = Base::abrir(&arq, &chave(7)).unwrap();
    assert_eq!(b.carregar_dados().unwrap(), d);
    b.verificar_integridade().unwrap();
}

#[test]
fn banco_vazio_volta_com_os_padroes() {
    let dir = tempfile::tempdir().unwrap();
    let b = Base::abrir(&dir.path().join("dados.db"), &chave(1)).unwrap();
    assert_eq!(b.carregar_dados().unwrap(), Dados::default());
}

#[test]
fn arquivo_cifrado_e_chave_errada_falha() {
    let dir = tempfile::tempdir().unwrap();
    let arq = dir.path().join("dados.db");
    {
        let mut b = Base::abrir(&arq, &chave(7)).unwrap();
        b.gravar_dados(&Dados::exemplo()).unwrap();
    }
    for f in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(f.unwrap().path()).unwrap();
        assert!(!bytes.windows(9).any(|w| w == b"Imobili\xc3\xa1"), "texto às claras no disco");
        assert!(!bytes.starts_with(b"SQLite format 3"));
    }
    assert!(matches!(Base::abrir(&arq, &chave(8)), Err(ErroBase::ChaveErrada)));
}

#[test]
fn erro_na_transacao_desfaz_tudo() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Base::abrir(&dir.path().join("dados.db"), &chave(3)).unwrap();
    b.gravar_dados(&Dados::exemplo()).unwrap();
    let antes = b.carregar_dados().unwrap();
    let mut nova = antes.contas[0].clone();
    nova.id = "nova".into();
    let r: Result<(), ErroBase> = b.transacao(|tx| {
        repo::inserir(tx, &nova)?;
        repo::apagar::<Conta>(tx, "c1")?;
        Err(ErroBase::Integridade(vec!["falha de propósito".into()]))
    });
    assert!(r.is_err());
    assert_eq!(b.carregar_dados().unwrap(), antes);
}

#[test]
fn repositorio_por_id() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Base::abrir(&dir.path().join("dados.db"), &chave(4)).unwrap();
    b.gravar_dados(&Dados::exemplo()).unwrap();
    let c = b.conexao();
    let mut conta: Conta = repo::buscar(c, "c3").unwrap().unwrap();
    assert_eq!(conta.desc, "Internet");
    conta.paga = true;
    assert!(repo::atualizar(c, &conta).unwrap());
    assert!(repo::buscar::<Conta>(c, "c3").unwrap().unwrap().paga);
    assert!(repo::apagar::<Conta>(c, "c3").unwrap());
    assert!(repo::buscar::<Conta>(c, "c3").unwrap().is_none());
    assert!(!repo::apagar::<Conta>(c, "c3").unwrap());
    // a posição dos outros não muda e as colunas geradas servem para somar
    let ids: Vec<String> = repo::listar::<Conta>(c).unwrap().into_iter().map(|c| c.id.0).collect();
    assert_eq!(ids, ["c1", "c2", "c4", "c5"]);
    let pagas: i64 = c
        .query_row("SELECT sum(valor_centavos) FROM contas WHERE paga AND venc LIKE '2026-12-%'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(pagas, 150_000 + 16_140 + 80_000);
}

#[test]
fn anexos_ficam_cifrados_no_banco() {
    let dir = tempfile::tempdir().unwrap();
    let b = Base::abrir(&dir.path().join("dados.db"), &chave(5)).unwrap();
    let a = fc_store::anexos::Anexo {
        id: "an1".into(),
        dono_tipo: "conta".into(),
        dono_id: "c2".into(),
        nome: "cupom.pdf".into(),
        mime: "application/pdf".into(),
        dados: b"%PDF-1.4 conteudo secreto".to_vec(),
        criado_em: "2026-12-15T10:00:00-03:00".into(),
    };
    fc_store::anexos::guardar(b.conexao(), &a).unwrap();
    assert_eq!(fc_store::anexos::ler(b.conexao(), "an1").unwrap(), Some(a.clone()));
    assert_eq!(fc_store::anexos::contar(b.conexao()).unwrap(), 1);
    assert!(fc_store::anexos::apagar(b.conexao(), "an1").unwrap());
    assert_eq!(fc_store::anexos::ler(b.conexao(), "an1").unwrap(), None);
    // órfãos: só sai o que nenhuma conta usa
    for id in ["an2", "an3"] {
        fc_store::anexos::guardar(b.conexao(), &fc_store::anexos::Anexo { id: id.into(), ..a.clone() }).unwrap();
    }
    assert_eq!(fc_store::anexos::apagar_orfaos(b.conexao(), &["an3"]).unwrap(), 1);
    assert!(fc_store::anexos::ler(b.conexao(), "an3").unwrap().is_some());
    assert!(fc_store::anexos::ler(b.conexao(), "an2").unwrap().is_none());
}

#[test]
fn copia_cifrada_abre_com_a_chave_e_nao_sem() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = Base::abrir(&dir.path().join("dados.db"), &chave(9)).unwrap();
    b.gravar_dados(&Dados::exemplo()).unwrap();
    let copia = dir.path().join("copia.db");
    b.copiar_cifrado(&copia, &chave(9)).unwrap();
    assert!(!std::fs::read(&copia).unwrap().starts_with(b"SQLite format 3"));
    let c = Base::abrir(&copia, &chave(9)).unwrap();
    assert_eq!(c.carregar_dados().unwrap(), Dados::exemplo());
    drop(c);
    assert!(matches!(Base::abrir(&copia, &chave(1)), Err(ErroBase::ChaveErrada)));
}
