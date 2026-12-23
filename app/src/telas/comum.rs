//! Peças que as telas de lançamentos (contas a pagar, a receber…) usam igual.

use fc_core::entidades::Dados;
use fc_core::id::Id;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::estado::{AppEstado, Estado};
use crate::{Principal, servicos};

pub fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

/// Opções de uma lista de escolha: o `ComboBox` só mostra texto, então os emojis que têm ícone saem.
pub fn opcoes(v: Vec<SharedString>) -> ModelRc<SharedString> {
    modelo(v.into_iter().map(|t| crate::icones::separar(&t).1.into()).collect())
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

/// `SELOS_BANCO`: quem é o banco pelo nome (já em minúsculas), a cor do selo, a cor da sigla e a sigla.
type Selo = (fn(&str) -> bool, u32, u32, &'static str);
const SELOS: [Selo; 16] = [
    (|n| n.contains("nubank") || n.contains("nu pag"), 0x82_0ad1, 0xff_ffff, "nu"),
    (|n| n.contains("itau") || n.contains("itaú"), 0xec_7000, 0xff_ffff, "itaú"),
    (|n| n.contains("bradesco"), 0xcc_092f, 0xff_ffff, "brad"),
    (|n| n.contains("santander"), 0xec_0000, 0xff_ffff, "sant"),
    (|n| n.contains("caixa") || n.contains("cef"), 0x00_5ca9, 0xff_ffff, "caixa"),
    (|n| n.contains("brasil") || palavras(n).any(|p| p == "bb"), 0xfc_f000, 0x00_38a8, "bb"),
    (|n| palavras(n).any(|p| p.ends_with("inter")), 0xff_7a00, 0xff_ffff, "inter"),
    (|n| n.contains("sicredi"), 0x3f_a110, 0xff_ffff, "sicr"),
    (|n| n.contains("sicoob"), 0x00_a091, 0xff_ffff, "scb"),
    (|n| n.contains("c6"), 0x24_2424, 0xff_ffff, "C6"),
    (|n| n.contains("picpay"), 0x21_c25e, 0xff_ffff, "pic"),
    (|n| n.contains("mercado pago") || n.contains("mercadopago"), 0x00_b1ea, 0xff_ffff, "mp"),
    (|n| n.contains("btg"), 0x0d_2b5e, 0xff_ffff, "btg"),
    (|n| n.contains("banrisul"), 0x00_64b0, 0xff_ffff, "bnr"),
    (|n| n.contains("next"), 0x00_c853, 0xff_ffff, "next"),
    (|n| n.contains("pagbank") || n.contains("pagseguro"), 0x1b_b99a, 0xff_ffff, "pag"),
];

fn palavras(n: &str) -> impl Iterator<Item = &str> {
    n.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty())
}

/// `bolinhaBanco`: o selo do banco conhecido (fundo, letra, sigla) ou a bolinha com a inicial. Uma cor escolhida pela
/// pessoa vale por cima da do banco, com a letra branca.
/// A cor do selo do banco conhecido por esse nome (`SELOS_BANCO`).
pub fn cor_conhecida(nome: &str) -> Option<u32> {
    let n = nome.to_lowercase();
    SELOS.iter().find(|(e, ..)| e(&n)).map(|s| s.1)
}

pub fn selo(nome: &str, cor_escolhida: Option<&str>) -> (slint::Color, slint::Color, String) {
    let n = nome.to_lowercase();
    let escolhida = cor_escolhida.and_then(crate::tema::hex);
    match SELOS.iter().find(|(e, ..)| e(&n)) {
        Some((_, fundo, letra, sigla)) => (
            cor(escolhida.unwrap_or(*fundo)),
            cor(if escolhida.is_some() { 0xff_ffff } else { *letra }),
            (*sigla).into(),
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

/// `soltarExtrato`: a linha do extrato conciliada com o lançamento apagado volta a ficar solta.
pub fn soltar_extrato(d: &mut Dados, id: &Id) {
    for l in &mut d.extrato {
        if l.conc.as_ref().is_some_and(|c| c.id == *id) {
            l.conc = None;
        }
    }
}

/// Guarda a mudança e redesenha a tela aberta.
pub fn gravar(ui: &Principal, e: &mut AppEstado) {
    e.mexeu();
    if let Err(erro) = e.salvar() {
        servicos::avisar(ui, &erro.0);
    }
    crate::mostrar(ui, e);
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
    #[test]
    fn selo_dos_bancos() {
        use super::{cor, selo};
        assert_eq!(selo("Nubank", None), (cor(0x82_0ad1), cor(0xff_ffff), "nu".into()));
        assert_eq!(selo("Banco do Brasil", None).2, "bb");
        assert_eq!(selo("BB", None).2, "bb");
        assert_eq!(selo("Banco Inter", None).2, "inter");
        assert_eq!(selo("Internacional", None).2, "I", "inter só como palavra");
        assert_eq!(selo("Itaú", Some("#00b894")), (cor(0x00_b894), cor(0xff_ffff), "itaú".into()));
        assert_eq!(selo("  minha cooperativa", None).2, "M");
    }

    #[test]
    fn maior_palavra_de_varios_textos() {
        assert_eq!(super::maior_palavra(["Consultoria — projeto", "Nubank", ""]), "Consultoria");
        assert_eq!(super::maior_palavra(std::iter::empty()), "");
    }
}
