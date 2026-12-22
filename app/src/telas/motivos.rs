//! Tela "Motivos de desconto" (`renderMotivos` e companhia do original): a lista em `cfg.motivos`, que aparece como
//! sugestão ao pagar uma conta com desconto. Sem lista salva, valem os 4 padrão.

use std::cell::Cell;

use fc_core::entidades::Dados;
use fc_core::regras::categorizacao::sem_acento;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::telas::contas::motivos;
use crate::{LinhaMotivo, Mt, Principal, servicos};

thread_local! {
    /// Muda a cada ação desta tela, para os campos voltarem ao nome salvo (troca recusada, linha que mudou de
    /// lugar). Um redesenho vindo de fora (sincronização) não mexe no que está sendo digitado.
    static VERSAO: Cell<i32> = const { Cell::new(0) };
}

fn refazer_campos() {
    VERSAO.with(|v| v.set(v.get().wrapping_add(1)));
}

fn existe(l: &[String], nome: &str) -> bool {
    l.iter().any(|m| sem_acento(m) == sem_acento(nome))
}

fn guardar(d: &mut Dados, l: Vec<String>) {
    d.cfg.extras.insert("motivos".into(), Value::Array(l.into_iter().map(Value::String).collect()));
}

/// `fMotivoNovo` (até 40 letras, como o `maxlength`).
fn adicionar(d: &mut Dados, nome: &str) -> Result<(), &'static str> {
    let nome: String = nome.trim().chars().take(40).collect();
    let mut l = motivos(d);
    if nome.is_empty() {
        return Err("Escreva o nome do motivo.");
    }
    if existe(&l, &nome) {
        return Err("Esse motivo já existe.");
    }
    l.push(nome);
    guardar(d, l);
    Ok(())
}

/// `Ok(false)`: nada mudou (vazio ou igual).
fn renomear(d: &mut Dados, i: usize, nome: &str) -> Result<bool, &'static str> {
    let nome: String = nome.trim().chars().take(40).collect();
    let mut l = motivos(d);
    let Some(antigo) = l.get(i).cloned() else { return Ok(false) };
    if nome.is_empty() || nome == antigo {
        return Ok(false);
    }
    if l.iter().enumerate().any(|(j, m)| j != i && sem_acento(m) == sem_acento(&nome)) {
        return Err("Esse motivo já existe.");
    }
    l[i] = nome;
    guardar(d, l);
    Ok(true)
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let lista = motivos(d)
        .into_iter()
        .map(|m| {
            let n = d.contas.iter().filter(|c| c.motivo_desc.as_deref() == Some(m.as_str())).count();
            LinhaMotivo { contas: i32::try_from(n).unwrap_or(i32::MAX), nome: m.into() }
        })
        .collect();
    let mt = ui.global::<Mt>();
    mt.set_lista(modelo(lista));
    mt.set_versao(VERSAO.with(Cell::get));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let mt = ui.global::<Mt>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    mt.on_adicionar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let nome = ui.global::<Mt>().get_novo();
        let mut e = est.borrow_mut();
        match adicionar(&mut e.dados, &nome) {
            Ok(()) => {
                ui.global::<Mt>().set_novo("".into());
                refazer_campos();
                refazer_campos();
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "💰 Motivo adicionado");
            }
            Err(aviso) => servicos::avisar(&ui, &format!("⚠️ {aviso}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    mt.on_renomear(move |i, nome| {
        let Some(ui) = fraca.upgrade() else { return };
        let Ok(i) = usize::try_from(i) else { return };
        let mut e = est.borrow_mut();
        match renomear(&mut e.dados, i, &nome) {
            Ok(true) => {
                refazer_campos();
                refazer_campos();
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "💰 Motivo renomeado");
            }
            Ok(false) => {
                refazer_campos();
                mostrar(&ui, &e);
            }
            Err(aviso) => {
                refazer_campos();
                mostrar(&ui, &e);
                servicos::avisar(&ui, &format!("⚠️ {aviso}"));
            }
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    mt.on_excluir(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        let Ok(i) = usize::try_from(i) else { return };
        let l = motivos(&est.borrow().dados);
        let Some(nome) = l.get(i).cloned() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, &format!("Excluir o motivo “{nome}”?"), move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            let mut l = motivos(&e.dados);
            l.retain(|m| *m != nome);
            guardar(&mut e.dados, l);
            refazer_campos();
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "🗑️ Motivo excluído");
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    mt.on_padrao(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, "Voltar aos 4 motivos padrão? Os que você criou saem da lista.", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.cfg.extras.remove("motivos");
            refazer_campos();
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "💰 Motivos padrão de volta");
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adicionar_renomear_e_repetidos() {
        let mut d = crate::acesso::dados_novos();
        assert_eq!(motivos(&d).len(), 4, "sem lista salva valem os padrão");
        assert_eq!(adicionar(&mut d, "  cashback "), Ok(()));
        assert_eq!(motivos(&d).last().map(String::as_str), Some("cashback"));
        assert_eq!(adicionar(&mut d, "NEGOCIACAO"), Err("Esse motivo já existe."), "sem acento e sem caixa");
        assert_eq!(adicionar(&mut d, " "), Err("Escreva o nome do motivo."));
        assert_eq!(renomear(&mut d, 4, "Cashback"), Ok(true));
        assert_eq!(renomear(&mut d, 4, "Cashback"), Ok(false));
        assert_eq!(renomear(&mut d, 4, "cupom / PROMOÇÃO"), Err("Esse motivo já existe."));
        assert_eq!(renomear(&mut d, 0, ""), Ok(false));
        assert_eq!(motivos(&d)[4], "Cashback");
    }
}
