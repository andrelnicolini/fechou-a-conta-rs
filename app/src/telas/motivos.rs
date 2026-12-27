//! Tela "Motivos de desconto" (`renderMotivos` e companhia do original): a lista em `cfg.motivos`, que aparece como
//! sugestão ao pagar uma conta com desconto. Sem lista salva, valem os 4 padrão.

use fc_core::entidades::Dados;
use fc_core::regras::categorizacao::sem_acento;
use serde_json::Value;
use slint::ComponentHandle;

use crate::estado::Estado;
use crate::telas::comum::gravar;
use crate::telas::contas::motivos;
use crate::{Principal, servicos};

fn existe(l: &[String], nome: &str) -> bool {
    l.iter().any(|m| sem_acento(m) == sem_acento(nome))
}

fn guardar(d: &mut Dados, l: Vec<String>) {
    d.cfg.extras.insert("motivos".into(), Value::Array(l.into_iter().map(Value::String).collect()));
}

/// `fMotivoNovo` (até 40 letras, como o `maxlength`).
pub fn adicionar(d: &mut Dados, nome: &str) -> Result<(), &'static str> {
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
pub fn renomear(d: &mut Dados, i: usize, nome: &str) -> Result<bool, &'static str> {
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

/// `i`: a posição na lista.
pub fn ao_excluir(ui: &Principal, est: &Estado, i: &str) {
    let Some(nome) = i.parse::<usize>().ok().and_then(|i| motivos(&est.borrow().dados).get(i).cloned()) else { return };
    let (fraca, est) = (ui.as_weak(), est.clone());
    super::comum::confirmar_exclusao(ui, &format!("Excluir o motivo “{nome}”?"), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let mut l = motivos(&e.dados);
        l.retain(|m| *m != nome);
        guardar(&mut e.dados, l);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "🗑️ Motivo excluído");
    });
}

pub fn voltar_padrao(ui: &Principal, est: &Estado) {
    let (fraca, est) = (ui.as_weak(), est.clone());
    servicos::confirmar(ui, "Voltar aos 4 motivos padrão? Os que você criou saem da lista.", move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.dados.cfg.extras.remove("motivos");
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "💰 Motivos padrão de volta");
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
