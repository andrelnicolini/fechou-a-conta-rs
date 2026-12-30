//! Peças que as telas de lançamentos (contas a pagar, a receber…) usam igual.

use std::cell::RefCell;

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, dia_no_mes};
use fc_core::entidades::{Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::pagamento::{Lugar, lugar};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::estado::{AppEstado, Estado};
use crate::{Principal, Selos, servicos};

pub use fc_core::data::data_br as dia;

/// O nome do mês no começo de uma frase ou de uma linha: "Dezembro".
pub fn mes_maiusculo(mes: u32) -> String {
    let nome = fc_core::data::MESES_LONGOS[mes as usize - 1];
    format!("{}{}", nome[..1].to_uppercase(), &nome[1..])
}

/// "1 conta vencida", "3 contas vencidas".
pub fn quantas(n: usize, uma: &str, varias: &str) -> String {
    format!("{n} {}", if n == 1 { uma } else { varias })
}

/// "Domingo, 27/12/2026".
pub fn dia_da_semana(d: NaiveDate) -> String {
    const SEMANA: [&str; 7] =
        ["Segunda-feira", "Terça-feira", "Quarta-feira", "Quinta-feira", "Sexta-feira", "Sábado", "Domingo"];
    format!("{}, {}", SEMANA[d.weekday().num_days_from_monday() as usize], dia(d))
}

pub fn dia_e_hora(d: &chrono::DateTime<chrono::Local>) -> String {
    format!("{} às {}", dia(d.date_naive()), d.format("%H:%M"))
}

/// A cor de um valor: 1 é dinheiro que entra (verde), 2 é o que sai (vermelho), 0 é nenhum dos dois.
pub fn entra_ou_sai(v: fc_core::dinheiro::Centavos) -> i32 {
    match v.0.signum() {
        1 => 1,
        -1 => 2,
        _ => 0,
    }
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

/// `SELOS_BANCO`: quem é o banco pelo nome (já em minúsculas), a cor do ícone, a cor do desenho e o símbolo dele (chave de
/// `icones_dados::MAPA`: um desenho nosso, que lembra o banco sem copiar o logotipo).
type Selo = (fn(&str) -> bool, u32, u32, &'static str);
const SELOS: [Selo; 23] = [
    (|n| n.contains("nubank") || n.contains("nu pag"), 0x82_0ad1, 0xff_ffff, "b-arco"),
    (|n| n.contains("itau") || n.contains("itaú"), 0xec_7000, 0xff_ffff, "b-pedras"),
    (|n| n.contains("bradesco"), 0xcc_092f, 0xff_ffff, "🌳"),
    (|n| n.contains("santander"), 0xec_0000, 0xff_ffff, "🔥"),
    (|n| n.contains("caixa") || n.contains("cef"), 0x00_5ca9, 0xff_ffff, "📦"),
    (|n| n.contains("brasil") || palavras(n).any(|p| p == "bb"), 0xfc_f000, 0x00_38a8, "b-losango"),
    (|n| palavras(n).any(|p| p.ends_with("inter")), 0xff_7a00, 0xff_ffff, "b-infinito"),
    (|n| n.contains("sicredi"), 0x3f_a110, 0xff_ffff, "b-broto"),
    (|n| n.contains("sicoob"), 0x00_a091, 0xff_ffff, "b-trevo"),
    (|n| n.contains("c6"), 0x24_2424, 0xff_ffff, "b-hexagono"),
    (|n| n.contains("picpay"), 0x21_c25e, 0xff_ffff, "💬"),
    (|n| n.contains("mercado pago") || n.contains("mercadopago"), 0x00_b1ea, 0xff_ffff, "🤝"),
    (|n| n.contains("btg"), 0x0d_2b5e, 0xff_ffff, "📈"),
    (|n| n.contains("banrisul"), 0x00_64b0, 0xff_ffff, "b-cuia"),
    (|n| n.contains("next"), 0x00_c853, 0xff_ffff, "b-avanco"),
    (|n| n.contains("pagbank") || n.contains("pagseguro"), 0x1b_b99a, 0xff_ffff, "🪙"),
    (|n| palavras(n).any(|p| p == "neon"), 0x0f_92ff, 0xff_ffff, "⚡"),
    (|n| palavras(n).any(|p| p == "stone"), 0x00_a868, 0xff_ffff, "💎"),
    (|n| palavras(n).any(|p| p == "xp"), 0x1a_1a1a, 0xff_ffff, "🚀"),
    (|n| palavras(n).any(|p| p == "safra"), 0x00_003c, 0xff_ffff, "b-trigo"),
    (|n| n.contains("cresol"), 0x00_5c46, 0xff_ffff, "☀️"),
    (|n| n.contains("shopee"), 0xee_4d2d, 0xff_ffff, "🛍️"),
    (|n| n.contains("emana"), 0xf5_7c00, 0xff_ffff, "🌿"),
];

fn palavras(n: &str) -> impl Iterator<Item = &str> {
    n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty())
}

/// O banco conhecido por esse nome.
pub fn conhecido(nome: &str) -> Option<&'static Selo> {
    let n = nome.to_lowercase();
    SELOS.iter().find(|(e, ..)| e(&n))
}

/// Os símbolos que a pessoa pode escolher para uma conta: os dos bancos e mais alguns.
pub const SIMBOLOS: [&str; 32] = [
    "b-arco",
    "b-pedras",
    "b-losango",
    "b-infinito",
    "b-broto",
    "b-trevo",
    "b-hexagono",
    "b-cuia",
    "b-avanco",
    "b-trigo",
    "🌳",
    "🔥",
    "📦",
    "💬",
    "🤝",
    "📈",
    "🪙",
    "⚡",
    "💎",
    "🚀",
    "☀️",
    "🛍️",
    "🌿",
    "🏦",
    "💳",
    "💰",
    "🐷",
    "💼",
    "🏠",
    "⭐",
    "❤️",
    "👑",
];

/// A cor do desenho que se lê por cima de `fundo`: branco, ou quase preto nas cores claras.
pub fn tinta(fundo: u32) -> u32 {
    let [_, r, g, b] = fundo.to_be_bytes().map(u32::from);
    if r * 299 + g * 587 + b * 114 > 175_000 { 0x1f_2937 } else { 0xff_ffff }
}

/// Fundo, tinta e o desenho (ou a inicial) do ícone de um banco ou cartão.
pub type DesenhoSelo = (slint::Color, slint::Color, String);

/// `bolinhaBanco`: o ícone do banco (fundo, cor do desenho, símbolo); desconhecido, a primeira letra do nome em cinza. A
/// cor e o símbolo escolhidos pela pessoa valem por cima dos do banco.
pub fn selo(nome: &str, cor_escolhida: Option<&str>, simbolo: Option<&str>) -> DesenhoSelo {
    let (banco, escolhida) = (conhecido(nome), cor_escolhida.and_then(crate::tema::hex));
    let fundo = escolhida.or(banco.map(|b| b.1)).unwrap_or(0x64_748b);
    let letra = banco.filter(|_| escolhida.is_none()).map_or_else(|| tinta(fundo), |b| b.2);
    let desenho = simbolo.filter(|s| !crate::icones::nome(s).is_empty()).or(banco.map(|b| b.3));
    let inicial = || nome.trim().chars().next().map_or_else(|| "?".into(), |c| c.to_uppercase().collect());
    (cor(fundo), cor(letra), desenho.map_or_else(inicial, str::to_owned))
}

/// O ícone de uma conta cadastrada.
pub fn selo_banco(b: &fc_core::entidades::Banco) -> DesenhoSelo {
    selo(&b.nome, b.cor.as_deref(), b.extras.get("simbolo").and_then(serde_json::Value::as_str))
}

/// O mesmo ícone, para o PDF do mês.
pub fn selo_pdf(b: &fc_core::entidades::Banco) -> fc_report::pdf::Selo {
    let hex = |c: slint::Color| format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue());
    let (fundo, tinta, texto) = selo_banco(b);
    let svg = crate::icones::svg(&texto, &hex(tinta));
    let letra = if svg.is_empty() { texto } else { String::new() };
    fc_report::pdf::Selo { cor: hex(fundo), tinta: hex(tinta), letra, svg }
}

thread_local! {
    /// O ícone de cada conta e cartão pelo nome, para as listas que só têm o nome (`Selos` em ui/comum.slint).
    static SELOS_NOMES: RefCell<Vec<(String, DesenhoSelo)>> = const { RefCell::new(Vec::new()) };
}

/// A conta ou o cartão que um texto cita: o nome sozinho, "Nubank (encerrada)" ou "💳 Fatura Nubank (DEZ/26)".
fn selo_do_texto(t: &str) -> Option<DesenhoSelo> {
    let achar = |n: &str| SELOS_NOMES.with_borrow(|l| l.iter().find(|x| x.0 == n).map(|x| x.1.clone()));
    achar(t).or_else(|| achar(t.strip_suffix(" (encerrada)")?)).or_else(|| {
        let fatura = t.strip_prefix("💳 Fatura ")?;
        achar(&format!("💳{}", fatura.rsplit_once(" (").map_or(fatura, |x| x.0)))
    })
}

/// Atualiza os ícones quando muda uma conta ou um cartão.
pub fn mostrar_selos(ui: &Principal, d: &Dados) {
    let contas = d.bancos.iter().map(|b| (b.nome.clone(), selo_banco(b)));
    let cartoes = |marca: &'static str| {
        d.cartoes.iter().map(move |c| (format!("{marca}{}", c.nome), super::cartoes::selo_cartao(d, c)))
    };
    let novos: Vec<_> = contas.chain(cartoes("")).chain(cartoes("💳")).collect();
    if SELOS_NOMES.with_borrow(|l| *l != novos) {
        SELOS_NOMES.set(novos);
        let s = ui.global::<Selos>();
        s.set_versao(s.get_versao().wrapping_add(1));
    }
}

pub fn ligar_selos(ui: &Principal) {
    let s = ui.global::<Selos>();
    s.on_fundo(|t, _| selo_do_texto(&t).unwrap_or_default().0);
    s.on_letra(|t, _| selo_do_texto(&t).unwrap_or_default().1);
    s.on_simbolo(|t, _| selo_do_texto(&t).unwrap_or_default().2.into());
    s.on_hex(|c| format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue()).into());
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
            mes_maiusculo(m.mes),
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
    fn a_data_do_topo() {
        assert_eq!(dia_da_semana(NaiveDate::from_ymd_opt(2026, 12, 27).unwrap()), "Domingo, 27/12/2026");
        assert_eq!(dia_da_semana(NaiveDate::from_ymd_opt(2027, 1, 2).unwrap()), "Sábado, 02/01/2027");
    }

    #[test]
    fn selo_dos_bancos() {
        let selo = |n: &str, c| selo(n, c, None);
        assert_eq!(selo("Nubank", None), (cor(0x82_0ad1), cor(0xff_ffff), "b-arco".into()));
        assert_eq!(selo("Banco do Brasil", None), selo("BB", None));
        assert_eq!(selo("Conta do Banco Inter", None).2, "b-infinito");
        assert_eq!(selo("Internacional", None).0, cor(0x64_748b), "inter só como palavra");
        assert_eq!(selo("Experiência", None).0, cor(0x64_748b), "xp só como palavra");
        assert_eq!(selo("Itaú", Some("#00b894")), (cor(0x00_b894), cor(0xff_ffff), "b-pedras".into()));
        assert_eq!(selo("Itaú", Some("#fff3b0")).1, cor(0x1f_2937), "sobre uma cor clara o desenho é escuro");
        assert_eq!(selo("  minha cooperativa", None).2, "M");
        assert_eq!(super::selo("Itaú", None, Some("🚀")).2, "🚀", "o que a pessoa escolheu");
        assert_eq!(super::selo("Itaú", None, Some("xyz")).2, "b-pedras", "um que não existe não vale");
        assert!(SELOS.iter().map(|s| s.3).chain(SIMBOLOS).all(|s| !crate::icones::nome(s).is_empty()), "sem desenho");
        assert!(SELOS.iter().all(|s| SIMBOLOS.contains(&s.3)), "todo símbolo de banco se pode escolher");
    }

    #[test]
    fn selo_pelo_texto_da_lista() {
        SELOS_NOMES
            .set(vec![("Nubank".into(), selo("Nubank", None, None)), ("💳Roxo".into(), selo("Itaú", None, None))]);
        let s = |t: &str| selo_do_texto(t).map(|x| x.2);
        assert_eq!(s("Nubank (encerrada)").as_deref(), Some("b-arco"));
        assert_eq!(s("💳 Fatura Roxo (DEZ/26)").as_deref(), Some("b-pedras"));
        assert_eq!((s("— escolher —"), s("Dinheiro")), (None, None));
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
