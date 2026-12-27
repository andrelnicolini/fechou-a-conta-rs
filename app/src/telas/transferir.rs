//! Janela "Transferir": dinheiro entre contas do banco e aplicações. Muda os dois saldos de uma vez e não conta como
//! gasto nem como entrada.

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::conciliacao::{auto_conciliar, saldo_real, transferir as entre_contas};
use slint::ComponentHandle;
use std::cell::RefCell;

use super::aplic;
use super::comum::{gravar, indice, nome_banco, opcoes, pegar};
use super::contas::ler_data;
use crate::estado::{AppEstado, Estado};
use crate::{Form, Principal, Tf, servicos};

thread_local! {
    static LUGARES: RefCell<Vec<Option<Id>>> = const { RefCell::new(Vec::new()) };
}

fn nome(d: &Dados, id: &Id) -> String {
    d.aplic.iter().find(|a| a.id == *id).map_or_else(|| nome_banco(d, Some(id)), |a| a.nome.clone())
}

fn saldo(d: &Dados, id: &Id, hoje: NaiveDate) -> Centavos {
    d.aplic
        .iter()
        .find(|a| a.id == *id)
        .map(aplic::saldo)
        .or_else(|| d.bancos.iter().find(|b| b.id == *id).map(|b| saldo_real(d, b, hoje, hoje)))
        .unwrap_or_default()
}

/// A conta do banco por onde o dinheiro passa: ela mesma ou, numa aplicação, a conta de origem dela. A aplicação que
/// ainda não tem conta e nunca foi movimentada fica ligada a `outra`.
fn conta_de(d: &mut Dados, id: &Id, outra: &Id) -> Result<Id, String> {
    let outra_conta = d.bancos.iter().any(|b| b.id == *outra);
    let Some(a) = d.aplic.iter_mut().find(|a| a.id == *id) else { return Ok(id.clone()) };
    if a.banco_id.is_none() && outra_conta && a.movs.iter().all(fc_core::entidades::Movimento::rendimento) {
        a.banco_id = Some(outra.clone());
    }
    a.banco_id.clone().ok_or_else(|| {
        format!("Diga primeiro em Cadastros › Aplicações de qual conta do banco sai o dinheiro de “{}”.", a.nome)
    })
}

/// Passa `valor` de um lugar para o outro no dia `data`. Se a aplicação é de outro banco, o dinheiro também passa de um
/// banco para o outro. Devolve o aviso com os dois saldos; com erro, nada muda.
///
/// # Errors
/// O que falta preencher, ou resgate maior que o saldo da aplicação.
pub fn transferir(
    d: &mut Dados,
    (de, para): (&Id, &Id),
    valor: &str,
    data: &str,
    hoje: NaiveDate,
    novo_id: &mut dyn FnMut() -> Id,
) -> Result<String, String> {
    if de == para {
        return Err("Escolha para onde o dinheiro vai: é o mesmo lugar de onde sai.".into());
    }
    let v = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Informe um valor maior que zero.")?;
    let dia = ler_data(data).ok_or("A data tem de ser dd/mm/aaaa.")?;
    if dia > hoje {
        return Err("A data não pode ser depois de hoje.".into());
    }
    let mut c = d.clone();
    let (conta_de_, conta_para) = (conta_de(&mut c, de, para)?, conta_de(&mut c, para, de)?);
    let mut nota = String::new();
    for (id, sinal) in [(de, -1), (para, 1)] {
        if c.aplic.iter().any(|a| a.id == *id) {
            let feito = aplic::mover(&mut c, id, valor, data, sinal, hoje)?;
            // "O saldo digitado em … já tinha esse dinheiro"
            if let Some((_, x)) = feito.split_once(". ") {
                nota = format!(" {x}");
            }
        }
    }
    let (sai, entra) = (nome(&c, de), nome(&c, para));
    if conta_de_ != conta_para {
        entre_contas(&mut c, (&conta_de_, &conta_para), (v, dia), &format!("Transferência: {sai} → {entra}"), novo_id);
    }
    // pode ser justamente a linha do banco que estava pendente
    auto_conciliar(&mut c);
    *d = c;
    Ok(format!("🔁 {v} transferidos. {sai}: {} · {entra}: {}.{nota}", saldo(d, de, hoje), saldo(d, para, hoje)))
}

/// Atualiza as duas listas, sem perder o que estava escolhido.
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (tf, d) = (ui.global::<Tf>(), &e.dados);
    let (de, para) = LUGARES.with_borrow(|l| (pegar(l, tf.get_de()), pegar(l, tf.get_para())));
    let contas = d.bancos.iter().filter(|b| b.encerrado != Some(true)).map(|b| (&b.id, "🏦"));
    let ids: Vec<(&Id, &str)> = contas.chain(d.aplic.iter().map(|a| (&a.id, "📈"))).collect();
    let textos = ids.iter().map(|(id, _)| {
        let nome = nome(d, id);
        // com os valores escondidos, só o nome
        if e.discreto { nome.into() } else { format!("{nome} · {}", saldo(d, id, e.hoje)).into() }
    });
    tf.set_lugares(opcoes(std::iter::once("Escolha…".into()).chain(textos).collect()));
    let ids: Vec<Option<Id>> = std::iter::once(None).chain(ids.into_iter().map(|(id, _)| Some(id.clone()))).collect();
    tf.set_de(indice(&ids, &de).max(0));
    tf.set_para(indice(&ids, &para).max(0));
    LUGARES.set(ids);
    if tf.get_dia().is_empty() {
        tf.set_dia(data_br(e.hoje, "%d/%m/%Y").into());
    }
}

/// Abre a janela, já com a conta de onde sai.
pub fn abrir(ui: &Principal, de: Option<&Id>, e: &AppEstado) {
    limpar(ui);
    mostrar(ui, e);
    ui.global::<Tf>().set_de(LUGARES.with_borrow(|l| indice(l, &de.cloned())).max(0));
    ui.global::<Form>().set_aberto("transferir".into());
}

pub fn limpar(ui: &Principal) {
    let tf = ui.global::<Tf>();
    tf.set_de(0);
    tf.set_para(0);
    tf.set_valor("".into());
    tf.set_dia("".into());
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Tf>().on_ok(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let tf = ui.global::<Tf>();
        let escolhidos = LUGARES.with_borrow(|l| (pegar(l, tf.get_de()), pegar(l, tf.get_para())));
        let (de, para) = match escolhidos {
            (Some(de), Some(para)) => (de, para),
            (None, _) => return servicos::erro_form(&ui, "Escolha de onde o dinheiro sai."),
            (_, None) => return servicos::erro_form(&ui, "Escolha para onde o dinheiro vai."),
        };
        let mut e = est.borrow_mut();
        let hoje = e.hoje;
        let (valor, dia) = (tf.get_valor(), tf.get_dia());
        match transferir(&mut e.dados, (&de, &para), &valor, &dia, hoje, &mut crate::acesso::novo_id) {
            Ok(aviso) => {
                servicos::fechar_form(&ui);
                limpar(&ui);
                gravar(&ui, &mut e);
                servicos::avisar(&ui, &aviso);
            }
            Err(erro) => servicos::erro_form(&ui, &erro),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    #[test]
    fn dinheiro_sai_de_um_lado_e_entra_no_outro() {
        let hoje: NaiveDate = "2026-12-20".parse().unwrap();
        let mut d = Dados {
            bancos: from_value(json!([
                { "id": "b", "nome": "Inter", "saldoInicial": 100_000, "dataSaldo": "2026-12-01" },
                { "id": "n", "nome": "Nubank", "saldoInicial": 0, "dataSaldo": "2026-12-01" }
            ]))
            .unwrap(),
            aplic: from_value(json!([
                { "id": "r", "nome": "Reserva", "bancoId": "b", "movs": [] },
                { "id": "s", "nome": "Sem conta", "movs": [] }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        let mut id = crate::acesso::novo_id;
        let i = |s: &str| Id(s.into());
        let mut passar = |d: &mut Dados, de: &str, para: &str, v: &str| {
            transferir(d, (&i(de), &i(para)), v, "10/12/2026", hoje, &mut id)
        };
        let saldos = |d: &Dados| ["b", "n", "r", "s"].map(|x| saldo(d, &Id(x.into()), hoje).0);

        // conta → aplicação da própria conta
        passar(&mut d, "b", "r", "300,00").unwrap();
        assert_eq!(saldos(&d), [70_000, 0, 30_000, 0]);
        // aplicação → conta
        passar(&mut d, "r", "b", "100,00").unwrap();
        assert_eq!(saldos(&d), [80_000, 0, 20_000, 0]);
        // aplicação de um banco → conta de outro
        passar(&mut d, "r", "n", "50,00").unwrap();
        assert_eq!(saldos(&d), [80_000, 5_000, 15_000, 0]);
        // aplicação ainda sem conta: fica ligada à conta de onde saiu o dinheiro
        passar(&mut d, "n", "s", "20,00").unwrap();
        assert_eq!((saldos(&d), d.aplic[1].banco_id.clone()), ([80_000, 3_000, 15_000, 2_000], Some(i("n"))));
        // aplicação → aplicação de outro banco
        passar(&mut d, "r", "s", "10,00").unwrap();
        assert_eq!(saldos(&d), [80_000, 3_000, 14_000, 3_000]);
        assert!(d.contas.is_empty() && d.receb.is_empty(), "não é gasto nem entrada");

        // dia 1º: o saldo digitado vira rendimento, sem os aportes e resgates e sem mexer nas contas do banco
        let (r, jan) = (i("r"), "2027-01-01".parse().unwrap());
        let dez = fc_core::data::AnoMes::new(2026, 12);
        crate::telas::saldos::mudar(&mut d, &r, (dez, jan), "saldo", "145,00", crate::acesso::novo_id).unwrap();
        assert_eq!(aplic::rendeu_em(&d.aplic[0], "2026-12-31".parse().unwrap()), Centavos(500));
        assert_eq!(["b", "n", "r"].map(|x| saldo(&d, &i(x), jan).0), [80_000, 3_000, 14_500]);

        // com erro, nada muda
        let antes = d.clone();
        assert!(passar(&mut d, "r", "b", "999,00").is_err(), "resgate maior que o saldo");
        assert!(passar(&mut d, "r", "r", "1,00").is_err() && passar(&mut d, "b", "r", "x").is_err());
        assert_eq!(d, antes);
    }
}
