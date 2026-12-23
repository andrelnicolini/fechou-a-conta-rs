//! Configurações › Bancos e cartões: ordem dos bancos, cor, encerrado; de qual banco sai a fatura de cada
//! cartão e o limite (para o aviso de limite). A cor usa a paleta e o `Bc.cor` de Cadastros › Bancos.

use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises as an;
use fc_core::regras::cartao::limite_usado;
use slint::{ComponentHandle, SharedString};

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{cor_hex, gravar, imagem, indice, logo_banco, modelo, opcoes, selo};
use crate::telas::entradas::cores;
use crate::{Amostra, Bc, CfBancos, LinhaBancoCfg, LinhaCartaoCfg, Principal, servicos};

/// Os bancos ativos na ordem do combo de cada cartão (o 0 é "— nenhum —").
fn ativos(d: &Dados) -> Vec<Option<Id>> {
    std::iter::once(None).chain(an::bancos_ativos(d).map(|b| Some(b.id.clone()))).collect()
}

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

/// Limite digitado: vazio tira o limite; `Err` se não for um valor.
fn ler_limite(texto: &str) -> Result<Option<Centavos>, ()> {
    if texto.trim().is_empty() {
        return Ok(None);
    }
    Centavos::ler(texto).filter(|v| v.0 > 0).map(Some).ok_or(())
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
                let (fundo, letra, sigla) = selo(&b.nome, b.cor.as_deref());
                LinhaBancoCfg {
                    id: b.id.as_str().into(),
                    nome: b.nome.as_str().into(),
                    hex: b.cor.as_deref().unwrap_or("").into(),
                    selo_fundo: fundo,
                    selo_letra: letra,
                    selo: sigla.into(),
                    logo: imagem(logo_banco(&b.nome)),
                    encerrado: b.encerrado == Some(true),
                }
            })
            .collect(),
    ));
    let ids = ativos(d);
    c.set_opcoes(opcoes(
        std::iter::once(SharedString::from("— nenhum —"))
            .chain(an::bancos_ativos(d).map(|b| b.nome.as_str().into()))
            .collect(),
    ));
    c.set_cartoes(modelo(
        d.cartoes
            .iter()
            .map(|k| LinhaCartaoCfg {
                nome: format!("💳 {}", k.nome).into(),
                banco: indice(&ids, &k.banco_id).max(0),
                limite: k.limite.map_or_default(Centavos::numero).into(),
                usado: limite_usado(d, k).to_string().into(),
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
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_cartao_banco(move |i, b| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let banco = usize::try_from(b).ok().and_then(|b| ativos(&e.dados).into_iter().nth(b)).flatten();
        let Some(k) = usize::try_from(i).ok().and_then(|i| e.dados.cartoes.get_mut(i)) else { return };
        k.banco_id = banco;
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "✅ Salvo");
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    c.on_cartao_limite(move |i, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(k) = usize::try_from(i).ok().and_then(|i| e.dados.cartoes.get_mut(i)) else { return };
        match ler_limite(&texto) {
            Ok(lim) if lim == k.limite => {}
            Ok(lim) => {
                k.limite = lim;
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "✅ Salvo");
            }
            Err(()) => servicos::avisar(&ui, "⚠️ Limite inválido. Deixe vazio para sem limite."),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acesso::dados_novos;
    use fc_core::entidades::Banco;

    #[test]
    fn ordem_dos_bancos_e_limite() {
        let mut d = dados_novos();
        for n in ["A", "B"] {
            d.bancos.push(serde_json::from_value::<Banco>(serde_json::json!({"id": n, "nome": n})).unwrap());
        }
        assert!(!mover(&mut d, 0, -1), "o primeiro não sobe");
        assert!(!mover(&mut d, 1, 1), "o último não desce");
        assert!(mover(&mut d, 1, -1));
        assert_eq!(d.bancos[0].nome, "B");
        assert_eq!(ler_limite(""), Ok(None));
        assert_eq!(ler_limite("1.500,00"), Ok(Some(Centavos(150_000))));
        assert_eq!(ler_limite("abc"), Err(()));
    }
}
