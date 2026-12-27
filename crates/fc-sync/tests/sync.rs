//! Sincronização por pasta e backup .fcbak com pastas temporárias.

use std::fs;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone, Utc};
use fc_core::entidades::Dados;
use fc_store::Base;
use fc_sync::backup;
use fc_sync::pasta::{self, Atraso, Decisao};
use fc_vault::{Cofre, Kdf};
use secrecy::SecretString;
use serde_json::{Value, json};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).expect("data").with_timezone(&Utc)
}

fn aparelho(disp: &str) -> Dados {
    let mut d = Dados::exemplo();
    d.cfg.dispositivo = Some(disp.into());
    d.cfg.extras.insert("pastaSync".into(), "C:/Drive".into());
    d
}

#[test]
fn escreve_e_le_o_mais_novo() {
    let dir = tempfile::tempdir().unwrap();
    let celular = aparelho("celular");
    let salvo = pasta::escrever(dir.path(), &celular, utc("2026-12-15T10:00:00Z"), None).unwrap();
    assert_eq!(salvo, "2026-12-15T10:00:00.000Z");
    // cópia velha do Drive, arquivo pela metade e um que não é da sincronização
    let mut velho: Value = serde_json::from_slice(&fs::read(dir.path().join(pasta::ARQUIVO)).unwrap()).unwrap();
    velho["salvoEm"] = json!("2026-12-01T00:00:00.000Z");
    fs::write(dir.path().join("minhas-contas-sync (1).json"), velho.to_string()).unwrap();
    fs::write(dir.path().join("minhas-contas-sync (2).json"), "{\"salvoEm\":\"2027-").unwrap();
    fs::write(dir.path().join("outra-coisa.json"), "{\"salvoEm\":\"2099-01-01\"}").unwrap();
    let (arq, v) = pasta::ler_mais_novo(dir.path()).unwrap();
    assert_eq!(arq.file_name().unwrap(), pasta::ARQUIVO);
    assert_eq!(v["salvoEm"], "2026-12-15T10:00:00.000Z");
    // o pacote não leva as chaves deste aparelho
    assert!(v["cfg"].get("pastaSync").is_none());
    assert_eq!(v["dispositivo"], "celular");
    assert!(!dir.path().join(format!("{}.tmp", pasta::ARQUIVO)).exists());
    // pasta sumiu (OneDrive desconectado)
    assert!(matches!(
        pasta::escrever(&dir.path().join("nao-existe"), &celular, Utc::now(), None),
        Err(pasta::ErroSync::Pasta)
    ));
    assert!(pasta::ler_mais_novo(&dir.path().join("nao-existe")).is_none());
}

#[test]
fn decide_como_o_original() {
    let dir = tempfile::tempdir().unwrap();
    let mut celular = aparelho("celular");
    celular.contas.truncate(1);
    pasta::escrever(dir.path(), &celular, utc("2026-12-15T10:00:00Z"), None).unwrap();
    let (_, pacote) = pasta::ler_mais_novo(dir.path()).unwrap();

    let mut pc = aparelho("pc");
    assert_eq!(pasta::avaliar(&pc, &json!({ "contas": [] })), Decisao::Invalido);
    assert_eq!(pasta::avaliar(&pc, &json!({ "salvoEm": "2026-12-15", "contas": {} })), Decisao::Invalido);
    assert_eq!(pasta::avaliar(&celular, &pacote), Decisao::MesmoAparelho);
    assert_eq!(pasta::avaliar(&pc, &pacote), Decisao::Novo { salvo_em: "2026-12-15T10:00:00.000Z".into() });
    pc.cfg.extras.insert("ultimaSync".into(), "2026-12-15T10:00:00.000Z".into());
    assert!(matches!(pasta::avaliar(&pc, &pacote), Decisao::Velho { .. }));
    // mudou aqui mas o arquivo é velho: ainda é "velho", não conflito
    pc.cfg.mudou_desde_sync = Some(true);
    assert!(matches!(pasta::avaliar(&pc, &pacote), Decisao::Velho { .. }));
    pc.cfg.extras.insert("ultimaSync".into(), "2026-12-14T00:00:00.000Z".into());
    match pasta::avaliar(&pc, &pacote) {
        Decisao::Conflito { este, outro, .. } => {
            assert_eq!(este.contas, pc.contas.len());
            assert_eq!(outro.contas, 1);
        }
        x => panic!("esperava conflito: {x:?}"),
    }
}

#[test]
fn nao_grava_por_cima_do_que_o_tablet_salvou() {
    let dir = tempfile::tempdir().unwrap();
    let arq = dir.path().join(pasta::ARQUIVO);
    let mut pc = aparelho("pc");
    let salvo = pasta::escrever(dir.path(), &pc, utc("2026-12-15T10:00:00Z"), None).unwrap();
    pc.cfg.extras.insert("ultimaSync".into(), salvo.into());
    pc.cfg.mudou_desde_sync = Some(true);
    let mut pacote: Value = serde_json::from_slice(&fs::read(&arq).unwrap()).unwrap();
    pacote["dispositivo"] = json!("tablet");
    // mais novo, com o relógio do tablet atrasado, e ainda baixando
    for salvo in ["2026-12-15T10:05:00.000Z", "2026-12-15T09:55:00.000Z", ""] {
        pacote["salvoEm"] = json!(salvo);
        let mut texto = pacote.to_string();
        if salvo.is_empty() {
            texto.truncate(texto.len() / 2);
        }
        fs::write(&arq, &texto).unwrap();
        assert!(
            pasta::escrever(dir.path(), &pc, utc("2026-12-15T10:10:00Z"), None).is_err(),
            "gravou por cima: {salvo:?}"
        );
        assert_eq!(fs::read_to_string(&arq).unwrap(), texto);
        assert_eq!(pasta::novidade(dir.path(), &pc).is_some(), !salvo.is_empty());
    }
    // "Manter os deste": troca só o pacote que a pessoa viu, e fica mais novo mesmo com o tablet adiantado
    pacote["salvoEm"] = json!("2026-12-15T11:00:00.000Z");
    fs::write(&arq, pacote.to_string()).unwrap();
    let agora = utc("2026-12-15T10:10:00Z");
    let outro = pasta::escrever(dir.path(), &pc, agora, Some("2026-12-15T10:05:00.000Z"));
    assert!(matches!(outro, Err(pasta::ErroSync::HaNovo)));
    let salvo = pasta::escrever(dir.path(), &pc, agora, Some("2026-12-15T11:00:00.000Z")).unwrap();
    assert_eq!(salvo, "2026-12-15T11:00:00.001Z");
    // o que já foi recebido não impede a próxima gravação, nem a cópia velha que o tablet deixou
    pasta::aplicar(&mut pc, &pacote).unwrap();
    fs::write(&arq, pacote.to_string()).unwrap();
    pacote["salvoEm"] = json!("2026-12-01T00:00:00.000Z");
    fs::write(dir.path().join("minhas-contas-sync (1).json"), pacote.to_string()).unwrap();
    assert!(pasta::novidade(dir.path(), &pc).is_none());
    pasta::escrever(dir.path(), &pc, agora, None).unwrap();
}

#[test]
fn aplicar_substitui_e_guarda_o_que_e_deste_aparelho() {
    let dir = tempfile::tempdir().unwrap();
    let mut celular = aparelho("celular");
    celular.contas.truncate(2);
    celular.cfg.alerta = 9;
    pasta::escrever(dir.path(), &celular, utc("2026-12-15T10:00:00Z"), None).unwrap();
    let (_, pacote) = pasta::ler_mais_novo(dir.path()).unwrap();

    let mut pc = aparelho("pc");
    pc.cfg.mudou_desde_sync = Some(true);
    pasta::aplicar(&mut pc, &pacote).unwrap();
    assert_eq!(pc.contas, celular.contas);
    assert_eq!(pc.cfg.alerta, 9, "configuração veio junto");
    assert_eq!(pc.cfg.dispositivo.as_deref(), Some("pc"), "dispositivo deste aparelho fica");
    assert_eq!(pc.cfg.extras["pastaSync"], "C:/Drive");
    assert_eq!(pc.cfg.extras["ultimaSync"], "2026-12-15T10:00:00.000Z");
    assert_eq!(pc.cfg.mudou_desde_sync, Some(false), "decisão 1: não marca de novo");

    // "Levar as configurações" desligado aqui: só os dados vêm
    let mut pc2 = aparelho("pc");
    pc2.cfg.alerta = 3;
    pc2.cfg.extras.insert("syncCfg".into(), false.into());
    pasta::aplicar(&mut pc2, &pacote).unwrap();
    assert_eq!(pc2.cfg.alerta, 3);
    assert_eq!(pc2.contas.len(), 2);

    // pacote inválido não estraga os dados daqui
    let antes = pc2.clone();
    assert!(pasta::aplicar(&mut pc2, &json!({ "salvoEm": "x", "contas": [{ "valor": "abc" }] })).is_err());
    assert_eq!(pc2, antes);
}

#[test]
fn grava_tres_segundos_depois_da_ultima_mudanca() {
    let t = Instant::now();
    let mut a = Atraso::default();
    assert!(!a.pronto(t));
    a.mudou(t);
    a.mudou(t + Duration::from_secs(2));
    assert!(!a.pronto(t + Duration::from_secs(4)));
    assert!(a.pronto(t + Duration::from_secs(5)));
    assert!(!a.pronto(t + Duration::from_secs(9)), "uma vez só");
    a.mudou(t);
    a.cancelar();
    assert!(!a.pronto(t + Duration::from_secs(60)));
}

fn perfil_novo(pasta_perfil: &std::path::Path, senha: &str) -> (Base, Cofre, String) {
    let pergunta = fc_vault::pergunta::PERGUNTAS[1];
    let cofre =
        Cofre::criar_com(pasta_perfil, "Casa", &SecretString::from(senha), Kdf::MINIMO, pergunta, "resposta inventada")
            .unwrap();
    let mut base = Base::abrir(&pasta_perfil.join("dados.db"), cofre.chave_banco()).unwrap();
    base.gravar_dados(&Dados::exemplo()).unwrap();
    (base, cofre, "resposta inventada".into())
}

fn hora(h: u32, m: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 12, 15, h, m, 0).unwrap()
}

#[test]
fn backup_restaura_com_senha_e_com_a_pergunta() {
    let dir = tempfile::tempdir().unwrap();
    let perfil = dir.path().join("perfil");
    let destino = dir.path().join("backups");
    let (base, cofre, resposta) = perfil_novo(&perfil, "senha antiga");
    let arq = backup::fazer(&base, cofre.chave_banco(), &perfil, &destino, "Casa", hora(10, 0), 30).unwrap();
    assert_eq!(arq.extension().unwrap(), "fcbak");
    assert_eq!(backup::manifesto(&arq).unwrap().perfil, "Casa");
    // nada sem cifra ao lado
    assert_eq!(fs::read_dir(&destino).unwrap().count(), 1);

    // a senha mudou depois do backup: o backup abre com a senha da época
    cofre.trocar_senha(&perfil, &SecretString::from("senha nova")).unwrap();
    let r1 = dir.path().join("restaurado1");
    backup::restaurar(&arq, &r1).unwrap();
    let c1 = Cofre::desbloquear(&r1, "Casa", &SecretString::from("senha antiga")).unwrap();
    let b1 = Base::abrir(&r1.join("dados.db"), c1.chave_banco()).unwrap();
    assert_eq!(b1.carregar_dados().unwrap(), Dados::exemplo());
    b1.verificar_integridade().unwrap();

    let r2 = dir.path().join("restaurado2");
    backup::restaurar(&arq, &r2).unwrap();
    let c2 = Cofre::recuperar_pergunta(&r2, "Casa", &resposta, &SecretString::from("outra")).unwrap();
    assert_eq!(
        Base::abrir(&r2.join("dados.db"), c2.chave_banco()).unwrap().carregar_dados().unwrap(),
        Dados::exemplo()
    );

    // nunca por cima de um perfil
    assert!(matches!(backup::restaurar(&arq, &r2), Err(backup::ErroBackup::NaoVazia)));
    // arquivo corrompido
    let ruim = dir.path().join("ruim.fcbak");
    fs::write(&ruim, b"PK\x03\x04 isto nao e um zip").unwrap();
    assert!(backup::restaurar(&ruim, &dir.path().join("r3")).is_err());
    assert!(!dir.path().join("r3").join("chaves.json").exists());
}

#[test]
fn rodizio_por_perfil() {
    let dir = tempfile::tempdir().unwrap();
    let perfil = dir.path().join("perfil");
    let destino = dir.path().join("backups");
    let (base, cofre, _) = perfil_novo(&perfil, "s");
    for i in 0..3 {
        backup::fazer(&base, cofre.chave_banco(), &perfil, &destino, "Loja da Ana", hora(8, i), 30).unwrap();
    }
    for i in 0..8 {
        backup::fazer(&base, cofre.chave_banco(), &perfil, &destino, "Casa", hora(9, i), 5).unwrap();
    }
    let casa = backup::listar(&destino, "Casa");
    assert_eq!(casa.len(), 5, "o mínimo é 5");
    assert!(casa[0].to_string_lossy().contains("2026-12-15_090300"), "ficam os 5 mais novos: {casa:?}");
    assert_eq!(backup::listar(&destino, "Loja da Ana").len(), 3, "o rodízio de um perfil não apaga os do outro");
    assert_eq!(backup::rodizio(&destino, "Casa", 1000), 0);
}

#[test]
fn rodizio_guarda_um_por_mes_e_nunca_o_de_outro_perfil() {
    let dir = tempfile::tempdir().unwrap();
    let perfil = dir.path().join("perfil");
    let destino = dir.path().join("backups");
    let (base, cofre, _) = perfil_novo(&perfil, "s");
    let em = |mes, dia| Local.with_ymd_and_hms(2026, mes, dia, 10, 0, 0).unwrap();
    let faz = |nome: &str, q| backup::fazer(&base, cofre.chave_banco(), &perfil, &destino, nome, q, 5).unwrap();
    for (mes, dia) in [(9, 1), (9, 30), (10, 5), (10, 31), (11, 2)] {
        faz("Casa", em(mes, dia));
    }
    for dia in 1..=5 {
        faz("Casa", em(12, dia));
    }
    let nomes: Vec<String> = backup::listar(&destino, "Casa")
        .iter()
        .map(|p| p.file_stem().unwrap().to_string_lossy()[20..27].into())
        .collect();
    assert_eq!(nomes, ["2026-09", "2026-10", "2026-11", "2026-12", "2026-12", "2026-12", "2026-12", "2026-12"]);
    // nomes parecidos não se misturam
    let a = faz("Ana Maria", em(12, 6));
    let b = faz("Ana.Maria", em(12, 6));
    assert_ne!(a, b);
    // um arquivo com o nome deste perfil, mas de outro por dentro, não é apagado
    let alheio = destino.join("fechou-a-conta_Casa_2026-12-01_080000.fcbak");
    fs::copy(&a, &alheio).unwrap();
    backup::rodizio(&destino, "Casa", 5);
    assert!(alheio.exists());
    // segunda cópia
    let nuvem = dir.path().join("nuvem/Fechou a Conta");
    let c = backup::copiar_para(&a, &nuvem, "Ana Maria", 5).unwrap();
    assert_eq!(backup::manifesto(&c).unwrap().perfil, "Ana Maria");
}

#[test]
fn intervalo_e_pasta_que_sumiu() {
    let agora = utc("2026-12-15T12:00:00Z");
    assert!(backup::vencido(None, agora, 6));
    assert!(!backup::vencido(Some(utc("2026-12-15T07:00:00Z")), agora, 6));
    assert!(backup::vencido(Some(utc("2026-12-15T05:00:00Z")), agora, 0), "0 = padrão de 6 h");
    let dir = tempfile::tempdir().unwrap();
    let padrao = dir.path().join("padrao");
    assert_eq!(backup::pasta_destino(Some(&dir.path().join("onedrive")), &padrao), padrao);
    assert_eq!(backup::pasta_destino(Some(dir.path()), &padrao), dir.path());
    let json = backup::exportar_json_legivel(&Dados::exemplo(), "Casa").unwrap();
    assert!(json.contains("\"versao\": 4"));
}
