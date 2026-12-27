//! Tela "Comissões" (`renderComissoes`): cada venda vira uma entrada a receber (`receb` com `comissao: true`).
//! Cartões, formulário que calcula a comissão pela venda e o percentual (ou o percentual pela comissão), filtros e a
//! lista com as somas de Venda e Comissão no rodapé.

use std::cell::RefCell;

use chrono::NaiveDate;
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Extras, Recebimento};
use fc_core::id::Id;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::lancamentos::{StatusReceb, banco_padrao, status_receb};
use fc_core::regras::pagamento::desfazer_receb;
use slint::{ComponentHandle, Model, SharedString};

use super::comum::{self, com, com_id, gravar, indice, lista_bancos, modelo, opcoes, pegar};
use super::contas::ler_data;
use super::pagar::{self, Alvo};
use super::receb::rotulo_fonte;
use crate::estado::{AppEstado, Estado};
use crate::{Cm, LinhaCom, Principal, Resumo, servicos};

/// Percentual digitado ("30", "12,5"): um número de 0 em diante.
#[must_use]
pub fn ler_pct(t: &str) -> Option<f64> {
    t.trim().replace(',', ".").parse::<f64>().ok().filter(|p| p.is_finite() && *p >= 0.0)
}

/// Percentual com até `casas` decimais e vírgula, sem zeros sobrando ("30", "12,5").
#[must_use]
pub fn fmt_pct(p: f64, casas: usize) -> String {
    let s = format!("{p:.casas$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
    s.replace('.', ",")
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn pct_de(valor: Centavos, venda: Centavos) -> f64 {
    (valor.0 as f64 / venda.0 as f64 * 10_000.0).round() / 100.0
}

/// `input` do fCom: mexeu na venda ou no % → a comissão; mexeu na comissão → o %. Devolve (comissão, %) novos.
#[must_use]
pub fn calcular(campo: &str, venda: &str, pct: &str, valor: &str) -> (Option<String>, Option<String>) {
    let venda = Centavos::ler(venda).unwrap_or_default();
    if venda.0 <= 0 {
        return (None, None);
    }
    match campo {
        "venda" | "pct" => match ler_pct(pct) {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            Some(p) => (Some(Centavos((venda.0 as f64 * p / 100.0).round() as i64).numero()), None),
            None => (None, None),
        },
        "valor" => match Centavos::ler(valor).filter(|c| c.0 > 0) {
            Some(c) => (None, Some(fmt_pct(pct_de(c, venda), 2))),
            None => (None, None),
        },
        _ => (None, None),
    }
}

#[derive(Clone, Debug, Default)]
pub struct Formulario {
    pub fonte: Option<String>,
    pub produto: String,
    pub venda: String,
    pub pct: String,
    pub valor: String,
    pub data: String,
    pub banco: Option<Id>,
    pub recebido: bool,
}

/// `aoEnviar("fCom")`: cria ou altera a comissão; devolve o aviso e, se ela foi marcada como recebida sem dizer onde o
/// dinheiro entrou, o id dela (fica a receber até a pessoa responder).
///
/// # Errors
/// Produto vazio, data inválida ou comissão sem valor.
pub fn salvar(
    d: &mut Dados,
    f: &Formulario,
    editando: Option<&Id>,
    hoje: NaiveDate,
    novo_id: impl FnOnce() -> Id,
) -> Result<(String, Option<Id>), String> {
    let produto = f.produto.trim().to_owned();
    if produto.is_empty() {
        return Err("Escreva o produto.".into());
    }
    let data = ler_data(&f.data).ok_or("Escreva a data no formato dd/mm/aaaa.")?;
    let venda = match f.venda.trim() {
        "" => Centavos::ZERO,
        v => Centavos::ler(v).filter(|v| v.0 >= 0).ok_or("O valor da venda não dá para ler (ex.: 1.234,56).")?,
    };
    let Some(valor) = Centavos::ler(&f.valor).filter(|v| v.0 > 0) else {
        return Err("Informe a comissão (ou o valor da venda e o percentual).".into());
    };
    let pct = if f.pct.trim().is_empty() {
        if venda.0 > 0 { pct_de(valor, venda) } else { 0.0 }
    } else {
        ler_pct(&f.pct).ok_or("Escreva o percentual como número (ex.: 30 ou 12,5).")?
    };
    let preencher = |r: &mut Recebimento| {
        r.origem.clone_from(&f.fonte);
        r.produto = Some(produto.clone());
        r.desc = Some(format!("Comissão — {produto}"));
        r.venda = Some(venda);
        r.pct = Some(pct);
        r.valor = valor;
        r.data = data;
        r.banco_id.clone_from(&f.banco);
        if f.recebido && !r.recebido && f.banco.is_some() {
            r.marcar(Some(data.min(hoje)));
        }
        r.comissao = Some(true);
        (f.recebido && !r.recebido).then(|| r.id.clone())
    };
    if let Some(id) = editando {
        if !f.recebido {
            desfazer_receb(d, id);
        }
        let r = d.receb.iter_mut().find(|r| r.id == *id).ok_or("Essa comissão não existe mais.")?;
        let perguntar = preencher(r);
        return Ok(("✏️ Comissão atualizada".into(), perguntar));
    }
    let mut r = Recebimento {
        id: novo_id(),
        desc: None,
        valor,
        data,
        recebido: false,
        origem: None,
        banco_id: None,
        cat_id: None,
        obs: None,
        comissao: None,
        produto: None,
        venda: None,
        pct: None,
        extras: Extras::default(),
    };
    let perguntar = preencher(&mut r);
    d.receb.push(r);
    Ok((format!("🤝 Comissão de {valor} adicionada"), perguntar))
}

/// Os filtros da lista. `sit`: 0 todas, 1 recebidas, 2 a receber.
#[derive(Debug, Default)]
pub struct Filtro {
    pub busca: String,
    pub fonte: Option<String>,
    pub de: Option<NaiveDate>,
    pub ate: Option<NaiveDate>,
    pub sit: i32,
}

/// As comissões que passam nos filtros, da mais nova para a mais antiga.
#[must_use]
pub fn filtradas<'a>(d: &'a Dados, f: &Filtro) -> Vec<&'a Recebimento> {
    let busca = sem_acento(f.busca.trim());
    let mut l: Vec<&Recebimento> = d
        .receb
        .iter()
        .filter(|r| r.comissao == Some(true))
        .filter(|r| f.fonte.is_none() || r.origem == f.fonte)
        .filter(|r| f.de.is_none_or(|de| r.data >= de) && f.ate.is_none_or(|ate| r.data <= ate))
        .filter(|r| f.sit == 0 || (f.sit == 1) == r.recebido)
        .filter(|r| busca.is_empty() || sem_acento(r.produto.as_deref().unwrap_or("")).contains(&busca))
        .collect();
    l.sort_by_key(|r| std::cmp::Reverse(r.data));
    l
}

fn soma(l: &[&Recebimento], f: fn(&Recebimento) -> Centavos) -> Centavos {
    Centavos(l.iter().map(|r| f(r).0).sum())
}

/// Cartões: comissões, total vendido, % médio, a receber e cada plataforma que aparece na lista.
#[must_use]
pub fn cards(d: &Dados, l: &[&Recebimento]) -> Vec<(String, String, String, bool)> {
    let com = soma(l, |r| r.valor);
    let vendas = soma(l, |r| r.venda.unwrap_or_default());
    // comissão sem o valor da venda não entra: só aumentaria a conta
    let com_venda = Centavos(l.iter().filter(|r| r.venda.is_some_and(|v| v.0 > 0)).map(|r| r.valor.0).sum());
    let medio = if vendas.0 > 0 { format!("{}%", fmt_pct(pct_de(com_venda, vendas), 1)) } else { "—".into() };
    let parte =
        |recebido: bool| -> Vec<&Recebimento> { l.iter().copied().filter(|r| r.recebido == recebido).collect() };
    let mut v = vec![
        ("Comissões".to_owned(), com.to_string(), format!("{} venda(s)", l.len()), true),
        ("Total vendido".into(), vendas.to_string(), String::new(), true),
        ("% médio".into(), medio, String::new(), false),
        (
            "A receber".into(),
            soma(&parte(false), |r| r.valor).to_string(),
            format!("Recebido: {}", soma(&parte(true), |r| r.valor)),
            true,
        ),
    ];
    for p in d.plats.iter().filter(|p| l.iter().any(|r| r.origem.as_deref() == Some(p.nome.as_str()))) {
        let x: Vec<&Recebimento> = l.iter().copied().filter(|r| r.origem.as_deref() == Some(p.nome.as_str())).collect();
        v.push((
            rotulo_fonte(d, Some(&p.nome)).0,
            soma(&x, |r| r.valor).to_string(),
            format!("{} venda(s)", x.len()),
            true,
        ));
    }
    v
}

/// O estado da tela que não mora no Slint (ids por trás dos índices das listas).
#[derive(Default)]
struct Listas {
    iniciado: bool,
    fontes: Vec<Option<String>>,
    f_fontes: Vec<Option<String>>,
    bancos: Vec<Option<Id>>,
    editando: Option<Id>,
}

thread_local! {
    static LISTAS: RefCell<Listas> = RefCell::new(Listas::default());
}

/// Esquece o estado da tela (outro perfil foi aberto).
pub fn reiniciar() {
    LISTAS.with(|l| *l.borrow_mut() = Listas::default());
}

/// O período da lista: o das datas escritas ou, sem elas, o mês do topo. A busca procura em todos os meses.
pub(super) fn periodo(de: &str, ate: &str, busca: &str, m: AnoMes) -> (Option<NaiveDate>, Option<NaiveDate>) {
    match (ler_data(de), ler_data(ate)) {
        (None, None) if busca.trim().is_empty() => (Some(m.primeiro_dia()), Some(super::saldos::ultimo_dia(m))),
        datas => datas,
    }
}

fn filtro(cm: &Cm, m: AnoMes) -> Filtro {
    let (de, ate) = periodo(&cm.get_de(), &cm.get_ate(), &cm.get_busca(), m);
    Filtro {
        busca: cm.get_busca().into(),
        fonte: LISTAS.with(|l| pegar(&l.borrow().f_fontes, cm.get_f_fonte())),
        de,
        ate,
        sit: cm.get_f_sit(),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let cm = ui.global::<Cm>();
    let primeira = LISTAS.with(|l| !l.borrow().iniciado);
    let (fonte, f_fonte, banco) = LISTAS.with(|l| {
        let l = l.borrow();
        (pegar(&l.fontes, cm.get_fonte()), pegar(&l.f_fontes, cm.get_f_fonte()), pegar(&l.bancos, cm.get_banco()))
    });
    let fontes: Vec<Option<String>> = d.plats.iter().map(|p| Some(p.nome.clone())).collect();
    let f_fontes: Vec<Option<String>> = std::iter::once(None).chain(fontes.iter().cloned()).collect();
    let editada = LISTAS.with(|l| l.borrow().editando.clone());
    let banco_dela = d.receb.iter().find(|r| Some(&r.id) == editada.as_ref()).and_then(|r| r.banco_id.as_ref());
    let (bancos, nomes_bancos) = lista_bancos(d, banco_dela);
    let nomes: Vec<SharedString> = d.plats.iter().map(|p| rotulo_fonte(d, Some(&p.nome)).0.into()).collect();
    cm.set_fontes(opcoes(nomes.clone()));
    cm.set_f_fontes(opcoes(std::iter::once(SharedString::from("Todas")).chain(nomes).collect()));
    cm.set_bancos(nomes_bancos);
    cm.set_fonte(indice(&fontes, &fonte));
    cm.set_f_fonte(indice(&f_fontes, &f_fonte));
    cm.set_banco(indice(&bancos, &banco));
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.fontes = fontes;
        l.f_fontes = f_fontes;
        l.bancos = bancos;
        l.iniciado = true;
    });
    if primeira {
        limpar_form(ui, e);
    }
    let l = filtradas(d, &filtro(&cm, e.mes));
    cm.set_cards(modelo(
        cards(d, &l)
            .into_iter()
            .map(|(rotulo, valor, detalhe, dinheiro)| Resumo {
                rotulo: rotulo.into(),
                valor: valor.into(),
                detalhe: detalhe.into(),
                dinheiro,
                ..Resumo::default()
            })
            .collect(),
    ));
    cm.set_linhas(modelo(
        l.iter()
            .map(|r| {
                let (fonte, fonte_cor) = rotulo_fonte(d, r.origem.as_deref());
                let (sit, texto) = match status_receb(r, e.hoje) {
                    StatusReceb::Recebido => (1, "✅ Recebido"),
                    StatusReceb::Atrasado => (2, "⚠️ A receber (atrasada)"),
                    StatusReceb::Previsto => (0, "⏳ A receber"),
                };
                LinhaCom {
                    id: r.id.as_str().into(),
                    data: data_br(r.data, "%d/%m/%Y").into(),
                    fonte: fonte.into(),
                    fonte_cor,
                    produto: r.produto.as_deref().or(r.desc.as_deref()).unwrap_or("").into(),
                    venda: r.venda.filter(|v| v.0 > 0).map_or_else(|| "—".into(), |v| v.to_string()).into(),
                    pct: r
                        .pct
                        .filter(|p| *p > 0.0)
                        .map_or_else(|| "—".into(), |p| format!("{}%", fmt_pct(p, 2)))
                        .into(),
                    valor: r.valor.to_string().into(),
                    banco: comum::banco_ou_dinheiro(d, r.banco_id.as_ref(), &r.extras)
                        .unwrap_or_else(|| "—".into())
                        .into(),
                    sit,
                    sit_texto: texto.into(),
                }
            })
            .collect(),
    ));
    let total_venda = soma(&l, |r| r.venda.unwrap_or_default()).to_string();
    let total_valor = soma(&l, |r| r.valor).to_string();
    // a palavra (ou o valor) mais comprida de cada coluna, título incluído, vira a largura mínima dela
    let linhas = cm.get_linhas();
    let mais_longo = |it: Vec<SharedString>| it.into_iter().max_by_key(|v| v.chars().count()).unwrap_or_default();
    let palavras = |titulo: &str, f: fn(&LinhaCom) -> SharedString| {
        let textos: Vec<SharedString> = std::iter::once(titulo.into()).chain(linhas.iter().map(|l| f(&l))).collect();
        comum::maior_palavra(textos.iter().map(SharedString::as_str))
    };
    cm.set_largo_fonte(mais_longo(
        std::iter::once("Plataforma".into()).chain(linhas.iter().map(|l| l.fonte)).collect(),
    ));
    cm.set_largo_produto(palavras("Produto", |l| l.produto.clone()));
    cm.set_largo_banco(palavras("Banco", |l| l.banco.clone()));
    cm.set_largo_valor(mais_longo(vec!["Comissão".into(), total_venda.as_str().into(), total_valor.as_str().into()]));
    cm.set_total_venda(total_venda.into());
    cm.set_total_valor(total_valor.into());
    let vazio = if !l.is_empty() {
        ""
    } else if d.receb.iter().any(|r| r.comissao == Some(true)) {
        "Nenhuma comissão neste período. Mude o mês no topo, escreva as datas ou busque o produto."
    } else {
        "Nenhuma venda ainda. Clique em “Nova comissão” para cadastrar a primeira."
    };
    cm.set_vazio(vazio.into());
}

fn limpar_form(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let cm = ui.global::<Cm>();
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.editando = None;
        cm.set_banco(indice(&l.bancos, &banco_padrao(&d.cfg, &d.bancos, None)));
    });
    cm.set_fonte(0);
    for set in [Cm::set_produto, Cm::set_venda, Cm::set_pct, Cm::set_valor] {
        set(&cm, SharedString::new());
    }
    cm.set_data(data_br(e.hoje, "%d/%m/%Y").into());
    cm.set_sit(0);
    cm.set_editando(false);
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let cm = ui.global::<Cm>();
    let (f, editando) = LISTAS.with(|l| {
        let l = l.borrow();
        let f = Formulario {
            fonte: pegar(&l.fontes, cm.get_fonte()),
            produto: cm.get_produto().into(),
            venda: cm.get_venda().into(),
            pct: cm.get_pct().into(),
            valor: cm.get_valor().into(),
            data: cm.get_data().into(),
            banco: pegar(&l.bancos, cm.get_banco()),
            recebido: cm.get_sit() == 1,
        };
        (f, l.editando.clone())
    });
    match salvar(&mut e.dados, &f, editando.as_ref(), e.hoje, crate::acesso::novo_id) {
        Ok((aviso, perguntar)) => {
            servicos::fechar_form(ui);
            servicos::avisar(ui, &aviso);
            limpar_form(ui, e);
            gravar(ui, e);
            if let Some(id) = perguntar {
                pagar::abrir(ui, e, Alvo::Entrada(id));
            }
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// `editarCom`: preenche o formulário (também chamado pelo "✏️ Editar" de A receber).
pub fn editar(ui: &Principal, e: &AppEstado, id: Id) {
    let Some(r) = e.dados.receb.iter().find(|r| r.id == id) else { return };
    let cm = ui.global::<Cm>();
    // a lista de bancos passa a ter o dela, mesmo encerrado
    LISTAS.with(|l| l.borrow_mut().editando = Some(id));
    mostrar(ui, e);
    cm.set_produto(r.produto.as_deref().unwrap_or("").into());
    cm.set_venda(r.venda.filter(|v| v.0 > 0).map_or_default(Centavos::numero).into());
    cm.set_pct(r.pct.filter(|p| *p > 0.0).map_or_default(|p| fmt_pct(p, 2)).into());
    cm.set_valor(r.valor.numero().into());
    cm.set_data(data_br(r.data, "%d/%m/%Y").into());
    cm.set_sit(i32::from(r.recebido));
    LISTAS.with(|l| {
        let l = l.borrow();
        cm.set_fonte(indice(&l.fontes, &r.origem));
        cm.set_banco(indice(&l.bancos, &r.banco_id));
    });
    cm.set_editando(true);
    ui.global::<crate::Form>().set_aberto("comissoes".into());
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cm = ui.global::<Cm>();
    cm.on_salvar(com(ui, estado, ao_salvar));
    cm.on_cancelar(com(ui, estado, |ui, e| {
        limpar_form(ui, e);
        mostrar(ui, e);
    }));
    cm.on_filtrar(com(ui, estado, |ui, e| mostrar(ui, e)));
    let fraca = ui.as_weak();
    cm.on_calcular(move |campo| {
        let Some(ui) = fraca.upgrade() else { return };
        let cm = ui.global::<Cm>();
        let (valor, pct) = calcular(&campo, &cm.get_venda(), &cm.get_pct(), &cm.get_valor());
        if let Some(v) = valor {
            cm.set_valor(v.into());
        }
        if let Some(p) = pct {
            cm.set_pct(p.into());
        }
    });
    cm.on_editar(com_id(ui, estado, |ui, e, id| editar(ui, e, id)));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cm.on_receber(move |id| {
        if let Some(ui) = fraca.upgrade() {
            pagar::ao_receber(&ui, &est, Id(id.to_string()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cm.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            super::receb::ao_excluir(&ui, &est, Id(id.to_string()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calcula_comissao_e_percentual() {
        assert_eq!(calcular("venda", "200,00", "30", ""), (Some("60,00".into()), None));
        assert_eq!(calcular("pct", "199,90", "12,5", ""), (Some("24,99".into()), None));
        assert_eq!(calcular("valor", "200,00", "", "50,00"), (None, Some("25".into())));
        assert_eq!(calcular("valor", "300,00", "", "100,00"), (None, Some("33,33".into())));
        assert_eq!(calcular("venda", "", "30", ""), (None, None), "sem venda não calcula");
        assert_eq!(fmt_pct(12.5, 2), "12,5");
        assert_eq!(fmt_pct(30.0, 1), "30");
    }

    #[test]
    fn comissao_salvar_filtrar_e_cards() {
        let mut d = Dados::default();
        let f = Formulario {
            fonte: Some("Natura".into()),
            produto: " Perfume Essencial ".into(),
            venda: "200,00".into(),
            valor: "60,00".into(),
            data: "10/12/2026".into(),
            ..Default::default()
        };
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        assert_eq!(
            salvar(&mut d, &f, None, hoje, || Id("c1".into())).unwrap(),
            ("🤝 Comissão de R$\u{a0}60,00 adicionada".into(), None)
        );
        let r = &d.receb[0];
        assert_eq!(
            (r.comissao, r.pct, r.desc.as_deref()),
            (Some(true), Some(30.0), Some("Comissão — Perfume Essencial"))
        );
        let sem_valor = Formulario { valor: String::new(), ..f.clone() };
        assert!(salvar(&mut d, &sem_valor, None, hoje, || Id("x".into())).is_err());
        let sem_lugar = Formulario { produto: "Batom".into(), recebido: true, data: "01/11/2026".into(), ..f };
        let c2 = Id("c2".into());
        assert_eq!(salvar(&mut d, &sem_lugar, None, hoje, || c2.clone()).unwrap().1, Some(c2.clone()));
        assert!(!d.receb[1].recebido, "sem dizer onde o dinheiro entrou, ainda não conta como recebida");
        let recebida = Formulario { banco: Some(Id("b".into())), ..sem_lugar };
        assert_eq!(salvar(&mut d, &recebida, Some(&c2), hoje, || c2.clone()).unwrap().1, None);
        assert_eq!(d.receb[1].recebido_em(), NaiveDate::from_ymd_opt(2026, 11, 1));

        let todas = filtradas(&d, &Filtro::default());
        assert_eq!(todas.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["c1", "c2"], "mais nova primeiro");
        assert_eq!(filtradas(&d, &Filtro { busca: "perfume".into(), ..Default::default() }).len(), 1);
        assert_eq!(filtradas(&d, &Filtro { sit: 1, ..Default::default() })[0].id.as_str(), "c2");
        let nov = NaiveDate::from_ymd_opt(2026, 11, 30);
        assert_eq!(filtradas(&d, &Filtro { ate: nov, ..Default::default() }).len(), 1);

        let c = cards(&d, &todas);
        assert_eq!(c[0].1, "R$\u{a0}120,00");
        assert_eq!(c[2].1, "30%");
        assert_eq!(c[3].2, "Recebido: R$\u{a0}60,00");
    }

    #[test]
    fn sem_datas_vale_o_mes_do_topo() {
        let m = AnoMes::new(2026, 2);
        let dia = |a, m, d| NaiveDate::from_ymd_opt(a, m, d);
        assert_eq!(periodo("", "", "", m), (dia(2026, 2, 1), dia(2026, 2, 28)));
        assert_eq!(periodo("", "", "fone", m), (None, None), "a busca é em todos os meses");
        assert_eq!(periodo("05/01/2026", "", "", m), (dia(2026, 1, 5), None));
    }
}
