//! Configurações › Perfis e privacidade: o perfil em uso e os outros deste computador, trocar, criar e apagar perfil
//! (painel "Perfis" do original) e "Levar as configurações" (exportar e importar só o `cfg`, no mesmo arquivo do app
//! antigo: um arquivo de lá também serve aqui).

use std::path::Path;

use fc_core::config::{CFG_LOCAL, Config};
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use serde_json::{Value, json};
use slint::ComponentHandle;

use super::mapa;
use crate::acesso::tela::{estado, voltar_ao_acesso};
use crate::acesso::{perfis, raiz};
use crate::estado::Estado;
use crate::telas::comum::gravar;
use crate::{Ac, CfPerfil, Principal, arquivos, servicos, tema};

const TIPO: &str = "minhas-contas-configuracoes";

pub fn mostrar(ui: &Principal, e: &crate::estado::AppEstado) {
    let c = ui.global::<CfPerfil>();
    let Some(s) = e.sessao.as_ref() else {
        c.set_com_sessao(false);
        c.set_info("Modo demonstração: estes dados de exemplo não são de nenhum perfil.".into());
        return;
    };
    let outros: Vec<String> = perfis(&raiz()).into_iter().filter(|p| p != s.perfil()).collect();
    let lista = if outros.is_empty() {
        "Não há outros perfis neste computador.".to_owned()
    } else {
        format!("Outros perfis neste computador: {}.", outros.join(", "))
    };
    c.set_com_sessao(true);
    c.set_info(format!("Você está no perfil “{}”. {lista}", s.perfil()).into());
}

/// Só as configurações, sem nenhum dado e sem as chaves deste aparelho (`CFG_LOCAL`, que inclui o PIN do original).
fn exportar(d: &Dados) -> String {
    let so_cfg = Dados { cfg: d.cfg.clone(), ..Dados::default() };
    let mut cfg = fc_legacy::formato::dados_para_legado(&so_cfg).remove("cfg").unwrap_or_default();
    if let Value::Object(m) = &mut cfg {
        for k in CFG_LOCAL {
            m.remove(k);
        }
    }
    let pacote = json!({ "tipo": TIPO, "versao": env!("CARGO_PKG_VERSION"), "cfg": cfg });
    serde_json::to_string_pretty(&pacote).unwrap_or_default()
}

/// `importarCfg` do original: padrão + o que veio no arquivo; as chaves deste aparelho continuam as de agora.
fn importar(atual: &Config, texto: &str) -> Result<Config, &'static str> {
    let v: Value = serde_json::from_str(texto).map_err(|_| "Arquivo inválido.")?;
    if v.get("tipo").and_then(Value::as_str) != Some(TIPO) || !v.get("cfg").is_some_and(Value::is_object) {
        return Err("Este arquivo não é de configurações do Fechou a Conta!");
    }
    let novo = fc_legacy::formato::dados_de_legado(json!({ "cfg": v["cfg"] }))
        .map_err(|_| "As configurações desse arquivo têm valores que não dá para ler.")?
        .cfg;
    let (antes, mut m) = (mapa(atual), mapa(&novo));
    for k in CFG_LOCAL {
        match antes.get(k) {
            Some(x) => m.insert(k.into(), x.clone()),
            None => m.remove(k),
        };
    }
    serde_json::from_value(Value::Object(m))
        .map_err(|_| "As configurações desse arquivo têm valores que não dá para ler.")
}

/// As configurações de outro perfil apontam para bancos e categorias que não existem neste: essas escolhas saem.
fn tirar_estranhos(d: &mut Dados) {
    let banco = |v: &Value| d.bancos.iter().any(|b| v.as_str() == Some(b.id.as_str()));
    let cat = |v: &Value| d.cats.iter().any(|c| v.as_str() == Some(c.id.as_str()));
    let x = &mut d.cfg.extras;
    if x.get("bancoPadrao").is_some_and(|v| !banco(v)) {
        x.remove("bancoPadrao");
    }
    if x.get("catPadrao").is_some_and(|v| !cat(v)) {
        x.remove("catPadrao");
    }
    if let Some(m) = x.get_mut("bancoCat").and_then(Value::as_object_mut) {
        m.retain(|c, b| cat(&Value::from(c.as_str())) && banco(b));
    }
    for f in x.get_mut("favLanc").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        if f.get("bancoId").is_some_and(|v| !banco(v)) {
            f.remove("bancoId");
        }
        if f.get("catId").is_some_and(|v| !cat(v)) {
            f.remove("catId");
        }
    }
}

fn aplicar(ui: &Principal, est: &Estado, cfg: Config) {
    let mut e = est.borrow_mut();
    e.dados.cfg = cfg;
    tirar_estranhos(&mut e.dados);
    e.mes = an::mes_de(&e.dados.cfg, e.hoje);
    gravar(ui, &mut e);
    tema::atualizar(ui, &e.dados.cfg.extras);
}

fn exportar_arquivo(ui: &Principal, est: &Estado) {
    let (json, hoje) = {
        let e = est.borrow();
        (exportar(&e.dados), e.hoje)
    };
    let nome = format!("fechou-a-conta-configuracoes-{}.json", hoje.format("%Y-%m-%d"));
    crate::telas::relatorio::salvar_como(ui, &nome, ("Configurações (JSON)", "json"), json.into_bytes(), |ui| {
        servicos::avisar(ui, "📦 Configurações exportadas");
    });
}

fn importar_arquivo(ui: &Principal, est: &Estado) {
    // só em testes (build de depuração): FC_ABRIR é o arquivo, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_ABRIR").ok()).flatten();
    if let Some(p) = teste {
        return ler_arquivo(ui, est, Path::new(&p));
    }
    let janela =
        arquivos::janela(ui, "IMPORTAR CONFIGURAÇÕES").add_filter("Configurações (JSON)", &["json"]).pick_file();
    let est = est.clone();
    arquivos::escolher(ui, janela, move |ui, f| ler_arquivo(ui, &est, f.path()));
}

fn ler_arquivo(ui: &Principal, est: &Estado, arq: &Path) {
    let lido = std::fs::read_to_string(arq).map_err(|_| "Não consegui ler esse arquivo.");
    let antes = est.borrow().dados.cfg.clone();
    match lido.and_then(|t| importar(&antes, &t)) {
        Ok(cfg) => {
            aplicar(ui, est, cfg);
            let (fraca, est) = (ui.as_weak(), est.clone());
            servicos::avisar_com(ui, "📦 Configurações importadas", "Desfazer", move || {
                if let Some(ui) = fraca.upgrade() {
                    aplicar(&ui, &est, antes);
                }
            });
        }
        Err(erro) => servicos::avisar(ui, &format!("⚠️ {erro}")),
    }
}

/// Apaga a pasta do perfil aberto, depois de um backup `.fcbak` (sem backup, não apaga).
fn apagar_perfil(ui: &Principal) {
    let est = estado();
    let mut e = est.borrow_mut();
    let Some(nome) = e.sessao.as_ref().map(|s| s.perfil().to_owned()) else { return };
    let arq = match super::dados::fazer(&mut e) {
        Ok((a, _)) => a,
        Err(erro) => {
            return servicos::avisar(ui, &format!("⚠️ Não apaguei: o backup antes de apagar falhou ({}).", erro.0));
        }
    };
    let troca = super::sync::pasta(&e);
    e.fechar();
    drop(e);
    let r = std::fs::remove_dir_all(raiz().join(&nome));
    voltar_ao_acesso(ui);
    let ac = ui.global::<Ac>();
    let pasta = arq.parent().map_or_default(|p| p.display().to_string());
    match r {
        Ok(()) => ac.set_info(
            format!("🗑️ Perfil “{nome}” apagado. A cópia ficou na pasta {pasta}: para trazê-lo de volta, use “Restaurar um backup”.")
                .into(),
        ),
        Err(erro) => ac.set_erro(format!("Não consegui apagar toda a pasta do perfil “{nome}”: {erro}.").into()),
    }
    if let Some(p) = troca {
        super::sync::oferecer_apagar(ui, &p);
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfPerfil>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_exportar(move || {
        if let Some(ui) = fraca.upgrade() {
            exportar_arquivo(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_importar(move || {
        if let Some(ui) = fraca.upgrade() {
            importar_arquivo(&ui, &est);
        }
    });
    let fraca = ui.as_weak();
    c.on_apagar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let fraca = ui.as_weak();
        servicos::confirmar(
            &ui,
            "Apagar este perfil e todos os dados dele deste computador? Antes, uma cópia (.fcbak) vai para a pasta de backups.",
            move || {
                let Some(ui) = fraca.upgrade() else { return };
                let fraca = ui.as_weak();
                servicos::confirmar(
                    &ui,
                    "Tem certeza? O perfil some da lista; só volta com “Restaurar um backup” e a senha de hoje.",
                    move || fraca.upgrade().iter().for_each(apagar_perfil),
                );
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levar_as_configuracoes_sem_dados_nem_chaves_do_aparelho() {
        let mut d = crate::acesso::dados_demo(chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
        assert!(super::super::definir(&mut d, "tema", "roxo".into()));
        assert!(super::super::definir(&mut d, "orcTotal", Value::from(250_000)));
        d.cfg.extras.insert("pastaBackup".into(), "D:/meus-backups".into());
        let arq = exportar(&d);
        let v: Value = serde_json::from_str(&arq).unwrap();
        assert_eq!(v["tipo"], TIPO);
        assert!(v.get("contas").is_none() && v["cfg"].get("pastaBackup").is_none());
        assert_eq!(v["cfg"]["orcTotal"], 2500, "dinheiro em reais, como no app antigo");

        // outro aparelho: tema e orçamento vêm do arquivo; a pasta de backup continua a dele
        let mut outro = Config::default();
        outro.extras.insert("pastaBackup".into(), "E:/outra".into());
        let novo = importar(&outro, &arq).unwrap();
        assert_eq!(mapa(&novo)["tema"], "roxo");
        assert_eq!(mapa(&novo)["orcTotal"], 250_000);
        assert_eq!(novo.extras.get("pastaBackup"), Some(&Value::from("E:/outra")));

        assert!(importar(&outro, "{}").is_err());
        assert!(importar(&outro, "não é json").is_err());
    }
}
