//! Tela "Extratos das contas" (não existe no original): tudo o que mexeu na conta no mês, venha de onde vier — conta
//! paga, entrada, comissão, aplicação, transferência —, com o saldo depois de cada lançamento, e as linhas do banco que
//! ainda esperam a pessoa dizer o que são. Digitar aqui lança em Minhas Contas ou Recebidos: é o mesmo lançamento.

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::NaiveDate;
use fc_core::data::{AnoMes, add_dias, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Conta, Dados, Extras, LinhaExtrato, Recebimento};
use fc_core::id::Id;
use fc_core::regras::categorizacao::{aprender, sugerir_cat};
use fc_core::regras::conciliacao::{
    Origem, Procura, auto_conciliar, comeca_no_meio, feita_a_mao, movimentos, sacar, saldo_real,
};
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::comum::{self, bancos_para, gravar, indice, maior_palavra, modelo, opcoes, pegar, rotulo_cat};
use super::contas::{cats_em_ordem, ler_data};
use super::extrato;
use crate::estado::{AppEstado, Estado};
use crate::{Et, LinhaEt, Principal, servicos};

/// Uma linha da tela.
#[derive(Debug)]
pub struct Linha<'a> {
    pub dia: NaiveDate,
    pub valor: Centavos,
    /// `None`: linha do banco que ainda não é nada no app.
    pub de: Option<Origem<'a>>,
    /// O que o banco escreveu, quando já foi conferido com o arquivo dele.
    #[allow(clippy::struct_field_names, reason = "é a linha do banco")]
    pub linha: Option<&'a LinhaExtrato>,
    /// Saldo da conta depois deste lançamento; as pendentes não mudam o saldo.
    pub saldo: Option<Centavos>,
}

/// O extrato da conta no mês: o saldo no começo, as linhas em ordem e o saldo no fim.
#[must_use]
pub fn do_mes<'a>(d: &'a Dados, b: &'a Banco, m: AnoMes, hoje: NaiveDate) -> (Centavos, Vec<Linha<'a>>, Centavos) {
    let comeco =
        if comeca_no_meio(b, m) { b.saldo_inicial } else { saldo_real(d, b, add_dias(m.primeiro_dia(), -1), hoje) };
    let do_banco = || d.extrato.iter().filter(|l| l.banco_id.as_ref() == Some(&b.id));
    let ligadas: HashMap<&Id, &LinhaExtrato> = do_banco().filter_map(|l| Some((&l.conc.as_ref()?.id, l))).collect();
    let mut v: Vec<Linha> = movimentos(d, b)
        // o que já foi pago com data depois de hoje conta como hoje, igual ao saldo
        .filter(|x| AnoMes::de(x.0.min(hoje)) == m || AnoMes::de(x.0) == m && m <= AnoMes::de(hoje))
        .map(|(dia, valor, de)| {
            let linha = match de {
                Origem::Conta(c) => ligadas.get(&c.id).copied(),
                Origem::Receb(r) => ligadas.get(&r.id).copied(),
                Origem::Aplic(_, x) => {
                    let id = x.extras.get("linha").and_then(Value::as_str);
                    do_banco().find(|l| Some(l.id.as_str()) == id)
                }
                Origem::Linha(l) => (!feita_a_mao(l)).then_some(l),
            };
            Linha { dia, valor, de: Some(de), linha, saldo: None }
        })
        .collect();
    let pend = do_banco().filter(|l| l.conc.is_none() && AnoMes::de(l.data) == m);
    v.extend(pend.map(|l| Linha { dia: l.data, valor: l.valor, de: None, linha: Some(l), saldo: None }));
    v.sort_by_key(|x| x.dia);
    let mut saldo = comeco;
    for x in v.iter_mut().filter(|x| x.de.is_some()) {
        saldo += x.valor;
        x.saldo = Some(saldo);
    }
    (comeco, v, saldo)
}

/// O que se digita na linha de cima da tela.
#[derive(Debug, Default)]
pub struct Digitado {
    /// 0 gastei, 1 recebi.
    pub tipo: i32,
    pub dia: String,
    pub desc: String,
    pub valor: String,
    pub cat: Option<Id>,
    pub fonte: Option<String>,
}

/// Lança o que foi digitado: conta paga ou entrada recebida. Vale em todas as telas.
///
/// # Errors
/// O que falta preencher.
pub fn digitar(
    d: &mut Dados,
    banco: &Id,
    f: &Digitado,
    hoje: NaiveDate,
    novo_id: &mut dyn FnMut() -> Id,
) -> Result<(String, NaiveDate), String> {
    let dia = ler_data(&f.dia).ok_or("A data tem de ser dd/mm/aaaa.")?;
    if dia > hoje {
        return Err("No extrato só entra o que já aconteceu. Para agendar, use Minhas Contas ou Recebidos.".into());
    }
    let valor = Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    let desc = f.desc.trim().to_owned();
    if desc.is_empty() {
        return Err("Escreva a descrição.".into());
    }
    let aviso = if f.tipo == 0 {
        if let Some(c) = &f.cat {
            aprender(d, &desc, c);
        }
        let mut c = Conta::nova(novo_id(), desc, valor, dia);
        c.cat_id = f.cat.clone().or_else(|| sugerir_cat(d, &c.desc));
        (c.paga, c.paga_em, c.banco_id) = (true, Some(dia), Some(banco.clone()));
        d.contas.push(c);
        "✅ Gasto lançado · também está em Minhas Contas"
    } else if f.fonte.as_deref().is_some_and(|x| x.to_lowercase().contains("comiss")) {
        sacar(d, banco, (valor, dia), &desc, novo_id());
        "🤝 Saque de comissões lançado: entra no saldo e não conta de novo no mês"
    } else {
        let mut r = Recebimento {
            id: novo_id(),
            desc: Some(desc),
            valor,
            data: dia,
            recebido: false,
            origem: f.fonte.clone(),
            banco_id: Some(banco.clone()),
            cat_id: None,
            obs: None,
            comissao: None,
            produto: None,
            venda: None,
            pct: None,
            extras: Extras::default(),
        };
        r.marcar(Some(dia));
        d.receb.push(r);
        "✅ Entrada lançada · também está em Recebidos"
    };
    // pode ser justamente a linha do banco que estava pendente
    auto_conciliar(d);
    Ok((aviso.into(), dia))
}

#[derive(Default)]
struct Listas {
    bancos: Vec<Id>,
    cats: Vec<Option<Id>>,
    fontes: Vec<Option<String>>,
}

thread_local! {
    static LISTAS: RefCell<Listas> = RefCell::default();
    /// A conta aberta, pela identidade: a posição na lista muda quando se cadastra ou encerra uma.
    static BANCO: RefCell<Option<Id>> = const { RefCell::new(None) };
}

fn banco_escolhido(d: &Dados) -> Option<&Banco> {
    let id = BANCO.with_borrow(Clone::clone);
    d.bancos.iter().find(|b| Some(&b.id) == id.as_ref()).or_else(|| d.bancos.iter().find(|b| b.encerrado != Some(true)))
}

/// O texto, a categoria e o tipo ("conta", "receb"…) de uma linha.
fn textos(d: &Dados, l: &Linha) -> (&'static str, String, String, String) {
    match l.de {
        Some(Origem::Conta(c)) => ("conta", c.id.0.clone(), c.desc.clone(), rotulo_cat(d, c.cat_id.as_ref()).0),
        Some(Origem::Receb(r)) => {
            let desc = r.desc.clone().filter(|s| !s.is_empty()).or_else(|| r.origem.clone()).unwrap_or_default();
            let onde = super::receb::rotulo_fonte(d, r.origem.as_deref()).0;
            ("receb", r.id.0.clone(), desc, onde)
        }
        Some(Origem::Aplic(a, m)) => {
            let que = if m.valor.0 > 0 { "Guardado em" } else { "Resgatado de" };
            ("aplic", a.id.0.clone(), format!("{que} {}", a.nome), "📈 Aplicação".into())
        }
        Some(Origem::Linha(l)) => {
            let saque = l.conc.as_ref().is_some_and(|c| c.tipo == "saque");
            let onde = if saque { "🤝 Saque de comissões" } else { "🔁 Entre minhas contas" };
            ("linha", l.id.0.clone(), l.desc.clone(), onde.into())
        }
        None => {
            let (id, desc) = l.linha.map_or_else(Default::default, |x| (x.id.0.clone(), x.desc.clone()));
            ("linha", id, desc, String::new())
        }
    }
}

fn linha_et(d: &Dados, p: &Procura, l: &Linha) -> LinhaEt {
    let (tipo, id, desc, onde) = textos(d, l);
    let cands = match (&l.de, l.linha) {
        (None, Some(x)) => {
            let i = d.extrato.iter().position(|o| o.id == x.id);
            i.map_or_default(|i| p.candidatos(i)).into_iter().map(|c| SharedString::from(c.rot)).collect()
        }
        _ => Vec::new(),
    };
    let no_banco = l.linha.filter(|x| l.de.is_some() && x.desc != desc).map(|x| x.desc.as_str());
    LinhaEt {
        id: id.into(),
        tipo: tipo.into(),
        data: comum::dia_curto(l.dia).into(),
        desc: desc.into(),
        no_banco: no_banco.unwrap_or("").into(),
        onde: onde.into(),
        valor: l.valor.to_string().into(),
        neg: l.valor.0 < 0,
        saldo: l.saldo.map_or_else(String::new, |s| s.to_string()).into(),
        sit: match (&l.de, l.linha) {
            (None, _) => 0,
            (_, None) => 1,
            _ => 2,
        },
        tem_cands: !cands.is_empty(),
        cands: opcoes(cands),
        cand: 0,
    }
}

/// Banco × app no dia do último extrato importado: (texto, situação: 0 sem extrato, 1 bate, 2 não bate).
fn conferencia(d: &Dados, b: &Banco, hoje: NaiveDate) -> (String, i32) {
    let (Some(s), Some((app, pend, dif))) = (b.saldo_extrato.as_ref(), extrato::dif_saldo(d, b, hoje)) else {
        return ("Importe o arquivo do banco para conferir o saldo.".into(), 0);
    };
    let em = comum::dia(s.data);
    if dif.0 == 0 && pend.0 == 0 {
        (format!("✅ Em {em} o banco e o app têm o mesmo saldo: {}.", s.valor), 1)
    } else if dif.0 == 0 {
        (
            format!(
                "⏳ Em {em} o banco tem {} e o app {app}. A diferença são as linhas para confirmar ({pend}).",
                s.valor
            ),
            2,
        )
    } else {
        let falta =
            if dif.0 > 0 { "faltam entradas ou há gastos a mais" } else { "faltam gastos ou há entradas a mais" };
        (
            format!(
                "⚠️ Em {em} o banco tem {} e o app {}. Diferença de {}: {falta} no app.",
                s.valor,
                app + pend,
                dif.abs()
            ),
            2,
        )
    }
}

fn mostrar_listas(et: &Et, d: &Dados, banco: &Id) {
    let bancos = bancos_para(d, Some(banco));
    let cats = cats_em_ordem(d);
    let (cat, fonte) = LISTAS.with_borrow(|l| (pegar(&l.cats, et.get_cat()), pegar(&l.fontes, et.get_fonte())));
    let l = Listas {
        bancos: bancos.iter().map(|b| b.0.clone()).collect(),
        cats: std::iter::once(None).chain(cats.iter().map(|x| Some(x.0.clone()))).collect(),
        fontes: d.plats.iter().map(|p| Some(p.nome.clone())).collect(),
    };
    et.set_bancos(opcoes(bancos.iter().map(|b| b.1.as_str().into()).collect()));
    et.set_banco(indice(&l.bancos, banco));
    et.set_cats(opcoes(
        std::iter::once("🏷️ Pela descrição".into()).chain(cats.iter().map(|x| x.1.as_str().into())).collect(),
    ));
    et.set_cat(indice(&l.cats, &cat));
    et.set_fontes(opcoes(d.plats.iter().map(|p| super::receb::rotulo_fonte(d, Some(&p.nome)).0.into()).collect()));
    et.set_fonte(match indice(&l.fontes, &fonte) {
        -1 => super::receb::fonte_de_costume(d, false),
        i => i,
    });
    LISTAS.set(l);
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let et = ui.global::<Et>();
    let Some(b) = banco_escolhido(d) else {
        et.set_bancos(opcoes(Vec::new()));
        et.set_linhas(modelo(Vec::new()));
        et.set_vazio("Cadastre suas contas bancárias primeiro (Cadastros › Contas bancárias).".into());
        return;
    };
    mostrar_listas(&et, d, &b.id);
    if et.get_dia().is_empty() {
        et.set_dia(data_br(e.hoje, "%d/%m/%Y").into());
    }
    et.set_da_para_desfazer(extrato::ultima_importacao(d, &b.id).is_some());
    let (comeco, linhas, fim) = do_mes(d, b, e.mes, e.hoje);
    et.set_vazio(format!("Nada nesta conta em {}. Digite acima ou importe o arquivo do banco.", e.rotulo_mes()).into());
    et.set_comeco(comeco.to_string().into());
    et.set_fim(fim.to_string().into());
    let soma = |sinal: i64| {
        linhas.iter().filter(|x| x.de.is_some()).map(|x| x.valor).filter(|v| v.0 * sinal > 0).sum::<Centavos>()
    };
    et.set_entrou(soma(1).to_string().into());
    et.set_saiu(soma(-1).to_string().into());
    let n = linhas.iter().filter(|x| x.de.is_none()).count();
    et.set_pendentes(i32::try_from(n).unwrap_or(i32::MAX));
    let (texto, sit) = conferencia(d, b, e.hoje);
    et.set_confere(texto.into());
    et.set_confere_sit(sit);
    let p = Procura::nova(d);
    let v: Vec<LinhaEt> = linhas.iter().map(|l| linha_et(d, &p, l)).collect();
    et.set_largo(maior_palavra(v.iter().map(|x| x.desc.as_str())));
    et.set_linhas(modelo(v));
}

/// A próxima vez que a tela abrir, abre nesta conta.
pub fn escolher(ui: &Principal, e: &AppEstado, banco: &Id) {
    BANCO.set(Some(banco.clone()));
    if e.tela == "extratos" {
        mostrar(ui, e);
    }
}

/// "Ver o extrato", em Saldos do mês e nos cartões dos bancos: abre já na conta.
pub fn abrir(ui: &Principal, banco: &str) {
    BANCO.set(Some(Id(banco.to_owned())));
    ui.invoke_ir_para("extratos".into(), "".into());
}

fn ao_lancar(ui: &Principal, estado: &Estado) {
    let et = ui.global::<Et>();
    let f = LISTAS.with_borrow(|l| Digitado {
        tipo: et.get_tipo(),
        dia: et.get_dia().into(),
        desc: et.get_desc().into(),
        valor: et.get_valor().into(),
        cat: pegar(&l.cats, et.get_cat()),
        fonte: pegar(&l.fontes, et.get_fonte()),
    });
    let mut e = estado.borrow_mut();
    let hoje = e.hoje;
    let Some(banco) = banco_escolhido(&e.dados).map(|b| b.id.clone()) else { return };
    match digitar(&mut e.dados, &banco, &f, hoje, &mut crate::acesso::novo_id) {
        Ok((aviso, dia)) => {
            et.set_erro(SharedString::new());
            et.set_desc(SharedString::new());
            et.set_valor(SharedString::new());
            e.mes = AnoMes::de(dia);
            servicos::avisar(ui, &aviso);
            gravar(ui, &mut e);
        }
        Err(erro) => et.set_erro(erro.into()),
    }
}

/// ✏️ abre o próprio lançamento: a conta, a entrada ou a aplicação.
fn ao_editar(ui: &Principal, estado: &Estado, tipo: &str, id: &str) {
    let id = Id(id.to_owned());
    match tipo {
        "conta" => super::contas::ao_editar(ui, &mut estado.borrow_mut(), id),
        "receb" => {
            super::receb::ao_editar(ui, &mut estado.borrow_mut(), id);
        }
        "aplic" => ui.invoke_ir_para("aplic".into(), "con".into()),
        _ => {}
    }
}

fn ao_excluir(ui: &Principal, estado: &Estado, tipo: &str, id: &str) {
    let id = Id(id.to_owned());
    match tipo {
        "conta" => super::contas::ao_excluir(ui, estado, id),
        "receb" => super::receb::ao_excluir(ui, estado, id),
        "aplic" => ui.invoke_ir_para("aplic".into(), "con".into()),
        _ => extrato::perguntar_excluir(ui, estado, id),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ui.global::<Et>().on_transferir(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        super::transferir::abrir(&ui, banco_escolhido(&e.dados).map(|b| &b.id), &e);
    });
    let et = ui.global::<Et>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_filtrar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let i = usize::try_from(ui.global::<Et>().get_banco()).unwrap_or(0);
        BANCO.set(LISTAS.with_borrow(|l| l.bancos.get(i).cloned()));
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_importar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let banco = banco_escolhido(&est.borrow().dados).map(|b| b.id.clone());
        extrato::escolher_e_importar(&ui, &est, banco);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_desfazer_importacao(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let banco = banco_escolhido(&est.borrow().dados).map(|b| b.id.clone());
        if let Some(banco) = banco {
            extrato::perguntar_desfazer(&ui, &est, banco);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_lancar(move || {
        if let Some(ui) = fraca.upgrade() {
            ao_lancar(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_editar(move |tipo, id| {
        if let Some(ui) = fraca.upgrade() {
            ao_editar(&ui, &est, &tipo, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_excluir(move |tipo, id| {
        if let Some(ui) = fraca.upgrade() {
            ao_excluir(&ui, &est, &tipo, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_e_este(move |id, cand| {
        if let Some(ui) = fraca.upgrade() {
            extrato::confirmar_par(&ui, &est, &id, cand);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    et.on_criar(move |id| {
        if let Some(ui) = fraca.upgrade() {
            extrato::lancar_linha(&ui, &est, &id);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};

    fn dia(s: &str) -> NaiveDate {
        s.parse().expect("data")
    }

    /// Duas contas e, em novembro, R$ 1.000,00 na primeira.
    fn dados() -> Dados {
        let mut d = Dados {
            bancos: from_value(json!([
                { "id": "b", "nome": "Inter", "saldoInicial": 100_000, "dataSaldo": "2026-11-01" },
                { "id": "n", "nome": "Nubank", "saldoInicial": 0, "dataSaldo": "2026-11-01" }
            ]))
            .expect("bancos"),
            ..Dados::default()
        };
        d.plats =
            from_value(json!([{ "id": "s", "nome": "Salário" }, { "id": "c", "nome": "Comissão" }])).expect("fontes");
        d
    }

    #[test]
    fn o_que_se_digita_no_extrato_aparece_em_todas_as_telas() {
        let (mut d, hoje, b) = (dados(), dia("2026-12-20"), Id("b".into()));
        let f = |tipo, desc: &str, valor: &str| Digitado {
            tipo,
            dia: "10/12/2026".into(),
            desc: desc.into(),
            valor: valor.into(),
            ..Digitado::default()
        };
        let mut id = crate::acesso::novo_id;
        digitar(&mut d, &b, &f(0, "Padaria", "50,00"), hoje, &mut id).expect("gasto");
        let com = Digitado { fonte: Some("Comissão".into()), ..f(1, "Afiliados", "200,00") };
        digitar(&mut d, &b, &com, hoje, &mut id).expect("saque");
        crate::telas::transferir::transferir(&mut d, (&b, &Id("n".into())), "100,00", "10/12/2026", hoje, &mut id)
            .expect("transferência");
        assert!(d.contas[0].paga && d.receb.is_empty(), "o saque não é uma entrada nova");
        let m = AnoMes::new(2026, 12);
        let (comeco, l, fim) = do_mes(&d, &d.bancos[0], m, hoje);
        assert_eq!((comeco.0, fim.0), (100_000, 105_000));
        assert_eq!(l.len(), 3);
        assert_eq!(l.last().and_then(|x| x.saldo), Some(fim));
        assert_eq!(do_mes(&d, &d.bancos[1], m, hoje).2, Centavos(10_000));
        // o mês seguinte começa de onde este acabou, e o de antes não muda
        assert_eq!(do_mes(&d, &d.bancos[0], m.somar(1), dia("2027-01-05")).0, fim);
        assert_eq!(do_mes(&d, &d.bancos[0], m.somar(-1), hoje).1.len(), 0);
        // o que falta diz o quê, e nada é lançado
        for ruim in [f(0, "", "1,00"), f(0, "Pão", "x"), Digitado { dia: "21/12/2026".into(), ..f(0, "Pão", "1,00") }]
        {
            assert!(digitar(&mut d, &b, &ruim, hoje, &mut id).is_err());
        }
        assert_eq!((d.contas.len(), d.extrato.len()), (1, 3));
    }

    #[test]
    fn linha_do_banco_aparece_uma_vez_so() {
        let (mut d, hoje) = (dados(), dia("2026-12-20"));
        d.extrato = from_value(json!([
            { "id": "1", "bancoId": "b", "data": "2026-12-10", "desc": "COMPRA PADARIA", "valor": -5_000 },
            { "id": "2", "bancoId": "b", "data": "2026-12-11", "desc": "PIX JOAO", "valor": -7_000 }
        ]))
        .expect("linhas");
        let f =
            Digitado { dia: "10/12/2026".into(), desc: "Padaria".into(), valor: "50,00".into(), ..Digitado::default() };
        digitar(&mut d, &Id("b".into()), &f, hoje, &mut crate::acesso::novo_id).expect("gasto");
        let (_, l, fim) = do_mes(&d, &d.bancos[0], AnoMes::new(2026, 12), hoje);
        assert_eq!((l.len(), fim.0), (2, 95_000), "a pendente aparece, mas não muda o saldo");
        assert!(l[0].de.is_some() && l[0].linha.is_some(), "digitado e conferido com o banco");
        assert!(l[1].de.is_none() && l[1].saldo.is_none());
    }
}
