//! As entradas (salários, vendas e PIX): o formulário e o painel ao lado da lista de Meu Movimento, que é montada em
//! `contas.rs`. As comissões têm a tela delas (`comissoes.rs`).

use std::cell::RefCell;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Extras, Recebimento};
use fc_core::id::Id;
use fc_core::regras::analises::mes_de;
use fc_core::regras::conciliacao::{soltar, virar_saque};
use fc_core::regras::lancamentos::{StatusReceb, banco_padrao, status_receb};
use fc_core::regras::pagamento::{self, Lugar, guardar_lugar, lugar};
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::comum::{self, com, com_id, cor_hex, gravar, indice, lista_bancos, modelo, nome_banco, opcoes, pegar};
use super::contas::{InfoPainel, data_no_dia, ler_data, sem_sufixo};
use super::pagar::{self, lugares};
use super::pagas::ler_pago_em;
use crate::estado::{AppEstado, Estado};
use crate::{LinhaPainel, Principal, Rb, servicos};
use fc_core::regras::categorizacao::sem_acento;

/// `chipPlat`: ícone e nome da fonte, e a cor dela (fonte apagada: só o nome guardado).
pub(super) fn rotulo_fonte(d: &Dados, nome: Option<&str>) -> (String, slint::Color) {
    let nome = nome.unwrap_or("");
    d.plats.iter().find(|p| p.nome == nome).map_or_else(
        || (nome.to_owned(), cor_hex(None)),
        |p| (format!("{} {}", p.icone.as_deref().unwrap_or(""), p.nome).trim().to_owned(), cor_hex(p.cor.as_deref())),
    )
}

/// O que está escrito no formulário.
#[derive(Debug, Default)]
pub struct Formulario {
    pub fonte: Option<String>,
    pub desc: String,
    pub valor: String,
    pub data: String,
    pub banco: Option<Id>,
    pub dolar: Option<super::dolar::Dolar>,
}

/// `aoEnviar("fReceb")`: cria ou atualiza a entrada. Devolve o aviso e a data (para abrir o mês dela).
///
/// # Errors
/// O texto para a pessoa quando falta o valor, a data ou o banco (se as Configurações pedem banco).
pub fn salvar(
    d: &mut Dados,
    f: &Formulario,
    editando: Option<&Id>,
    novo_id: impl FnOnce() -> Id,
) -> Result<(String, NaiveDate), String> {
    let valor = Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Escreva um valor maior que zero.")?;
    let data = ler_data(&f.data).ok_or("Escreva a previsão no formato dd/mm/aaaa.")?;
    if f.banco.is_none() && d.cfg.extras.get("obrigBanco").and_then(Value::as_bool) == Some(true) {
        return Err("Escolha em que conta o dinheiro vai cair.".into());
    }
    let desc = Some(f.desc.trim().to_owned());
    if let Some(id) = editando {
        let r = d.receb.iter_mut().find(|r| r.id == *id).ok_or("A entrada não existe mais.")?;
        r.origem.clone_from(&f.fonte);
        r.desc = desc;
        r.valor = valor;
        r.data = data;
        r.banco_id.clone_from(&f.banco);
        super::dolar::guardar(&mut r.extras, f.dolar);
        return Ok(("✏️ Entrada atualizada".into(), data));
    }
    let mut extras = Extras::default();
    super::dolar::guardar(&mut extras, f.dolar);
    d.receb.push(Recebimento {
        id: novo_id(),
        desc,
        valor,
        data,
        recebido: false,
        origem: f.fonte.clone(),
        banco_id: f.banco.clone(),
        cat_id: None,
        obs: None,
        comissao: None,
        produto: None,
        venda: None,
        pct: None,
        extras,
    });
    Ok(("✅ Entrada adicionada".into(), data))
}

/// A última entrada (sem comissões) com a mesma descrição: ao sair do campo, completa fonte, banco e valor.
#[must_use]
pub fn pelo_ultimo<'a>(d: &'a Dados, desc: &str) -> Option<&'a Recebimento> {
    let base = |t: &str| sem_acento(sem_sufixo(t).trim());
    let alvo = base(desc);
    if alvo.is_empty() {
        return None;
    }
    d.receb
        .iter()
        .filter(|r| r.comissao != Some(true) && base(r.desc.as_deref().unwrap_or("")) == alvo)
        .max_by_key(|r| r.data)
}

/// `duplicarReceb`: a mesma entrada um mês depois, a receber.
pub fn duplicar(d: &mut Dados, id: &Id, novo_id: Id) -> Option<NaiveDate> {
    let mut n = d.receb.iter().find(|r| r.id == *id)?.clone();
    n.id = novo_id;
    n.marcar(None);
    n.extras.remove("dinheiro");
    n.data = comum::mes_seguinte(n.data, &mut n.extras);
    let data = n.data;
    d.receb.push(n);
    Some(data)
}

/// `excluirReceb` (depois da confirmação).
pub fn excluir(d: &mut Dados, id: &Id) {
    d.receb.retain(|r| r.id != *id);
    soltar(d, id);
}

/// `abrirItemPainel` para uma entrada.
#[must_use]
pub fn info_painel(d: &Dados, id: &Id, hoje: NaiveDate) -> Option<InfoPainel> {
    let r = d.receb.iter().find(|r| r.id == *id)?;
    let st = status_receb(r, hoje);
    let linhas = [
        ("Prevista para", Some(comum::dia(r.data))),
        ("Fonte", r.origem.as_deref().map(|o| rotulo_fonte(d, Some(o)).0)),
        // recebida: o dia e o lugar são os dois campos do painel
        ("Cai na conta", r.banco_id.as_ref().filter(|_| !r.recebido).map(|b| nome_banco(d, Some(b)))),
        ("Observação", r.obs.clone().filter(|o| !o.is_empty())),
    ];
    Some(InfoPainel {
        tipo: "Entrada".into(),
        titulo: r.desc.clone().filter(|t| !t.is_empty()).or_else(|| r.origem.clone()).unwrap_or_default(),
        situacao: format!("{} {}", st.icone(), st.rotulo()),
        linhas: linhas.into_iter().filter_map(|(rot, v)| v.map(|v| (rot.to_owned(), v))).collect(),
        editavel: true,
    })
}

/// Corrige o dia em que a entrada caiu na conta; `false` se já era esse.
///
/// # Errors
/// A data não existe ou é depois de hoje.
fn mudar_dia(r: &mut Recebimento, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
    let dia = ler_pago_em(texto, hoje)?;
    let mudou = r.recebido_em().unwrap_or(r.data) != dia;
    r.marcar(Some(dia));
    Ok(mudou)
}

/// Os campos "Caiu em" e "Onde o dinheiro entrou" do painel, numa entrada recebida.
fn ao_corrigir(ui: &Principal, e: &mut AppEstado) {
    let rb = ui.global::<Rb>();
    let id = Id(rb.get_painel_id().to_string());
    let Some(r) = e.dados.receb.iter().find(|r| r.id == id && r.recebido) else { return };
    let escolhido = usize::try_from(rb.get_painel_lugar())
        .ok()
        .and_then(|i| lugares(&e.dados, r.banco_id.as_ref(), true).into_iter().nth(i))
        .and_then(|x| x.1);
    let hoje = e.hoje;
    let Some(r) = e.dados.receb.iter_mut().find(|r| r.id == id) else { return };
    let mudou_dia = match mudar_dia(r, &rb.get_painel_dia(), hoje) {
        Ok(m) => m,
        Err(erro) => {
            servicos::avisar(ui, &format!("⚠️ {erro}"));
            mostrar_painel(ui, e);
            return;
        }
    };
    let mudou_lugar = escolhido.is_some() && escolhido != lugar(r.banco_id.as_ref(), &r.extras);
    if let Some(l) = escolhido {
        guardar_lugar(&mut r.banco_id, &mut r.extras, &l);
    }
    if mudou_dia || mudou_lugar {
        servicos::avisar(ui, "💾 Salvo");
        gravar(ui, e);
    }
}

fn num_sit(s: StatusReceb) -> i32 {
    match s {
        StatusReceb::Previsto => 0,
        StatusReceb::Recebido => 1,
        StatusReceb::Atrasado => 2,
    }
}

/// O estado da tela que não mora no Slint (ids por trás dos índices das listas).
#[derive(Default)]
struct Listas {
    iniciado: bool,
    fontes: Vec<Option<String>>,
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

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let rb = ui.global::<Rb>();
    let primeira = LISTAS.with(|l| !l.borrow().iniciado);
    let (fonte, banco) = LISTAS.with(|l| {
        let l = l.borrow();
        (pegar(&l.fontes, rb.get_fonte()), pegar(&l.bancos, rb.get_banco()))
    });
    let fontes: Vec<Option<String>> = d.plats.iter().map(|p| Some(p.nome.clone())).collect();
    let editada = LISTAS.with(|l| l.borrow().editando.clone());
    let banco_dela = d.receb.iter().find(|r| Some(&r.id) == editada.as_ref()).and_then(|r| r.banco_id.as_ref());
    let (bancos, nomes_bancos) = lista_bancos(d, banco_dela);
    rb.set_fontes(opcoes(d.plats.iter().map(|p| rotulo_fonte(d, Some(&p.nome)).0.into()).collect()));
    rb.set_bancos(nomes_bancos);
    rb.set_fonte(indice(&fontes, &fonte));
    rb.set_banco(indice(&bancos, &banco));
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.fontes = fontes;
        l.bancos = bancos;
        l.iniciado = true;
    });
    if primeira {
        limpar_form(ui, e);
    }
    rb.set_repetidas(super::transferir::aviso_repetidas(d).into());
    mostrar_painel(ui, e);
}

fn mostrar_painel(ui: &Principal, e: &AppEstado) {
    let rb = ui.global::<Rb>();
    let id = rb.get_painel_id();
    if id.is_empty() {
        return;
    }
    let id = Id(id.to_string());
    let (Some(info), Some(r)) = (info_painel(&e.dados, &id, e.hoje), e.dados.receb.iter().find(|r| r.id == id)) else {
        rb.set_painel_id(SharedString::new());
        return;
    };
    rb.set_painel_titulo(info.titulo.into());
    rb.set_painel_valor(r.valor.to_string().into());
    rb.set_painel_sit_texto(info.situacao.into());
    rb.set_painel_sit(num_sit(status_receb(r, e.hoje)));
    rb.set_painel_editavel(info.editavel);
    rb.set_painel_dia(data_br(r.recebido_em().unwrap_or(r.data)).into());
    let (nomes, onde): (Vec<String>, Vec<_>) = lugares(&e.dados, r.banco_id.as_ref(), true).into_iter().unzip();
    rb.set_painel_lugares(opcoes(nomes.into_iter().map(Into::into).collect()));
    rb.set_painel_lugar(indice(&onde, &lugar(r.banco_id.as_ref(), &r.extras)));
    rb.set_painel_linhas(modelo(
        info.linhas.into_iter().map(|(r, v)| LinhaPainel { rotulo: r.into(), valor: v.into() }).collect(),
    ));
}

/// A posição da fonte usada por último (nas comissões, a plataforma); sem nenhuma, a mais comum. A lista está em ordem
/// alfabética, e a primeira dela seria "13º salário".
pub(super) fn fonte_de_costume(d: &Dados, comissao: bool) -> i32 {
    let onde = |nome: &str| d.plats.iter().position(|p| p.nome == nome);
    let dele = d.receb.iter().filter(|r| (r.comissao == Some(true)) == comissao);
    let ultima = dele.filter_map(|r| Some((r.data, onde(r.origem.as_deref()?)?))).max_by_key(|x| x.0).map(|x| x.1);
    let i = ultima.or_else(|| onde(if comissao { "Shopee" } else { "Salário" }));
    i.and_then(|i| i32::try_from(i).ok()).unwrap_or(0)
}

fn limpar_form(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let rb = ui.global::<Rb>();
    LISTAS.with(|l| {
        let mut l = l.borrow_mut();
        l.editando = None;
        rb.set_banco(indice(&l.bancos, &banco_padrao(&d.cfg, &d.bancos, None)));
    });
    rb.set_fonte(fonte_de_costume(d, false));
    rb.set_desc(SharedString::new());
    rb.set_valor(SharedString::new());
    rb.set_data(data_br(data_no_dia(d, e.hoje, e.mes, None)).into());
    rb.set_editando(false);
    rb.set_ja_recebida(false);
    super::dolar::preencher(ui, None);
}

/// O que foi escrito na busca ("recebi 500 de freela nubank"), na janela da entrada, para conferir e salvar.
pub fn abrir_frase(ui: &Principal, e: &AppEstado, f: &super::frase::Frase) {
    mostrar(ui, e);
    limpar_form(ui, e);
    let rb = ui.global::<Rb>();
    let ult = pelo_ultimo(&e.dados, &f.desc);
    LISTAS.with(|l| {
        let l = l.borrow();
        if let Some(u) = ult.filter(|u| l.fontes.contains(&u.origem)) {
            rb.set_fonte(indice(&l.fontes, &u.origem));
        }
        let banco = f.banco.clone().or_else(|| ult.and_then(|u| u.banco_id.clone()));
        if banco.is_some() && l.bancos.contains(&banco) {
            rb.set_banco(indice(&l.bancos, &banco));
        }
    });
    rb.set_desc(f.desc.as_str().into());
    rb.set_valor(f.valor.numero().into());
    rb.set_data(data_br(f.quando).into());
    rb.set_ja_recebida(f.quando <= e.hoje);
    ui.global::<crate::Form>().set_aberto("receb".into());
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let rb = ui.global::<Rb>();
    let (f, editando) = LISTAS.with(|l| {
        let l = l.borrow();
        let f = Formulario {
            fonte: pegar(&l.fontes, rb.get_fonte()),
            desc: rb.get_desc().into(),
            valor: rb.get_valor().into(),
            data: rb.get_data().into(),
            banco: pegar(&l.bancos, rb.get_banco()),
            dolar: super::dolar::da_tela(ui),
        };
        (f, l.editando.clone())
    });
    let id = crate::acesso::novo_id();
    let ja_recebida = editando.is_none() && rb.get_ja_recebida();
    match salvar(&mut e.dados, &f, editando.as_ref(), || id.clone()) {
        Ok((aviso, data)) => {
            servicos::fechar_form(ui);
            let caiu = match f.banco {
                Some(b) if ja_recebida => pagamento::receber(&mut e.dados, &id, data, &Lugar::Banco(b)),
                _ => false,
            };
            servicos::avisar(ui, if caiu { "✅ Entrada lançada e recebida" } else { &aviso });
            e.mes = mes_de(&e.dados.cfg, data);
            limpar_form(ui, e);
            gravar(ui, e);
            if ja_recebida && !caiu {
                // sem banco escolhido: a janela de receber pergunta onde caiu
                pagar::abrir(ui, e, pagar::Alvo::Entrada(id));
            }
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// Saiu do campo Descrição: preenche pela última entrada igual (a fonte sempre; banco e valor se vazios).
fn ao_sair_da_desc(ui: &Principal, e: &mut AppEstado) {
    let rb = ui.global::<Rb>();
    if LISTAS.with(|l| l.borrow().editando.is_some()) {
        return;
    }
    let Some(ult) = pelo_ultimo(&e.dados, &rb.get_desc()) else { return };
    LISTAS.with(|l| {
        let l = l.borrow();
        if l.fontes.contains(&ult.origem) {
            rb.set_fonte(indice(&l.fontes, &ult.origem));
        }
        if rb.get_banco() == 0 && ult.banco_id.as_ref().is_some_and(|b| l.bancos.contains(&Some(b.clone()))) {
            rb.set_banco(indice(&l.bancos, &ult.banco_id));
        }
    });
    if rb.get_valor().trim().is_empty() {
        rb.set_valor(ult.valor.numero().into());
    }
    servicos::avisar(ui, "🕘 Preenchido pelo último lançamento igual");
}

pub(super) fn ao_editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(r) = e.dados.receb.iter().find(|r| r.id == id) else { return };
    // a lista de bancos passa a ter o dela, mesmo encerrado
    LISTAS.with(|l| l.borrow_mut().editando = Some(id));
    mostrar(ui, e);
    let rb = ui.global::<Rb>();
    rb.set_desc(r.desc.as_deref().unwrap_or("").into());
    rb.set_valor(r.valor.numero().into());
    rb.set_data(data_br(r.data).into());
    LISTAS.with(|l| {
        let l = l.borrow();
        rb.set_fonte(indice(&l.fontes, &r.origem));
        rb.set_banco(indice(&l.bancos, &r.banco_id));
    });
    rb.set_editando(true);
    super::dolar::preencher(ui, super::dolar::ler(&r.extras));
    ui.global::<crate::Form>().set_aberto("receb".into());
}

pub(super) fn ao_excluir(ui: &Principal, estado: &Estado, id: Id) {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    super::comum::confirmar_exclusao(ui, "Excluir esta entrada?", move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        excluir(&mut e.dados, &id);
        servicos::avisar(&ui, "🗑️ Entrada excluída");
        gravar(&ui, &mut e);
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let rb = ui.global::<Rb>();
    rb.on_salvar(com(ui, estado, ao_salvar));
    rb.on_cancelar(com(ui, estado, |ui, e| {
        limpar_form(ui, e);
        mostrar(ui, e);
    }));
    rb.on_corrigir(com(ui, estado, ao_corrigir));
    rb.on_desc_pronta(com(ui, estado, ao_sair_da_desc));
    rb.on_editar(com_id(ui, estado, ao_editar));
    rb.on_duplicar(com_id(ui, estado, |ui, e, id| {
        if let Some(data) = duplicar(&mut e.dados, &id, crate::acesso::novo_id()) {
            servicos::avisar(ui, &format!("📋 Entrada copiada para {}", comum::dia(data)));
            gravar(ui, e);
        }
    }));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rb.on_receber(move |id| {
        if let Some(ui) = fraca.upgrade() {
            pagar::ao_receber(&ui, &est, Id(id.to_string()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rb.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            ao_excluir(&ui, &est, Id(id.to_string()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rb.on_conferir_repetidas(move || {
        if let Some(ui) = fraca.upgrade() {
            super::transferir::conferir(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    rb.on_saque(move |id| {
        if let Some(ui) = fraca.upgrade() {
            comum::com_desfazer(&ui, &est, |d, _| {
                virar_saque(d, &Id(id.to_string()), crate::acesso::novo_id())
                    .then(|| "🤝 Agora é saque de comissões: não conta de novo no mês".into())
            });
        }
    });
    rb.on_transferencia(com_id(ui, estado, |ui, e, id| super::transferir::abrir_no_lugar(ui, e, &id)));
    rb.on_abrir(com_id(ui, estado, |ui, e, id| {
        // um painel por vez: o de uma conta fecha
        ui.global::<crate::Ct>().set_painel_id(SharedString::new());
        ui.global::<Rb>().set_painel_id(id.as_str().into());
        mostrar_painel(ui, e);
    }));
    rb.on_fechar_painel(com(ui, estado, |ui, _| ui.global::<Rb>().set_painel_id(SharedString::new())));
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_core::entidades::Fonte;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn form(fonte: &str, valor: &str, data: &str) -> Formulario {
        Formulario {
            fonte: Some(fonte.into()),
            desc: "Salário".into(),
            valor: valor.into(),
            data: data.into(),
            banco: None,
            dolar: None,
        }
    }

    /// Em ordem alfabética a primeira é "13º salário": o formulário não pode abrir nela.
    #[test]
    fn formulario_abre_na_fonte_de_costume() {
        let mut d = Dados {
            plats: serde_json::from_value(serde_json::json!([
                { "id": "1", "nome": "13º salário" }, { "id": "2", "nome": "Salário" }, { "id": "3", "nome": "Shopee" }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        assert_eq!((fonte_de_costume(&d, false), fonte_de_costume(&d, true)), (1, 2));
        d.receb = serde_json::from_value(serde_json::json!([
            { "id": "a", "origem": "13º salário", "valor": 1, "data": "2026-12-01" },
            { "id": "b", "origem": "Apagada", "valor": 1, "data": "2026-12-02" }
        ]))
        .unwrap();
        assert_eq!((fonte_de_costume(&d, false), fonte_de_costume(&d, true)), (0, 2), "a última que ainda existe");
    }

    #[test]
    fn cadastro_receber_copiar_e_excluir() {
        let mut dados = Dados {
            plats: vec![Fonte {
                id: Id("p".into()),
                nome: "Emprego".into(),
                cor: Some("#22c55e".into()),
                icone: Some("💼".into()),
                lembrete: None,
                extras: Extras::default(),
            }],
            ..Dados::default()
        };
        assert_eq!(
            salvar(&mut dados, &form("Emprego", "0", "05/12/2026"), None, || Id("x".into())).unwrap_err(),
            "Escreva um valor maior que zero."
        );
        assert!(salvar(&mut dados, &form("Emprego", "10", "32/12/2026"), None, || Id("x".into())).is_err());
        dados.cfg.extras.insert("obrigBanco".into(), Value::Bool(true));
        assert!(
            salvar(&mut dados, &form("Emprego", "10", "05/12/2026"), None, || Id("x".into())).is_err(),
            "pede o banco"
        );
        dados.cfg.extras.remove("obrigBanco");

        let (aviso, data) =
            salvar(&mut dados, &form("Emprego", "3.500,00", "05/12/2026"), None, || Id("1".into())).unwrap();
        assert_eq!((aviso.as_str(), data), ("✅ Entrada adicionada", d("2026-12-05")));
        assert_eq!(dados.receb[0].valor, Centavos(350_000));
        assert_eq!(pelo_ultimo(&dados, " salario ").map(|r| r.id.as_str()), Some("1"), "sem acento nem espaços");
        assert!(pelo_ultimo(&dados, "").is_none());

        let hoje = d("2026-12-10");
        dados.receb[0].marcar(Some(hoje));
        assert_eq!(mudar_dia(&mut dados.receb[0], "07/12/2026", hoje), Ok(true));
        assert_eq!((dados.receb[0].recebido_em(), dados.receb[0].data), (Some(d("2026-12-07")), d("2026-12-05")));
        assert_eq!(mudar_dia(&mut dados.receb[0], "07/12/2026", hoje), Ok(false));
        assert!(mudar_dia(&mut dados.receb[0], "11/12/2026", hoje).is_err(), "depois de hoje");
        let p = info_painel(&dados, &Id("1".into()), hoje).unwrap();
        assert_eq!((p.titulo.as_str(), p.situacao.as_str()), ("Salário", "✅ Recebido"));

        assert_eq!(duplicar(&mut dados, &Id("1".into()), Id("2".into())), Some(d("2027-01-05")));
        let copia = &dados.receb[1];
        assert_eq!((copia.recebido, copia.recebido_em()), (false, None), "a cópia volta a ser a receber");
        excluir(&mut dados, &Id("1".into()));
        assert_eq!(dados.receb.len(), 1);
    }
}
