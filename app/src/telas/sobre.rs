//! Tela "Sobre, ajuda e desenvolvedor" (`sobreApp` do original): versão, onde ficam os dados, backups e créditos.

use fc_core::entidades::Dados;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::modelo;
use crate::{InfoPar, Principal, Sb};

fn par(a: &str, b: impl Into<String>) -> InfoPar {
    InfoPar { a: a.into(), b: b.into().into() }
}

fn ultimo_backup(d: &Dados) -> String {
    d.cfg
        .extras
        .get("ultimoBackup")
        .and_then(|u| u.get("quando"))
        .and_then(Value::as_str)
        .and_then(|q| chrono::DateTime::parse_from_rfc3339(q).ok())
        .map_or_else(|| "nenhum ainda".into(), |q| q.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string())
}

fn pasta_backups(d: &Dados) -> String {
    let cfg = |k: &str| d.cfg.extras.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    cfg("pastaBackup")
        .or_else(|| {
            d.cfg.extras.get("ultimoBackup").and_then(|u| u.get("pasta")).and_then(Value::as_str).map(str::to_owned)
        })
        .unwrap_or_else(|| crate::acesso::pasta_backups_padrao().display().to_string())
}

fn linhas_app(e: &AppEstado) -> Vec<InfoPar> {
    let d = &e.dados;
    let docs = d.contas.iter().filter(|c| crate::telas::notas::eh_doc(c)).count();
    let demo = e.sessao.is_none();
    vec![
        par("Versão", crate::telas::config::ajuda::VERSAO),
        par(
            "Onde ficam os dados",
            if demo {
                "Dados de exemplo: só na memória, somem ao sair.".into()
            } else {
                crate::acesso::raiz().display().to_string()
            },
        ),
        par("Pasta de backups", if demo { "—".into() } else { pasta_backups(d) }),
        par("Último backup", if demo { "—".into() } else { ultimo_backup(d) }),
        par("Lançamentos", format!("{} contas · {} entradas · {docs} documentos", d.contas.len(), d.receb.len())),
    ]
}

fn linhas_dev() -> Vec<InfoPar> {
    vec![
        par("Desenvolvido por", "André Luiz Nicolini"),
        par("Código", "github.com/andrelnicolini/fechou-a-conta-rs"),
        par("Plano da versão em Rust", "Carlos Guilherme Klein (issue nº 1 do app original)"),
        par(
            "Feito com",
            "Rust · Slint (interface) · SQLCipher (dados cifrados) · Typst (PDF) · ícones Lucide · Google Fonts",
        ),
        par("Licença", "Todos os direitos reservados. Os componentes de terceiros seguem as próprias licenças."),
    ]
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let sb = ui.global::<Sb>();
    sb.set_app(modelo(linhas_app(e)));
    sb.set_dev(modelo(linhas_dev()));
}

pub fn ligar(_ui: &Principal, _estado: &Estado) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sobre_conta_lancamentos_e_mostra_backup() {
        let mut e = AppEstado::novo(
            crate::acesso::dados_demo(chrono::Local::now().date_naive()),
            chrono::Local::now().date_naive(),
        );
        let l = linhas_app(&e);
        assert!(l[1].b.contains("exemplo"), "a demonstração não mostra pasta");
        assert!(l[4].b.ends_with("documentos"));
        e.dados
            .cfg
            .extras
            .insert("ultimoBackup".into(), serde_json::json!({"quando": "2026-12-20T13:05:00.000Z", "pasta": "C:/bk"}));
        assert_ne!(ultimo_backup(&e.dados), "nenhum ainda");
        assert_eq!(pasta_backups(&e.dados), "C:/bk");
    }
}
