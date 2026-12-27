//! Peças que as telas de lançamentos (contas a pagar, a receber…) usam igual.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, data_br, dia_no_mes};
use fc_core::entidades::{Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::pagamento::{Lugar, lugar};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::estado::{AppEstado, Estado};
use crate::{Principal, servicos};

thread_local! {
    /// A opção "Formato da data" (`cfg.fmtData`); quem muda é `usar_formato`, a cada atualização da tela.
    static FORMATO: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

pub fn usar_formato(x: &Extras) {
    let novo = x.get("fmtData").and_then(serde_json::Value::as_str).unwrap_or_default();
    FORMATO.with_borrow_mut(|f| novo.clone_into(f));
}

/// Uma data para ler num texto, no formato escolhido. Os campos de digitar usam sempre dd/mm/aaaa.
pub fn dia(d: NaiveDate) -> String {
    FORMATO.with_borrow(|f| data_br(d, f))
}

pub fn dia_e_hora(d: &chrono::DateTime<chrono::Local>) -> String {
    format!("{} às {}", dia(d.date_naive()), d.format("%H:%M"))
}

/// Como `dia`, para as colunas e listas estreitas: no formato por extenso, o mês sai abreviado.
pub fn dia_curto(d: NaiveDate) -> String {
    FORMATO.with_borrow(|f| data_br(d, if f == "longa" { "curta" } else { f }))
}

pub fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// As linhas novas de uma lista. Se são as mesmas (pela `chave`), só o conteúdo delas muda: recriá-las tiraria o
/// cursor do campo em que a pessoa acabou de clicar.
pub fn atualizar<T: Clone + PartialEq + 'static>(
    atual: &ModelRc<T>,
    novas: Vec<T>,
    chave: fn(&T) -> &SharedString,
) -> ModelRc<T> {
    let mesmas = !novas.is_empty()
        && atual.row_count() == novas.len()
        && atual.iter().zip(&novas).all(|(a, b)| chave(&a) == chave(b));
    if !mesmas {
        return modelo(novas);
    }
    for (i, n) in novas.into_iter().enumerate() {
        if atual.row_data(i).as_ref() != Some(&n) {
            atual.set_row_data(i, n);
        }
    }
    atual.clone()
}

/// Opções de uma lista de escolha: o `ComboBox` só mostra texto, então os emojis que têm ícone saem.
pub fn opcoes(v: Vec<SharedString>) -> ModelRc<SharedString> {
    modelo(v.into_iter().map(|t| crate::icones::separar(&t).1.into()).collect())
}

/// O texto escolhido numa lista que começa com `fixas` opções que não são itens ("Todos"). `None` nelas.
pub fn escolhido(opcoes: &slint::ModelRc<SharedString>, i: i32, fixas: usize) -> Option<String> {
    let i = usize::try_from(i).ok().filter(|i| *i >= fixas)?;
    slint::Model::row_data(opcoes, i).map(|t| t.to_string())
}

pub fn indice<T: PartialEq>(lista: &[T], x: &T) -> i32 {
    lista.iter().position(|y| y == x).and_then(|i| i32::try_from(i).ok()).unwrap_or(0)
}

pub fn pegar<T: Clone + Default>(lista: &[T], i: i32) -> T {
    usize::try_from(i).ok().and_then(|i| lista.get(i)).cloned().unwrap_or_default()
}

pub fn cor(c: u32) -> slint::Color {
    let [_, r, g, b] = c.to_be_bytes();
    slint::Color::from_rgb_u8(r, g, b)
}

/// Cor `#rrggbb` guardada nos dados, ou o cinza padrão.
pub fn cor_hex(hex: Option<&str>) -> slint::Color {
    cor(hex.and_then(crate::tema::hex).unwrap_or(0x64_748b))
}

/// `chipCat`: ícone e nome, e a cor da categoria.
pub fn rotulo_cat(d: &Dados, id: Option<&Id>) -> (String, slint::Color) {
    id.and_then(|id| d.cats.iter().find(|c| c.id == *id)).map_or_else(
        || ("Sem categoria".into(), cor(0x64_748b)),
        |c| (format!("{} {}", c.icone.as_deref().unwrap_or(""), c.nome).trim().to_owned(), cor_hex(c.cor.as_deref())),
    )
}

pub fn nome_banco(d: &Dados, id: Option<&Id>) -> String {
    id.and_then(|id| d.bancos.iter().find(|b| b.id == *id)).map_or_else(|| "—".into(), |b| b.nome.clone())
}

/// O banco de onde saiu, ou aonde entrou, o dinheiro, ou "Dinheiro"; `None` = ninguém disse.
#[must_use]
pub fn banco_ou_dinheiro(d: &Dados, banco: Option<&Id>, extras: &Extras) -> Option<String> {
    Some(match lugar(banco, extras)? {
        Lugar::Banco(b) => nome_banco(d, Some(&b)),
        Lugar::Dinheiro => "Dinheiro".into(),
    })
}

/// O mesmo dia no mês seguinte, para as cópias. O dia 31 que um mês curto encolheu fica guardado nos `extras` e volta
/// no próximo mês que o tem.
pub fn mes_seguinte(data: NaiveDate, extras: &mut Extras) -> NaiveDate {
    let m = AnoMes::de(data);
    let guardado = extras.remove("diaCheio").and_then(|v| u32::try_from(v.as_u64()?).ok());
    let dia = guardado.filter(|g| *g > data.day() && data.day() == m.dias()).unwrap_or(data.day());
    let novo = dia_no_mes(m.somar(1), dia);
    if novo.day() < dia {
        extras.insert("diaCheio".into(), dia.into());
    }
    novo
}

/// Bandeiras de cartão: a chave guardada em `cartao.bandeira`, o nome e a cor.
pub const BANDEIRAS: [(&str, &str, u32); 7] = [
    ("amex", "American Express", 0x25_57d6),
    ("diners", "Diners Club", 0x00_79be),
    ("elo", "Elo", 0x00_0000),
    ("hiper", "Hiper", 0xf3_7421),
    ("hipercard", "Hipercard", 0xb3_131b),
    ("mastercard", "Mastercard", 0xeb_001b),
    ("visa", "Visa", 0x14_34cb),
];

/// `SELOS_BANCO`: quem é o banco pelo nome (já em minúsculas), a cor do ícone, a cor da letra e a inicial.
type Selo = (fn(&str) -> bool, u32, u32, &'static str);
const SELOS: [Selo; 21] = [
    (|n| n.contains("nubank") || n.contains("nu pag"), 0x82_0ad1, 0xff_ffff, "N"),
    (|n| n.contains("itau") || n.contains("itaú"), 0xec_7000, 0xff_ffff, "I"),
    (|n| n.contains("bradesco"), 0xcc_092f, 0xff_ffff, "B"),
    (|n| n.contains("santander"), 0xec_0000, 0xff_ffff, "S"),
    (|n| n.contains("caixa") || n.contains("cef"), 0x00_5ca9, 0xff_ffff, "C"),
    (|n| n.contains("brasil") || palavras(n).any(|p| p == "bb"), 0xfc_f000, 0x00_38a8, "B"),
    (|n| palavras(n).any(|p| p.ends_with("inter")), 0xff_7a00, 0xff_ffff, "I"),
    (|n| n.contains("sicredi"), 0x3f_a110, 0xff_ffff, "S"),
    (|n| n.contains("sicoob"), 0x00_a091, 0xff_ffff, "S"),
    (|n| n.contains("c6"), 0x24_2424, 0xff_ffff, "C"),
    (|n| n.contains("picpay"), 0x21_c25e, 0xff_ffff, "P"),
    (|n| n.contains("mercado pago") || n.contains("mercadopago"), 0x00_b1ea, 0xff_ffff, "M"),
    (|n| n.contains("btg"), 0x0d_2b5e, 0xff_ffff, "B"),
    (|n| n.contains("banrisul"), 0x00_64b0, 0xff_ffff, "B"),
    (|n| n.contains("next"), 0x00_c853, 0xff_ffff, "N"),
    (|n| n.contains("pagbank") || n.contains("pagseguro"), 0x1b_b99a, 0xff_ffff, "P"),
    (|n| palavras(n).any(|p| p == "neon"), 0x0f_92ff, 0xff_ffff, "N"),
    (|n| palavras(n).any(|p| p == "stone"), 0x00_a868, 0xff_ffff, "S"),
    (|n| palavras(n).any(|p| p == "xp"), 0x1a_1a1a, 0xff_ffff, "X"),
    (|n| palavras(n).any(|p| p == "safra"), 0x00_003c, 0xff_ffff, "S"),
    (|n| n.contains("cresol"), 0x00_5c46, 0xff_ffff, "C"),
];

fn palavras(n: &str) -> impl Iterator<Item = &str> {
    n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty())
}

/// O banco conhecido por esse nome.
pub fn conhecido(nome: &str) -> Option<&'static Selo> {
    let n = nome.to_lowercase();
    SELOS.iter().find(|(e, ..)| e(&n))
}

/// `bolinhaBanco`: o ícone do banco (fundo, letra, inicial); desconhecido, a primeira letra do nome em cinza. Uma cor
/// escolhida pela pessoa vale por cima da do banco, com a letra branca.
pub fn selo(nome: &str, cor_escolhida: Option<&str>) -> (slint::Color, slint::Color, String) {
    let escolhida = cor_escolhida.and_then(crate::tema::hex);
    match conhecido(nome) {
        Some((_, fundo, letra, inicial)) => (
            cor(escolhida.unwrap_or(*fundo)),
            cor(if escolhida.is_some() { 0xff_ffff } else { *letra }),
            (*inicial).into(),
        ),
        None => (
            cor(escolhida.unwrap_or(0x64_748b)),
            cor(0xff_ffff),
            nome.trim().chars().next().map_or_else(|| "?".into(), |c| c.to_uppercase().collect()),
        ),
    }
}

/// A palavra mais comprida desses textos: a coluna nunca fica mais estreita que ela (como numa tabela HTML), e o
/// Slint não parte palavra no meio.
pub fn maior_palavra<'a>(textos: impl IntoIterator<Item = &'a str>) -> SharedString {
    textos.into_iter().flat_map(str::split_whitespace).max_by_key(|p| p.chars().count()).unwrap_or("").into()
}

/// Os bancos de uma lista de escolha: os abertos e o do próprio lançamento, mesmo encerrado (senão, ao salvar, o
/// lançamento ficaria sem banco).
pub fn bancos_para(d: &Dados, proprio: Option<&Id>) -> Vec<(Id, String)> {
    let encerrado = |b: &fc_core::entidades::Banco| b.encerrado == Some(true);
    d.bancos
        .iter()
        .filter(|b| !encerrado(b) || Some(&b.id) == proprio)
        .map(|b| (b.id.clone(), if encerrado(b) { format!("{} (encerrada)", b.nome) } else { b.nome.clone() }))
        .collect()
}

/// A lista de banco de um formulário; a primeira opção é nenhum.
pub fn lista_bancos(d: &Dados, proprio: Option<&Id>) -> (Vec<Option<Id>>, ModelRc<SharedString>) {
    let (ids, nomes): (Vec<_>, Vec<String>) = bancos_para(d, proprio).into_iter().unzip();
    (
        std::iter::once(None).chain(ids.into_iter().map(Some)).collect(),
        opcoes(std::iter::once("— nenhuma —".into()).chain(nomes.into_iter().map(Into::into)).collect()),
    )
}

/// Guarda a mudança e redesenha a tela aberta. Não conseguiu guardar: `servicos::salvou` avisa até dar certo. Se ela
/// mexeu num mês já fechado, pergunta se fica.
pub fn gravar(ui: &Principal, e: &mut AppEstado) {
    let antes = e.sessao.as_ref().and_then(|s| {
        mes_fechado_mexido(s.gravado(), &e.dados).map(|m| (m, s.gravado().clone(), s.perfil().to_owned()))
    });
    gravar_sem_perguntar(ui, e);
    let Some((m, copia, perfil)) = antes else { return };
    let fraca = ui.as_weak();
    servicos::escolher(
        ui,
        &format!(
            "🔒 {} de {} já está fechado, e esta mudança alterou os lançamentos desse mês. O relatório que você guardou não vai mais bater.",
            fc_core::data::MESES_LONGOS[m.mes as usize - 1],
            m.ano
        ),
        ("Manter a mudança", || {}),
        ("Desfazer", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let est = crate::acesso::tela::estado();
            let mut e = est.borrow_mut();
            if e.sessao.as_ref().is_some_and(|s| s.perfil() == perfil) {
                e.dados = copia;
                gravar_sem_perguntar(&ui, &mut e);
                servicos::avisar(&ui, "↩️ Desfeito: o mês fechado ficou como estava");
            }
        }),
    );
}

/// Como `gravar`, para o que troca tudo de uma vez (receber do tablet, apagar os dados) ou desfaz.
pub fn gravar_sem_perguntar(ui: &Principal, e: &mut AppEstado) {
    e.mexeu();
    // o "Desfazer" volta tudo como estava antes: depois de outra mudança, levaria ela junto
    servicos::sem_volta(ui);
    fc_core::regras::lancamentos::em_ordem(&mut e.dados);
    servicos::salvou(ui, e.salvar().err().as_ref());
    crate::mostrar(ui, e);
}

/// O primeiro mês fechado cujas contas ou entradas mudaram entre `antes` e `agora`.
fn mes_fechado_mexido(antes: &Dados, agora: &Dados) -> Option<AnoMes> {
    let fechados = |d: &Dados| d.cfg.extras.get("fechados").and_then(serde_json::Value::as_object).cloned();
    let (era, continua) = (fechados(antes)?, fechados(agora)?);
    let mes = |d: &Dados, data| fc_core::regras::analises::mes_de(&d.cfg, data).to_string();
    era.keys()
        .filter(|k| continua.contains_key(*k))
        .find(|k| {
            let contas = |d: &Dados| d.contas.iter().filter(|c| mes(d, c.venc) == **k).cloned().collect::<Vec<_>>();
            let receb = |d: &Dados| d.receb.iter().filter(|r| mes(d, r.data) == **k).cloned().collect::<Vec<_>>();
            contas(antes) != contas(agora) || receb(antes) != receb(agora)
        })?
        .parse()
        .ok()
}

/// Pergunta antes de excluir. Com "Perguntar antes de excluir" desligado, exclui na hora e oferece "Desfazer".
pub fn confirmar_exclusao(ui: &Principal, texto: &str, excluir: impl FnOnce() + 'static) {
    let est = crate::acesso::tela::estado();
    let perguntar = est.try_borrow().map_or(true, |e| {
        e.dados.cfg.extras.get(super::config::PERGUNTAR_EXCLUIR).and_then(serde_json::Value::as_bool).unwrap_or(true)
    });
    if perguntar {
        return servicos::confirmar(ui, texto, excluir);
    }
    let fraca = ui.as_weak();
    // na próxima volta: quem chamou ainda pode estar com os dados emprestados
    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let copia = est.borrow().dados.clone();
        excluir();
        if est.borrow().dados == copia {
            return;
        }
        let aviso = ui.get_aviso();
        servicos::avisar_com(&ui, &aviso, servicos::DESFAZER, move || {
            if let Some(ui) = fraca.upgrade() {
                let mut e = est.borrow_mut();
                e.dados = copia;
                gravar_sem_perguntar(&ui, &mut e);
                servicos::avisar(&ui, "↩️ Desfeito");
            }
        });
    });
}

/// Faz uma mudança com "Desfazer" no aviso (volta os dados como estavam). `false` = não havia o que mudar.
pub fn com_desfazer(
    ui: &Principal,
    estado: &Estado,
    acao: impl FnOnce(&mut Dados, NaiveDate) -> Option<String>,
) -> bool {
    let mut e = estado.borrow_mut();
    let (hoje, copia) = (e.hoje, e.dados.clone());
    let Some(aviso) = acao(&mut e.dados, hoje) else { return false };
    gravar(ui, &mut e);
    let (fraca, est) = (ui.as_weak(), estado.clone());
    servicos::avisar_com(ui, &aviso, servicos::DESFAZER, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.dados = copia;
        gravar_sem_perguntar(&ui, &mut e);
        servicos::avisar(&ui, "↩️ Desfeito");
    });
    true
}

/// Liga um callback sem argumento a `f(ui, estado)`.
pub fn com(ui: &Principal, estado: &Estado, f: fn(&Principal, &mut AppEstado)) -> impl Fn() + 'static {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    move || {
        if let Some(ui) = fraca.upgrade() {
            f(&ui, &mut est.borrow_mut());
        }
    }
}

/// Liga um callback que recebe o id de um lançamento.
pub fn com_id(
    ui: &Principal,
    estado: &Estado,
    f: fn(&Principal, &mut AppEstado, Id),
) -> impl Fn(SharedString) + 'static {
    let (fraca, est) = (ui.as_weak(), estado.clone());
    move |id: SharedString| {
        if let Some(ui) = fraca.upgrade() {
            f(&ui, &mut est.borrow_mut(), Id(id.to_string()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_datas_seguem_o_formato_escolhido() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let mut x = Extras::new();
        assert_eq!(dia(d), "21/12/2026");
        x.insert("fmtData".into(), "longa".into());
        usar_formato(&x);
        assert_eq!((dia(d).as_str(), dia_curto(d).as_str()), ("21 de dezembro de 2026", "21/dez/2026"));
        usar_formato(&Extras::new());
        assert_eq!(dia(d), "21/12/2026");
    }

    #[test]
    fn selo_dos_bancos() {
        use super::{cor, selo};
        assert_eq!(selo("Nubank", None), (cor(0x82_0ad1), cor(0xff_ffff), "N".into()));
        assert_eq!(selo("Banco do Brasil", None), selo("BB", None));
        assert_eq!(selo("Conta do Banco Inter", None).2, "I", "a inicial do banco, não a da conta");
        assert_eq!(selo("Internacional", None).0, cor(0x64_748b), "inter só como palavra");
        assert_eq!(selo("Experiência", None).0, cor(0x64_748b), "xp só como palavra");
        assert_eq!(selo("Itaú", Some("#00b894")), (cor(0x00_b894), cor(0xff_ffff), "I".into()));
        assert_eq!(selo("  minha cooperativa", None).2, "M");
    }

    #[test]
    fn mesmas_linhas_continuam_no_mesmo_modelo() {
        use slint::{Model, SharedString};
        let l = |v: &[(&str, i32)]| v.iter().map(|(t, n)| (SharedString::from(*t), *n)).collect::<Vec<_>>();
        let a = super::modelo(l(&[("a", 1), ("b", 2)]));
        let b = super::atualizar(&a, l(&[("a", 1), ("b", 3)]), |x| &x.0);
        assert!(a == b && a.row_data(1).unwrap().1 == 3);
        assert!(a != super::atualizar(&a, l(&[("b", 3)]), |x| &x.0), "saiu uma linha: refaz");
    }

    #[test]
    fn maior_palavra_de_varios_textos() {
        assert_eq!(super::maior_palavra(["Consultoria — projeto", "Nubank", ""]), "Consultoria");
        assert_eq!(super::maior_palavra(std::iter::empty()), "");
    }
}
