//! Peças que as telas de lançamentos (contas a pagar, a receber…) usam igual.

use fc_core::entidades::Dados;
use fc_core::id::Id;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::estado::{AppEstado, Estado};
use crate::{Principal, servicos};

pub fn modelo<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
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
    fn maior_palavra_de_varios_textos() {
        assert_eq!(super::maior_palavra(["Consultoria — projeto", "Nubank", ""]), "Consultoria");
        assert_eq!(super::maior_palavra(std::iter::empty()), "");
    }
}
