//! Pagar, receber e desfazer. No original, pagar menos que o valor da conta era sempre desconto e o banco podia ficar
//! vazio; aqui a pessoa diz se foi desconto ou se ainda falta pagar, e de onde saiu o dinheiro.

use chrono::NaiveDate;
use serde_json::Value;

use crate::dinheiro::Centavos;
use crate::entidades::{Conta, Dados, Extras, Recebimento};
use crate::id::Id;
use crate::regras::conciliacao::soltar;

/// De onde saiu, ou aonde entrou, o dinheiro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lugar {
    Banco(Id),
    /// Em dinheiro vivo: o saldo de nenhuma conta muda.
    Dinheiro,
}

/// O que é a diferença de quem pagou menos que o valor da conta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Diferenca {
    /// Com o motivo.
    Desconto(String),
    FaltaPagar,
}

/// Guarda de onde saiu, ou aonde entrou, o dinheiro de um lançamento.
pub fn guardar_lugar(banco: &mut Option<Id>, extras: &mut Extras, lugar: &Lugar) {
    extras.remove("dinheiro");
    *banco = match lugar {
        Lugar::Banco(id) => Some(id.clone()),
        Lugar::Dinheiro => {
            extras.insert("dinheiro".into(), Value::Bool(true));
            None
        }
    };
}

/// De onde saiu, ou aonde entrou, o dinheiro de um lançamento. `None` = ninguém disse.
#[must_use]
pub fn lugar(banco: Option<&Id>, extras: &Extras) -> Option<Lugar> {
    match banco {
        Some(b) => Some(Lugar::Banco(b.clone())),
        // quem escolheu um banco depois não conta mais como dinheiro vivo
        None => (extras.get("dinheiro") == Some(&Value::Bool(true))).then_some(Lugar::Dinheiro),
    }
}

/// Paga uma conta em aberto. Pagou menos: ou é desconto, ou o que falta vira outra conta em aberto. Pagou mais: juros.
/// Nos dois casos de valor diferente o original fica guardado, para `desfazer`. `false` se não há o que pagar.
pub fn pagar(
    d: &mut Dados,
    id: &Id,
    (valor, em): (Centavos, NaiveDate),
    lugar: &Lugar,
    dif: Diferenca,
    novo_id: impl FnOnce() -> Id,
) -> bool {
    let Some(c) = d.contas.iter_mut().find(|c| c.id == *id && !c.paga) else { return false };
    c.paga = true;
    c.paga_em = Some(em);
    guardar_lugar(&mut c.banco_id, &mut c.extras, lugar);
    let falta = c.valor - valor;
    match dif {
        Diferenca::FaltaPagar if falta > Centavos::ZERO => {
            let mut resto = Conta::nova(novo_id(), format!("{} · resto", c.desc), falta, c.venc);
            resto.cat_id.clone_from(&c.cat_id);
            // o que falta de uma parcela continua na dívida dela
            if let Some(m) = c.extras.get("divida") {
                resto.extras.insert("divida".into(), m.clone());
            }
            resto.banco_id.clone_from(&c.banco_id);
            // o desconto combinado antes de pagar vai junto com o que falta
            resto.valor_original = c.valor_original.take().map(|o| o - valor);
            resto.motivo_desc = c.motivo_desc.take();
            c.extras.insert("resto".into(), resto.id.as_str().into());
            c.valor = valor;
            d.contas.push(resto);
        }
        dif => {
            let original = c.valor_original.unwrap_or(c.valor);
            c.valor = valor;
            c.valor_original = (original != valor).then_some(original);
            match dif {
                Diferenca::Desconto(motivo) if falta > Centavos::ZERO => c.motivo_desc = Some(motivo),
                _ if valor >= original => c.motivo_desc = None,
                _ => {}
            }
        }
    }
    true
}

/// Paga cada uma das em aberto pelo valor dela; as que não têm banco saem de `lugar`. Devolve quantas e a soma.
pub fn pagar_varias(d: &mut Dados, ids: &[Id], em: NaiveDate, lugar: &Lugar) -> (usize, Centavos) {
    let (mut n, mut soma) = (0, Centavos::ZERO);
    for c in d.contas.iter_mut().filter(|c| !c.paga && ids.contains(&c.id)) {
        c.paga = true;
        c.paga_em = Some(em);
        if c.banco_id.is_none() {
            guardar_lugar(&mut c.banco_id, &mut c.extras, lugar);
        }
        n += 1;
        soma += c.valor;
    }
    (n, soma)
}

/// `desfazerPagamento`: volta a ficar em aberto com o valor de antes. O resto que ainda está em aberto volta para dentro
/// dela, e a linha do extrato ligada fica solta. `false` se não estava paga.
pub fn desfazer(d: &mut Dados, id: &Id) -> bool {
    let Some(c) = d.contas.iter_mut().find(|c| c.id == *id && c.paga) else { return false };
    c.paga = false;
    c.paga_em = None;
    c.motivo_desc = None;
    c.extras.remove("dinheiro");
    if let Some(o) = c.valor_original.take() {
        c.valor = o;
    }
    let resto = c.extras.remove("resto");
    // com nota, arquivo ou observação posta depois, o resto continua sendo uma conta à parte: nada se perde
    let intacto = |x: &Conta| !x.paga && x.nota.is_none() && x.anexos.is_none() && x.obs.is_none();
    let resto = resto.as_ref().and_then(Value::as_str);
    if let Some(pos) = d.contas.iter().position(|x| Some(x.id.as_str()) == resto && intacto(x)) {
        let r = d.contas.remove(pos);
        if let Some(c) = d.contas.iter_mut().find(|c| c.id == *id) {
            c.valor += r.valor_original.unwrap_or(r.valor);
        }
    }
    soltar(d, id);
    true
}

/// Marca uma entrada como recebida nesse dia. `false` se já estava.
pub fn receber(d: &mut Dados, id: &Id, em: NaiveDate, lugar: &Lugar) -> bool {
    let Some(r) = d.receb.iter_mut().find(|r| r.id == *id && !r.recebido) else { return false };
    r.marcar(Some(em));
    guardar_lugar(&mut r.banco_id, &mut r.extras, lugar);
    true
}

/// A entrada volta a ser a receber, e a linha do extrato ligada fica solta. `false` se não estava recebida.
pub fn desfazer_receb(d: &mut Dados, id: &Id) -> bool {
    let Some(r) = d.receb.iter_mut().find(|r: &&mut Recebimento| r.id == *id && r.recebido) else { return false };
    r.marcar(None);
    r.extras.remove("dinheiro");
    soltar(d, id);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regras::lancamentos::economia;

    fn id(s: &str) -> Id {
        Id(s.into())
    }

    fn dia() -> NaiveDate {
        "2026-12-12".parse().unwrap()
    }

    fn dados() -> Dados {
        let c = Conta::nova(id("c"), "Fatura".into(), Centavos(200_000), "2026-12-10".parse().unwrap());
        Dados { contas: vec![c], ..Dados::default() }
    }

    fn nubank() -> Lugar {
        Lugar::Banco(id("b"))
    }

    fn paga(d: &mut Dados, valor: i64, dif: Diferenca) {
        assert!(pagar(d, &id("c"), (Centavos(valor), dia()), &nubank(), dif, || id("r")));
    }

    #[test]
    fn falta_pagar_vira_conta_em_aberto_e_desfazer_junta() {
        let mut d = dados();
        paga(&mut d, 50_000, Diferenca::FaltaPagar);
        let (c, r) = (&d.contas[0], &d.contas[1]);
        assert_eq!(
            (c.paga, c.valor, economia(c), c.banco_id.clone()),
            (true, Centavos(50_000), Centavos(0), Some(id("b")))
        );
        assert_eq!((r.paga, r.valor, r.desc.as_str(), r.venc), (false, Centavos(150_000), "Fatura · resto", c.venc));
        assert!(desfazer(&mut d, &id("c")));
        assert_eq!((d.contas.len(), d.contas[0].valor, d.contas[0].paga), (1, Centavos(200_000), false));
        assert!(!desfazer(&mut d, &id("c")), "já está em aberto");
        // o resto já pago não é desfeito junto: a soma continua a mesma
        paga(&mut d, 50_000, Diferenca::FaltaPagar);
        d.contas[1].paga = true;
        desfazer(&mut d, &id("c"));
        assert_eq!(d.contas.iter().map(|c| c.valor.0).collect::<Vec<_>>(), [50_000, 150_000]);
    }

    #[test]
    fn desconto_e_juros_voltam_ao_valor_original() {
        let mut d = dados();
        paga(&mut d, 180_000, Diferenca::Desconto("À vista".into()));
        assert_eq!((economia(&d.contas[0]), d.contas[0].motivo_desc.as_deref()), (Centavos(20_000), Some("À vista")));
        desfazer(&mut d, &id("c"));
        assert_eq!((d.contas[0].valor, d.contas[0].motivo_desc.clone()), (Centavos(200_000), None));
        paga(&mut d, 210_000, Diferenca::FaltaPagar);
        assert_eq!((d.contas[0].valor, economia(&d.contas[0]), d.contas.len()), (Centavos(210_000), Centavos(0), 1));
        desfazer(&mut d, &id("c"));
        assert_eq!((d.contas[0].valor, d.contas[0].valor_original), (Centavos(200_000), None), "sem os juros");
        paga(&mut d, 200_000, Diferenca::FaltaPagar);
        assert_eq!((d.contas[0].valor_original, d.contas.len()), (None, 1), "valor certo: nada a mais");
    }

    #[test]
    fn desconto_combinado_antes_vai_com_o_resto() {
        let mut d = dados();
        (d.contas[0].valor, d.contas[0].valor_original) = (Centavos(180_000), Some(Centavos(200_000)));
        paga(&mut d, 80_000, Diferenca::FaltaPagar);
        assert_eq!((economia(&d.contas[0]), d.contas[1].valor), (Centavos(0), Centavos(100_000)));
        assert_eq!(d.contas[1].valor_original, Some(Centavos(120_000)));
        desfazer(&mut d, &id("c"));
        assert_eq!((d.contas.len(), d.contas[0].valor), (1, Centavos(200_000)));
    }

    #[test]
    fn dinheiro_varias_e_entrada() {
        let mut d = dados();
        let mut com_banco = Conta::nova(id("x"), "Luz".into(), Centavos(100), dia());
        com_banco.banco_id = Some(id("z"));
        d.contas.push(com_banco);
        assert_eq!(pagar_varias(&mut d, &[id("c"), id("x")], dia(), &Lugar::Dinheiro), (2, Centavos(200_100)));
        let de = |c: &Conta| lugar(c.banco_id.as_ref(), &c.extras);
        assert_eq!(de(&d.contas[0]), Some(Lugar::Dinheiro));
        assert_eq!(de(&d.contas[1]), Some(Lugar::Banco(id("z"))), "quem já tinha banco continua nele");
        d.receb =
            serde_json::from_value(serde_json::json!([{ "id": "e", "valor": 500, "data": "2026-12-20" }])).unwrap();
        assert!(receber(&mut d, &id("e"), dia(), &nubank()) && !receber(&mut d, &id("e"), dia(), &nubank()));
        assert_eq!((d.receb[0].recebido_em(), d.receb[0].banco_id.clone()), (Some(dia()), Some(id("b"))));
        assert!(desfazer_receb(&mut d, &id("e")));
        assert_eq!((d.receb[0].recebido, d.receb[0].recebido_em()), (false, None));
    }

    #[test]
    fn desfazer_solta_a_linha_do_extrato() {
        let mut d = dados();
        d.extrato = serde_json::from_value(serde_json::json!([
            { "id": "l", "bancoId": "b", "data": "2026-12-12", "desc": "PAG", "valor": -2000 }
        ]))
        .unwrap();
        crate::regras::conciliacao::ligar(&mut d, 0, crate::regras::conciliacao::Lado::Conta, &id("c"));
        assert!(d.contas[0].paga && d.extrato[0].conc.is_some());
        desfazer(&mut d, &id("c"));
        assert!(!d.contas[0].paga && d.extrato[0].conc.is_none());
    }
}
