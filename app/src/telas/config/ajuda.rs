//! Configurações › App e ajuda: "🧭 Ajuda" — o tour guiado (`iniciarTour`), as novidades da versão
//! (`mostrarNovidades`, também sozinhas ao entrar numa versão nova) e "Mostrar de novo os avisos dispensados".
//! Procurar versão nova e abrir com o Windows são do passo 14.

use std::rc::Rc;

use fc_import::versao::Instalador;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::gravar;
use crate::{CfAjuda, Principal, servicos};

pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

/// `NOVIDADES` desta versão.
const NOVIDADES: [&str; 12] = [
    "✨ Logo novo e tela de entrada nova, sempre com o mesmo visual. O seu tema aparece depois que você entra.",
    "🔁 Transferir de uma conta sua para outra não conta mais como entrada no mês. Se já aconteceu, o Dashboard mostra e pergunta se pode corrigir.",
    "📈 A mesma aplicação não fica mais lançada duas vezes: o app avisa e deixa só uma.",
    "📅 Comissões com data de validação e data de recebimento.",
    "📖 Livros (Amazon, Google Play e UICLAP) e programas de recompensa já vêm nas fontes de entrada. Prêmio que não cai no banco: deixe a conta em “nenhuma”.",
    "🤝 Comissões ficam só na tela delas. Quando o dinheiro cai na conta, aparece no extrato como saque de comissões, sem contar duas vezes.",
    "📋 Bancos, categorias, cadastros e menus de escolha em ordem alfabética.",
    "🎨 20 temas prontos e um quadro de ícones para categorias, fontes, aplicações e a foto do perfil.",
    "⬇️ Atualizar com um clique: quando sair uma versão nova, o app baixa, confere, faz um backup, instala e abre de novo.",
    "↩️ Importou o arquivo errado? Em Extratos, “Desfazer a última importação” tira tudo o que ela trouxe.",
    "📅 O formato da data escolhido em Configurações vale em todas as telas e nos PDFs.",
    "🧾 Ao colar um boleto, o app confere os números e avisa se algum estiver errado.",
];

/// `TOUR`, sem destacar a parte da tela: um quadro por passo, começando no Dashboard.
const TOUR: [(&str, &str); 7] = [
    ("Menu ao lado", "As telas da aba escolhida na barra de cima. Clique numa tela para abrir."),
    (
        "Barra de cima",
        "Cada ícone é uma aba: passe o mouse para ver o nome. O mês (◀ ▶ ou Alt + ← / →) e a busca também ficam aqui.",
    ),
    ("Avisos e pendências", "No Dashboard, o que precisa de atenção hoje: contas vencendo, orçamento, saldo baixo."),
    ("Indicadores do mês", "Entradas, saídas, sobra e renda comprometida, comparados com o mês anterior."),
    ("Lançar", "Os botões de raio do Dashboard lançam um favorito com 1 clique (crie em Configurações › Lançamentos)."),
    ("Blocos do Dashboard", "Escolha e ordene os quadros do Dashboard no botão de blocos."),
    (
        "Busca e Configurações",
        "Ctrl + K procura em tudo. As Configurações ficam na engrenagem da barra de cima; este tour fica em Configurações › App e ajuda.",
    ),
];

fn tour_passo(ui: &Principal, estado: &Estado, i: usize) {
    let Some((tit, txt)) = TOUR.get(i) else {
        let mut e = estado.borrow_mut();
        e.dados.cfg.extras.insert("tourFeito".into(), true.into());
        gravar(ui, &mut e);
        servicos::avisar(ui, "🧭 Tour concluído");
        return;
    };
    let texto = format!("{} de {}\n\n{tit}\n{txt}", i + 1, TOUR.len());
    let proximo = if i + 1 < TOUR.len() { "Próximo" } else { "Concluir" };
    let (fraca, est) = (ui.as_weak(), Rc::clone(estado));
    let (fraca2, est2) = (ui.as_weak(), Rc::clone(estado));
    servicos::escolher(
        ui,
        &texto,
        (proximo, move || {
            if let Some(ui) = fraca.upgrade() {
                tour_passo(&ui, &est, i + 1);
            }
        }),
        // "Sair" também conta como feito, como no original
        ("Sair", move || {
            if let Some(ui) = fraca2.upgrade() {
                tour_passo(&ui, &est2, TOUR.len());
            }
        }),
    );
}

fn tour(ui: &Principal, estado: &Estado) {
    ui.invoke_ir_para("painel".into(), "".into());
    tour_passo(ui, estado, 0);
}

fn novidades(ui: &Principal, estado: &Estado) {
    let lista: Vec<String> = NOVIDADES.iter().map(|n| format!("• {n}")).collect();
    let texto = format!("✨ Novidades da versão {VERSAO}\n\n{}", lista.join("\n\n"));
    let (fraca, est) = (ui.as_weak(), Rc::clone(estado));
    servicos::escolher(
        ui,
        &texto,
        ("▶️ Fazer o tour", move || {
            if let Some(ui) = fraca.upgrade() {
                tour(&ui, &est);
            }
        }),
        ("Fechar", || {}),
    );
}

/// As novidades sozinhas ao entrar numa versão nova (só com lançamentos, fora dos dados de exemplo e se a
/// opção "novidades" está ligada). Marca a versão como vista de qualquer jeito.
fn mostrar_ao_entrar(e: &mut AppEstado) -> Option<bool> {
    if e.demo || e.dados.cfg.extras.get("versaoVista").and_then(Value::as_str) == Some(VERSAO) {
        return None;
    }
    let ligada = e.dados.cfg.extras.get("novidades").and_then(Value::as_bool).unwrap_or(true);
    let tem = !e.dados.contas.is_empty() || !e.dados.receb.is_empty();
    e.dados.cfg.extras.insert("versaoVista".into(), VERSAO.into());
    Some(ligada && tem)
}

/// Ao entrar no app (depois de abrir o perfil).
pub fn ao_entrar(ui: &Principal, estado: &Estado) {
    // a sincronização pode ter aberto uma pergunta: as novidades ficam para a próxima entrada
    if ui.get_confirmar_visivel() {
        return;
    }
    let mostrar = {
        let mut e = estado.borrow_mut();
        let m = mostrar_ao_entrar(&mut e);
        if m.is_some() {
            gravar(ui, &mut e);
        }
        m == Some(true)
    };
    if mostrar {
        novidades(ui, estado);
    }
}

pub fn mostrar(ui: &Principal, _e: &AppEstado) {
    let c = ui.global::<CfAjuda>();
    c.set_versao(texto_versao().into());
    c.set_com_windows(crate::sistema::com_windows());
}

thread_local! {
    /// A versão nova achada no GitHub (para "Versão instalada: X · nova: Y").
    static NOVA: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn texto_versao() -> String {
    NOVA.with(|n| match &*n.borrow() {
        Some(v) => format!("Versão instalada: {VERSAO} · nova: {v}"),
        None => format!("Versão instalada: {VERSAO}"),
    })
}

/// `checarAtualizacao`: uma vez por dia ao entrar (com "Avisar quando houver versão nova" ligado) ou pelo botão.
pub fn checar_versao(ui: &Principal, e: &AppEstado, manual: bool) {
    let hoje = e.hoje.format("%Y-%m-%d").to_string();
    let ligado = e.dados.cfg.extras.get("checarAtualizacao").and_then(Value::as_bool).unwrap_or(true);
    let visto = e.dados.cfg.extras.get("atualizacaoVista").and_then(Value::as_str) == Some(hoje.as_str());
    if !manual && (e.demo || !ligado || visto) {
        return;
    }
    let fraca = ui.as_weak();
    crate::trabalho::em_segundo_plano(fc_import::versao::ultima, move |r| {
        let Some(ui) = fraca.upgrade() else { return };
        if r.is_ok() {
            let est = crate::acesso::tela::estado();
            let mut e = est.borrow_mut();
            if e.sessao.is_some() {
                e.dados.cfg.extras.insert("atualizacaoVista".into(), hoje.into());
                servicos::salvou(&ui, e.salvar().err().as_ref());
            }
        }
        match r {
            Ok(Some(p)) if fc_import::versao::maior(&p.versao, VERSAO) => {
                NOVA.with(|n| *n.borrow_mut() = Some(p.versao.clone()));
                // o endereço vem da internet: só abre a página deste projeto
                let pagina = if p.pagina.starts_with("https://github.com/andrelnicolini/") {
                    p.pagina
                } else {
                    "https://github.com/andrelnicolini/fechou-a-conta-rs/releases".into()
                };
                let texto = format!("✨ Versão {} disponível (você tem a {VERSAO})", p.versao);
                // na compilação de testes não: instalaria a versão publicada no computador de quem programa
                if let Some(i) = p.instalador.filter(|_| cfg!(not(debug_assertions))) {
                    let fraca = ui.as_weak();
                    servicos::avisar_com(&ui, &texto, "Atualizar", move || {
                        if let Some(ui) = fraca.upgrade() {
                            perguntar_atualizar(&ui, &p.versao, pagina, i);
                        }
                    });
                } else {
                    servicos::avisar_com(&ui, &texto, "Ver", move || drop(open::that_detached(&pagina)));
                }
            }
            Ok(_) if manual => servicos::avisar(&ui, &format!("✅ Você já tem a versão mais nova ({VERSAO})")),
            Err(_) if manual => servicos::avisar(&ui, "Não consegui consultar o GitHub agora. Confira a internet."),
            _ => {}
        }
        ui.global::<CfAjuda>().set_versao(texto_versao().into());
    });
}

/// Pergunta, baixa, confere, faz um backup, fecha o app e abre o instalador, que o abre de novo no fim.
fn perguntar_atualizar(ui: &Principal, versao: &str, pagina: String, i: Instalador) {
    let texto = format!(
        "Instalar a versão {versao} agora?\n\nO app baixa {} MB do GitHub, confere se o arquivo é o publicado, faz um backup, fecha, instala e abre de novo. Os seus dados continuam.",
        i.tamanho / 1_000_000 + 1
    );
    let fraca = ui.as_weak();
    servicos::confirmar(ui, &texto, move || {
        let Some(ui) = fraca.upgrade() else { return };
        servicos::avisar(&ui, "⬇️ Baixando a versão nova. Pode continuar usando o app.");
        let msi = std::env::temp_dir().join("FechouAConta-atualizar.msi");
        let destino = msi.clone();
        crate::trabalho::em_segundo_plano(
            move || fc_import::versao::baixar(&i, &destino),
            move |r| {
                let Some(ui) = fraca.upgrade() else { return };
                let est = crate::acesso::tela::estado();
                // quem saiu do perfil enquanto baixava não tem mais nada aberto para guardar
                let r = r.and_then(|()| {
                    let mut e = est.borrow_mut();
                    if e.sessao.is_some() { super::dados::fazer(&mut e).map(drop).map_err(|e| e.0) } else { Ok(()) }
                });
                if let Err(erro) = r.and_then(|()| crate::sistema::instalar(&msi)) {
                    let texto = format!("⚠️ Não atualizei: {}.", erro.trim_end_matches('.'));
                    return servicos::avisar_com(&ui, &texto, "Ver", move || drop(open::that_detached(&pagina)));
                }
                let _ = slint::quit_event_loop();
            },
        );
    });
    servicos::rotulo_sim(ui, "Baixar e instalar");
}

/// `iniciarMin` ligada?
pub fn iniciar_min(e: &AppEstado) -> bool {
    e.dados.cfg.extras.get("iniciarMin").and_then(Value::as_bool).unwrap_or(false)
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfAjuda>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_procurar_versao(move || {
        if let Some(ui) = fraca.upgrade() {
            checar_versao(&ui, &est.borrow(), true);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_mudar_com_windows(move |ligar| {
        let Some(ui) = fraca.upgrade() else { return };
        let r = crate::sistema::abrir_com_windows(ligar, iniciar_min(&est.borrow()));
        ui.global::<CfAjuda>().set_com_windows(crate::sistema::com_windows());
        match r {
            Ok(()) if ligar => servicos::avisar(&ui, "🚀 O app vai abrir quando o computador ligar"),
            Ok(()) => servicos::avisar(&ui, "O app não abre mais sozinho"),
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ O Windows não deixou: {erro}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_tour(move || {
        if let Some(ui) = fraca.upgrade() {
            tour(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_novidades(move || {
        if let Some(ui) = fraca.upgrade() {
            novidades(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_reiniciar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        for k in ["resumoSemana", "versaoVista", "tourFeito"] {
            e.dados.cfg.extras.remove(k);
        }
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "🔄 O resumo da semana, as novidades e o tour voltam a aparecer");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn novidades_so_uma_vez_e_so_com_lancamentos() {
        let hoje = chrono::NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let mut e = AppEstado::novo(crate::acesso::dados_novos(), hoje);
        assert_eq!(mostrar_ao_entrar(&mut e), Some(false), "sem lançamentos: só marca como vista");
        assert_eq!(mostrar_ao_entrar(&mut e), None, "já vista");
        e.dados.cfg.extras.remove("versaoVista");
        e.dados.contas.push(fc_core::entidades::Conta::nova(
            fc_core::id::Id("c".into()),
            "Luz".into(),
            fc_core::dinheiro::Centavos(100),
            hoje,
        ));
        assert_eq!(mostrar_ao_entrar(&mut e), Some(true));
        e.dados.cfg.extras.insert("versaoVista".into(), "0.0.1".into());
        e.dados.cfg.extras.insert("novidades".into(), false.into());
        assert_eq!(mostrar_ao_entrar(&mut e), Some(false), "opção desligada");
    }
}
