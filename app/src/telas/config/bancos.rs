//! Configurações › Bancos: ordem dos bancos, cor e encerrado. A cor usa a paleta e o `Bc.cor` de Cadastros › Bancos.

use fc_core::entidades::Dados;
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{cor_hex, gravar, modelo, selo};
use crate::telas::entradas::cores;
use crate::{Amostra, Bc, CfBancos, LinhaBancoCfg, Principal, servicos};

/// Troca o banco `i` com o vizinho (`passo` = -1 sobe, 1 desce). `false` se não dá.
fn mover(d: &mut Dados, i: usize, passo: i32) -> bool {
    let j = if passo < 0 { i.checked_sub(1) } else { i.checked_add(1) };
    match j {
        Some(j) if i < d.bancos.len() && j < d.bancos.len() => {
            d.bancos.swap(i, j);
            true
        }
        _ => false,
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let c = ui.global::<CfBancos>();
    // a paleta da cor é a de Cadastros › Bancos, que só se preenche quando aquela tela abre
    ui.global::<Bc>()
        .set_cores(modelo(cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect()));
    c.set_bancos(modelo(
        d.bancos
            .iter()
            .map(|b| {
                let (fundo, letra, inicial) = selo(&b.nome, b.cor.as_deref());
                LinhaBancoCfg {
                    id: b.id.as_str().into(),
                    nome: b.nome.as_str().into(),
                    hex: b.cor.as_deref().unwrap_or("").into(),
                    selo_fundo: fundo,
                    selo_letra: letra,
                    selo: inicial.into(),
                    encerrado: b.encerrado == Some(true),
                }
            })
            .collect(),
    ));
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let c = ui.global::<CfBancos>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_mover(move |i, passo| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        if usize::try_from(i).is_ok_and(|i| mover(&mut e.dados, i, passo)) {
            gravar(&ui, &mut e);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_encerrado(move |i, sim| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(b) = usize::try_from(i).ok().and_then(|i| e.dados.bancos.get_mut(i)) else { return };
        b.encerrado = sim.then_some(true);
        gravar(&ui, &mut e);
        servicos::avisar(&ui, if sim { "🏦 Banco encerrado: some das listas" } else { "🏦 Banco ativo de novo" });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;
    use fc_core::entidades::Banco;

    #[test]
    fn ordem_dos_bancos() {
        let mut d = dados_novos();
        for n in ["A", "B"] {
            d.bancos.push(serde_json::from_value::<Banco>(serde_json::json!({"id": n, "nome": n})).unwrap());
        }
        assert!(!mover(&mut d, 0, -1), "o primeiro não sobe");
        assert!(!mover(&mut d, 1, 1), "o último não desce");
        assert!(mover(&mut d, 1, -1));
        assert_eq!(d.bancos[0].nome, "B");
    }
}
