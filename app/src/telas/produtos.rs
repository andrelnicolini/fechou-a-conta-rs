//! A aba "Meus Produtos" (Minhas Vendas): o que a pessoa tem para vender, em lista ou vitrine, e as vendas do mês.
//! As contas ficam em `fc_core::regras::produtos`; a foto é um arquivo do perfil, como os comprovantes.

use std::cell::RefCell;
use std::collections::HashMap;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::no_mes;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::lancamentos::banco_padrao;
use fc_core::regras::produtos::{
    self as regras, Anuncio, Destino, Dinheiro, Produto, Venda, dinheiro, produtos, salvar, vender,
};
use slint::{ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use super::compras::card;
use super::comum::{
    com, com_desfazer, com_id, confirmar_exclusao, cor_hex, gravar, indice, lista_bancos, mes_maiusculo, modelo,
    opcoes, pegar, quantas,
};
use super::contas::ler_data;
use super::detalhe;
use super::receb::rotulo_fonte;
use crate::acesso::novo_id;
use crate::estado::{AppEstado, Estado};
use crate::{AnuncioForm, AnuncioPr, Pr, Principal, ProdutoPr, Resumo, VendaPr, arquivos, servicos};

/// Nome, ícone e cor de cada tipo.
const TIPOS: [(&str, &str, &str); 6] = [
    ("Artesanato", "🎨", "#db2777"),
    ("Eletrônico", "📱", "#2563eb"),
    ("Item único", "💎", "#7c3aed"),
    ("Livro", "📖", "#16a34a"),
    ("Roupa", "👕", "#ea580c"),
    ("Outro", "📦", "#64748b"),
];
const LIVRO: &str = "Livro";
const ESTADOS: [&str; 4] = ["", "Novo", "Seminovo", "Usado"];
const SEM_PLATAFORMA: &str = "Sem plataforma";
/// A escolha entre lista e vitrine, em `cfg.extras`.
const VITRINE: &str = "produtosVitrine";
/// O maior lado da foto guardada: chega para a vitrine sem pesar no perfil.
const LADO_FOTO: u32 = 480;

thread_local! {
    /// As fotos já abertas, pelo id do arquivo (`None` = não está neste aparelho).
    static FOTOS: RefCell<HashMap<String, Option<Image>>> = RefCell::default();
    static FORM: RefCell<Form> = RefCell::default();
}

/// O que o formulário aberto não mostra na tela.
#[derive(Default)]
struct Form {
    foto: Option<String>,
    /// A foto escolhida agora, ainda não guardada.
    nova: Option<Vec<u8>>,
    vendendo: String,
}

fn tipos() -> [&'static str; TIPOS.len()] {
    TIPOS.map(|t| t.0)
}

/// As plataformas do cadastro de fontes; a primeira é nenhuma.
fn ondes(d: &Dados) -> Vec<String> {
    std::iter::once(String::new()).chain(d.plats.iter().map(|p| p.nome.clone())).collect()
}

fn nomes(l: impl IntoIterator<Item = String>) -> slint::ModelRc<SharedString> {
    opcoes(l.into_iter().map(SharedString::from).collect())
}

fn vitrine(d: &Dados) -> bool {
    d.cfg.extras.get(VITRINE).and_then(serde_json::Value::as_bool) == Some(true)
}

/// Reduz a imagem e a guarda em JPEG. `None` se o arquivo não é uma imagem que dá para abrir.
fn reduzir(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let img = if img.width().max(img.height()) > LADO_FOTO { img.thumbnail(LADO_FOTO, LADO_FOTO) } else { img };
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85).encode_image(&img.to_rgb8()).ok()?;
    Some(jpg)
}

fn imagem(bytes: &[u8]) -> Option<Image> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h)))
}

fn foto(e: &AppEstado, id: Option<&String>) -> Option<Image> {
    let id = id?;
    FOTOS.with_borrow_mut(|f| {
        f.entry(id.clone()).or_insert_with(|| imagem(&e.sessao.as_ref()?.ler_anexo(id).ok().flatten()?)).clone()
    })
}

fn linha(d: &Dados, p: &Produto, foto: Option<Image>) -> ProdutoPr {
    let (tipo, icone, cor) = TIPOS.iter().find(|t| t.0 == p.tipo).copied().unwrap_or(TIPOS[TIPOS.len() - 1]);
    let sub = [&p.autor, &p.editora, &p.ano, &p.estado].into_iter().filter(|t| !t.is_empty()).cloned();
    let anuncios = p.anuncios.iter().map(|a| AnuncioPr {
        nome: if a.onde.is_empty() { "Anúncio".into() } else { rotulo_fonte(d, Some(&a.onde)).0.into() },
        link: a.link.as_str().into(),
    });
    ProdutoPr {
        id: p.id.as_str().into(),
        nome: p.nome.as_str().into(),
        sub: sub.collect::<Vec<_>>().join(" · ").into(),
        tipo: tipo.into(),
        tipo_icone: icone.into(),
        tipo_cor: cor_hex(Some(cor)),
        anuncios: modelo(anuncios.collect()),
        qtd: p.qtd.map_or_else(|| "Sob demanda".to_owned(), |q| q.to_string()).into(),
        preco: p.preco.to_string().into(),
        sit: if p.reservado { 3 } else { 0 },
        sit_texto: if p.reservado { "Reservado" } else { "À venda" }.into(),
        tem_foto: foto.is_some(),
        foto: foto.unwrap_or_default(),
    }
}

fn linha_venda(d: &Dados, p: &Produto, v: &Venda, hoje: NaiveDate) -> VendaPr {
    let (sit, texto, prazo, botao) = match dinheiro(d, v) {
        Dinheiro::NoBanco => (1, "No banco", String::new(), 0),
        Dinheiro::Sacado => (1, "Sacado", String::new(), 3),
        Dinheiro::NaPlataforma => (0, "Na plataforma", String::new(), 2),
        Dinheiro::AReceber(dia) if dia < hoje => (2, "Atrasado", format!("era até {}", data_br(dia)), 1),
        Dinheiro::AReceber(dia) => (0, "Falta receber", format!("até {}", data_br(dia)), 1),
        Dinheiro::SemEntrada => (3, "Sem entrada", "excluída em Meu Movimento".into(), 0),
    };
    let sobrou = v.sobrou();
    VendaPr {
        id: v.id.as_str().into(),
        produto_id: p.id.as_str().into(),
        produto: if v.qtd > 1 { format!("{} (×{})", p.nome, v.qtd) } else { p.nome.clone() }.into(),
        data: data_br(v.data).into(),
        onde: if v.onde.is_empty() { "Direto".into() } else { rotulo_fonte(d, Some(&v.onde)).0.into() },
        valor: v.valor.to_string().into(),
        descontos: (v.taxa + v.frete).to_string().into(),
        sobrou: sobrou.to_string().into(),
        negativo: sobrou.0 < 0,
        sit,
        sit_texto: texto.into(),
        prazo: prazo.into(),
        botao,
    }
}

/// O que está escolhido nos filtros.
#[derive(Default)]
struct Filtro {
    busca: String,
    tipo: Option<&'static str>,
    onde: Option<String>,
    reservado: Option<bool>,
}

impl Filtro {
    fn acha(&self, p: &Produto) -> bool {
        let tudo = sem_acento(&[p.nome.as_str(), &p.autor, &p.editora, &p.isbn, &p.obs].join(" "));
        sem_acento(&self.busca).split_whitespace().all(|t| tudo.contains(t))
    }

    fn mostra(&self, p: &Produto) -> bool {
        p.tem()
            && self.acha(p)
            && self.tipo.is_none_or(|t| p.tipo == t)
            && self.reservado.is_none_or(|r| p.reservado == r)
            && self.onde.as_ref().is_none_or(|o| p.anuncios.iter().any(|a| a.onde == *o))
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let pr = ui.global::<Pr>();
    let ondes = ondes(d);
    let f = Filtro {
        busca: pr.get_busca().trim().to_owned(),
        tipo: usize::try_from(pr.get_f_tipo() - 1).ok().and_then(|i| tipos().get(i).copied()),
        onde: (pr.get_f_onde() > 0).then(|| pegar(&ondes, pr.get_f_onde())),
        reservado: match pr.get_f_sit() {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        },
    };
    let l = produtos(d);
    let com_fotos = vitrine(d);
    pr.set_vitrine(com_fotos);
    let na_tela = l.iter().filter(|p| f.mostra(p));
    let na_tela = na_tela.map(|p| linha(d, p, com_fotos.then(|| foto(e, p.foto.as_ref())).flatten()));
    let na_tela: Vec<ProdutoPr> = na_tela.collect();
    pr.set_vazio(
        match (na_tela.is_empty(), l.iter().any(Produto::tem)) {
            (false, _) => "",
            (true, true) => "Nenhum produto com esses filtros.",
            (true, false) => "Nada para vender ainda. Clique em “Novo produto”, no alto da tela.",
        }
        .into(),
    );
    pr.set_produtos(modelo(na_tela));

    // com uma busca, as vendas são as de todos os meses
    let mes = format!("{} de {}", mes_maiusculo(e.mes.mes), e.mes.ano);
    let todas = || l.iter().flat_map(|p| p.vendas.iter().map(move |v| (p, v)));
    let do_mes: Vec<_> = todas().filter(|x| no_mes(&d.cfg, x.1.data, e.mes)).collect();
    let mut vendas = if f.busca.is_empty() { do_mes.clone() } else { todas().filter(|x| f.acha(x.0)).collect() };
    vendas.sort_by_key(|x| std::cmp::Reverse(x.1.data));
    let titulo =
        if f.busca.is_empty() { format!("Vendidos em {mes}") } else { "Vendas encontradas, de todos os meses".into() };
    let soma = |l: &[(&Produto, &Venda)], f: fn(&Venda) -> Centavos| l.iter().map(|x| f(x.1)).sum::<Centavos>();
    pr.set_vendas_titulo(titulo.into());
    pr.set_total_valor(soma(&vendas, |v| v.valor).to_string().into());
    let sobrou = soma(&vendas, Venda::sobrou);
    pr.set_total_sobrou(sobrou.to_string().into());
    pr.set_total_negativo(sobrou.0 < 0);
    pr.set_vendas(modelo(vendas.into_iter().map(|(p, v)| linha_venda(d, p, v, e.hoje)).collect()));

    let falta: Vec<_> = todas().filter(|x| falta_cair(d, x.1)).collect();
    let a_venda = l.iter().filter(|p| p.tem());
    let anunciado: Centavos = a_venda.clone().map(|p| Centavos(p.preco.0 * i64::from(p.qtd.unwrap_or(1)))).sum();
    let abre = |c: Resumo, tipo: &str, periodo: String| Resumo { abre: detalhe::chave(tipo, periodo, ""), ..c };
    let vendi = quantas(do_mes.len(), "venda", "vendas");
    let sobrou = soma(&do_mes, Venda::sobrou);
    let tom = if sobrou.0 < 0 { 2 } else { 1 };
    pr.set_cards(modelo(vec![
        card("📦 Para vender", anunciado.to_string(), quantas(a_venda.count(), "produto", "produtos"), true),
        abre(
            Resumo {
                tom: 1,
                ..card(
                    &format!("🤝 Vendi em {}", mes_maiusculo(e.mes.mes)),
                    soma(&do_mes, |v| v.valor).to_string(),
                    vendi,
                    true,
                )
            },
            "vendas",
            e.mes.to_string(),
        ),
        abre(
            Resumo { tom, ..card("💰 Sobrou no mês", sobrou.to_string(), "sem taxa, frete e custo".into(), true) },
            "vendas-sobrou",
            e.mes.to_string(),
        ),
        abre(
            Resumo {
                tom: 1,
                ..card(
                    "⏳ Falta cair no banco",
                    soma(&falta, Venda::liquido).to_string(),
                    quantas(falta.len(), "venda", "vendas"),
                    true,
                )
            },
            "vendas-falta",
            "tudo".into(),
        ),
    ]));

    pr.set_tipos(nomes(tipos().map(str::to_owned)));
    pr.set_tipo_livro(indice(&tipos(), &LIVRO));
    pr.set_estados(nomes(ESTADOS.map(|t| if t.is_empty() { "Não informar" } else { t }.to_owned())));
    let da_lista = || d.plats.iter().map(|p| rotulo_fonte(d, Some(&p.nome)).0);
    pr.set_ondes(nomes(std::iter::once(SEM_PLATAFORMA.to_owned()).chain(da_lista())));
    pr.set_f_ondes(nomes(std::iter::once("Todas".to_owned()).chain(da_lista())));
    pr.set_f_tipos(nomes(std::iter::once("Todos").chain(tipos()).map(str::to_owned)));
    pr.set_bancos(lista_bancos(d, None).1);
}

/// O dinheiro da venda ainda não chegou ao banco nem foi sacado.
pub(super) fn falta_cair(d: &Dados, v: &Venda) -> bool {
    matches!(dinheiro(d, v), Dinheiro::AReceber(_) | Dinheiro::NaPlataforma)
}

/// Cancelou a janela ou saiu do perfil: apaga o que ficou digitado.
pub fn limpar(pr: &Pr) {
    for f in [
        Pr::set_p_id,
        Pr::set_p_nome,
        Pr::set_p_preco,
        Pr::set_p_custo,
        Pr::set_p_autor,
        Pr::set_p_editora,
        Pr::set_p_ano,
        Pr::set_p_isbn,
        Pr::set_p_obs,
        Pr::set_v_data,
        Pr::set_v_valor,
        Pr::set_v_taxa,
        Pr::set_v_frete,
        Pr::set_v_previsao,
    ] {
        f(pr, SharedString::new());
    }
    pr.set_p_qtd("1".into());
    pr.set_v_qtd("1".into());
    pr.set_p_tipo(indice(&tipos(), &LIVRO));
    pr.set_p_estado(0);
    pr.set_p_reservado(0);
    pr.set_p_anuncios(modelo(vec![AnuncioForm::default()]));
    pr.set_v_destino(-1);
    mostrar_foto(pr, None);
    FORM.take();
}

/// Trocou de perfil: as fotos e os filtros são do outro.
pub fn reiniciar(ui: &Principal) {
    FOTOS.take();
    let pr = ui.global::<Pr>();
    pr.set_busca("".into());
    for f in [Pr::set_f_tipo, Pr::set_f_onde, Pr::set_f_sit] {
        f(&pr, 0);
    }
}

fn mostrar_foto(pr: &Pr, foto: Option<Image>) {
    pr.set_p_tem_foto(foto.is_some());
    pr.set_p_foto(foto.unwrap_or_default());
}

/// Um valor opcional: vazio é nenhum.
fn ler_opcional(t: &str, qual: &str) -> Result<Option<Centavos>, String> {
    match t.trim() {
        "" => Ok(None),
        t => Centavos::ler(t)
            .filter(|v| v.0 >= 0)
            .map(Some)
            .ok_or(format!("{qual}: escreva um valor, ou deixe em branco.")),
    }
}

/// O que está escrito no formulário, conferido. `velho`: o que ele já tinha e a janela não mostra.
///
/// # Errors
/// O campo que falta ou que não dá para ler, para mostrar embaixo dele.
fn ler_produto(pr: &Pr, ondes: &[String], velho: Produto) -> Result<Produto, String> {
    let texto = |t: SharedString| t.trim().to_owned();
    let nome = texto(pr.get_p_nome());
    if nome.is_empty() {
        return Err("Escreva o nome do produto.".into());
    }
    let preco = Centavos::ler(&pr.get_p_preco()).filter(|v| v.0 > 0).ok_or("Informe o preço de venda.")?;
    let qtd = match pr.get_p_qtd().trim() {
        "" => None,
        t => Some(t.parse().map_err(|_| "Escreva quantos você tem, só com números.")?),
    };
    let anuncios = pr.get_p_anuncios();
    let anuncios = anuncios.iter().map(|a| Anuncio { onde: pegar(ondes, a.onde), link: texto(a.link) });
    Ok(Produto {
        nome,
        preco,
        qtd,
        tipo: pegar(&tipos(), pr.get_p_tipo()).into(),
        custo: ler_opcional(&pr.get_p_custo(), "O que você pagou")?,
        reservado: pr.get_p_reservado() == 1,
        estado: pegar(&ESTADOS, pr.get_p_estado()).into(),
        autor: texto(pr.get_p_autor()),
        editora: texto(pr.get_p_editora()),
        ano: texto(pr.get_p_ano()),
        isbn: texto(pr.get_p_isbn()),
        obs: texto(pr.get_p_obs()),
        anuncios: anuncios.filter(|a| !a.onde.is_empty() || !a.link.is_empty()).collect(),
        ..velho
    })
}

#[allow(clippy::needless_pass_by_value, reason = "o formato que `com_id` pede")]
pub(super) fn ao_editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(p) = produtos(&e.dados).into_iter().find(|p| p.id == id.0) else { return };
    let (pr, ondes) = (ui.global::<Pr>(), ondes(&e.dados));
    limpar(&pr);
    pr.set_p_id(p.id.as_str().into());
    pr.set_p_nome(p.nome.as_str().into());
    let tipo = if tipos().contains(&p.tipo.as_str()) { p.tipo.as_str() } else { "Outro" };
    pr.set_p_tipo(indice(&tipos(), &tipo));
    pr.set_p_preco(p.preco.numero().into());
    pr.set_p_custo(p.custo.map_or_else(String::new, Centavos::numero).into());
    pr.set_p_qtd(p.qtd.map_or_else(String::new, |q| q.to_string()).into());
    pr.set_p_estado(indice(&ESTADOS, &p.estado.as_str()));
    pr.set_p_reservado(i32::from(p.reservado));
    pr.set_p_autor(p.autor.as_str().into());
    pr.set_p_editora(p.editora.as_str().into());
    pr.set_p_ano(p.ano.as_str().into());
    pr.set_p_isbn(p.isbn.as_str().into());
    pr.set_p_obs(p.obs.as_str().into());
    let anuncio = |a: &Anuncio| AnuncioForm { onde: indice(&ondes, &a.onde), link: a.link.as_str().into() };
    pr.set_p_anuncios(modelo(p.anuncios.iter().map(anuncio).collect()));
    mostrar_foto(&pr, foto(e, p.foto.as_ref()));
    FORM.with_borrow_mut(|f| f.foto = p.foto);
    ui.global::<crate::Form>().set_aberto("produto".into());
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let pr = ui.global::<Pr>();
    let id = pr.get_p_id().to_string();
    let velho = produtos(&e.dados).into_iter().find(|p| p.id == id);
    let novo = velho.is_none();
    let velho = velho.unwrap_or_else(|| Produto { id: novo_id().0, ..Produto::default() });
    let mut p = match ler_produto(&pr, &ondes(&e.dados), velho) {
        Ok(p) => p,
        Err(erro) => return servicos::erro_form(ui, &erro),
    };
    let (atual, escolhida) = FORM.with_borrow(|f| (f.foto.clone(), f.nova.clone()));
    p.foto = atual;
    if let Some(bytes) = escolhida {
        let foto = novo_id().0;
        // a demonstração não tem sessão: a foto vale só enquanto ela está aberta
        let guardou =
            e.sessao.as_ref().map_or(Ok(()), |s| s.guardar_anexo(&foto, &p.id, "foto.jpg", "image/jpeg", &bytes));
        if let Err(erro) = guardou {
            return servicos::erro_form(ui, &format!("A foto não foi guardada: {}", erro.0));
        }
        FOTOS.with_borrow_mut(|f| f.insert(foto.clone(), imagem(&bytes)));
        p.foto = Some(foto);
    }
    salvar(&mut e.dados, p);
    limpar(&pr);
    servicos::fechar_form(ui);
    gravar(ui, e);
    servicos::avisar(ui, if novo { "📦 Produto adicionado" } else { "📦 Produto atualizado" });
}

fn escolher_foto(ui: &Principal) {
    // só em testes (build de depuração): FC_FOTO é a imagem escolhida, sem abrir o diálogo
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_FOTO").ok()).flatten();
    if let Some(p) = teste {
        return usar_foto(ui, std::path::Path::new(&p));
    }
    let janela = arquivos::janela(ui, "FOTO").add_filter("Imagem", &["jpg", "jpeg", "png", "webp"]).pick_file();
    arquivos::escolher(ui, janela, |ui, f| usar_foto(ui, f.path()));
}

fn usar_foto(ui: &Principal, caminho: &std::path::Path) {
    let Some(jpg) = std::fs::read(caminho).ok().as_deref().and_then(reduzir) else {
        return servicos::avisar(ui, "⚠️ Não consegui abrir essa imagem.");
    };
    mostrar_foto(&ui.global::<Pr>(), imagem(&jpg));
    FORM.with_borrow_mut(|f| f.nova = Some(jpg));
}

/// Mexe na lista que já está na tela: as outras linhas continuam com o que foi digitado.
fn mudar_anuncios(pr: &Pr, f: impl FnOnce(&VecModel<AnuncioForm>)) {
    let l = pr.get_p_anuncios();
    if let Some(l) = l.as_any().downcast_ref::<VecModel<AnuncioForm>>() {
        f(l);
    }
}

fn mudar_anuncio(pr: &Pr, i: i32, f: impl FnOnce(&mut AnuncioForm)) {
    let l = pr.get_p_anuncios();
    if let Ok(i) = usize::try_from(i)
        && let Some(mut a) = l.row_data(i)
    {
        f(&mut a);
        l.set_row_data(i, a);
    }
}

/// Abre a janela da venda, já com o preço, a plataforma do anúncio e o banco de costume.
#[allow(clippy::needless_pass_by_value, reason = "o formato que `com_id` pede")]
fn abrir_venda(ui: &Principal, e: &mut AppEstado, id: Id) {
    let d = &e.dados;
    let Some(p) = produtos(d).into_iter().find(|p| p.id == id.0) else { return };
    let pr = ui.global::<Pr>();
    limpar(&pr);
    pr.set_v_produto(p.nome.as_str().into());
    pr.set_v_varios(p.qtd != Some(1));
    pr.set_v_data(data_br(e.hoje).into());
    pr.set_v_valor(p.preco.numero().into());
    pr.set_v_onde(p.anuncios.first().map_or(0, |a| indice(&ondes(d), &a.onde)));
    pr.set_v_banco(indice(&lista_bancos(d, None).0, &banco_padrao(&d.cfg, &d.bancos, None)));
    FORM.with_borrow_mut(|f| f.vendendo = p.id);
    calcular(ui, e);
    ui.global::<crate::Form>().set_aberto("venda".into());
}

/// "Chega para mim" e "Sobra", enquanto digita.
fn calcular(ui: &Principal, e: &AppEstado) {
    let pr = ui.global::<Pr>();
    let id = FORM.with_borrow(|f| f.vendendo.clone());
    let custo = produtos(&e.dados).into_iter().find(|p| p.id == id).and_then(|p| p.custo).unwrap_or_default();
    let qtd = pr.get_v_qtd().trim().parse::<u32>().unwrap_or(0);
    let valor = |t: SharedString| Centavos::ler(&t).unwrap_or_default();
    let v = Venda {
        valor: valor(pr.get_v_valor()),
        taxa: valor(pr.get_v_taxa()),
        frete: valor(pr.get_v_frete()),
        custo: Centavos(custo.0.saturating_mul(i64::from(qtd))),
        ..Venda::default()
    };
    pr.set_v_chega(v.liquido().to_string().into());
    pr.set_v_sobra(v.sobrou().to_string().into());
    pr.set_v_negativo(v.sobrou().0 < 0);
}

/// Mudou quantos vendeu: o valor acompanha o preço de cada um.
fn ao_mudar_qtd(ui: &Principal, e: &mut AppEstado) {
    let pr = ui.global::<Pr>();
    let id = FORM.with_borrow(|f| f.vendendo.clone());
    if let Ok(q @ 1..) = pr.get_v_qtd().trim().parse::<u32>()
        && let Some(p) = produtos(&e.dados).into_iter().find(|p| p.id == id)
    {
        pr.set_v_valor(Centavos(p.preco.0.saturating_mul(i64::from(q))).numero().into());
    }
    calcular(ui, e);
}

/// A venda como está escrita na janela, conferida.
///
/// # Errors
/// O campo que falta ou que não dá para ler, para mostrar embaixo dele.
fn ler_venda(pr: &Pr, d: &Dados, hoje: NaiveDate) -> Result<(Venda, Destino), String> {
    let data = ler_data(&pr.get_v_data()).filter(|x| *x <= hoje);
    let v = Venda {
        data: data.ok_or("Escreva a data da venda em dd/mm/aaaa, até hoje.")?,
        qtd: pr.get_v_qtd().trim().parse().map_err(|_| "Escreva quantos vendeu, só com números.")?,
        valor: Centavos::ler(&pr.get_v_valor()).ok_or("Informe o valor da venda.")?,
        taxa: ler_opcional(&pr.get_v_taxa(), "A taxa")?.unwrap_or_default(),
        frete: ler_opcional(&pr.get_v_frete(), "O frete")?.unwrap_or_default(),
        onde: pegar(&ondes(d), pr.get_v_onde()),
        ..Venda::default()
    };
    let banco = || pegar(&lista_bancos(d, None).0, pr.get_v_banco()).ok_or("Escolha a conta.");
    let destino = match pr.get_v_destino() {
        0 => Destino::Banco(banco()?),
        1 => {
            let quando = ler_data(&pr.get_v_previsao()).ok_or("Escreva o dia em que deve cair, em dd/mm/aaaa.")?;
            Destino::AReceber(banco()?, quando)
        }
        2 => Destino::Plataforma,
        _ => return Err("Diga onde está o dinheiro.".into()),
    };
    Ok((v, destino))
}

fn ao_vender(ui: &Principal, e: &mut AppEstado) {
    let pr = ui.global::<Pr>();
    let id = FORM.with_borrow(|f| f.vendendo.clone());
    let feito =
        ler_venda(&pr, &e.dados, e.hoje).and_then(|(v, destino)| vender(&mut e.dados, &id, v, destino, &mut novo_id));
    if let Err(erro) = feito {
        return servicos::erro_form(ui, &erro);
    }
    limpar(&pr);
    servicos::fechar_form(ui);
    gravar(ui, e);
    servicos::avisar(ui, "🤝 Venda registrada");
}

#[allow(clippy::too_many_lines, reason = "um callback por ação da tela, em sequência")]
pub fn ligar(ui: &Principal, estado: &Estado) {
    let pr = ui.global::<Pr>();
    limpar(&pr);
    pr.on_filtrar(com(ui, estado, |ui, e| mostrar(ui, e)));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pr.on_mostrar_como(move |i| {
        if let Some(ui) = fraca.upgrade() {
            let mut e = est.borrow_mut();
            e.dados.cfg.extras.insert(VITRINE.into(), (i == 1).into());
            gravar(&ui, &mut e);
        }
    });
    pr.on_salvar(com(ui, estado, ao_salvar));
    pr.on_editar(com_id(ui, estado, ao_editar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pr.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            let (fraca, est) = (ui.as_weak(), est.clone());
            let texto = "Excluir este produto e as vendas dele? O que já está em Meu Movimento continua.";
            confirmar_exclusao(&ui, texto, move || {
                let Some(ui) = fraca.upgrade() else { return };
                let mut e = est.borrow_mut();
                regras::excluir(&mut e.dados, &id);
                servicos::avisar(&ui, "🗑️ Produto excluído");
                gravar(&ui, &mut e);
            });
        }
    });
    let fraca = ui.as_weak();
    pr.on_novo_anuncio(move || {
        if let Some(ui) = fraca.upgrade() {
            mudar_anuncios(&ui.global::<Pr>(), |l| l.push(AnuncioForm::default()));
        }
    });
    let fraca = ui.as_weak();
    pr.on_tirar_anuncio(move |i| {
        if let (Some(ui), Ok(i)) = (fraca.upgrade(), usize::try_from(i)) {
            mudar_anuncios(&ui.global::<Pr>(), |l| {
                if i < l.row_count() {
                    l.remove(i);
                }
            });
        }
    });
    let fraca = ui.as_weak();
    pr.on_anuncio_onde(move |i, onde| {
        if let Some(ui) = fraca.upgrade() {
            mudar_anuncio(&ui.global::<Pr>(), i, |a| a.onde = onde);
        }
    });
    let fraca = ui.as_weak();
    pr.on_anuncio_link(move |i, link| {
        if let Some(ui) = fraca.upgrade() {
            mudar_anuncio(&ui.global::<Pr>(), i, |a| a.link = link);
        }
    });
    let fraca = ui.as_weak();
    pr.on_escolher_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            escolher_foto(&ui);
        }
    });
    let fraca = ui.as_weak();
    pr.on_sem_foto(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar_foto(&ui.global::<Pr>(), None);
            FORM.with_borrow_mut(|f| (f.foto, f.nova) = (None, None));
        }
    });
    let fraca = ui.as_weak();
    pr.on_copiar(move |t| {
        if let Some(ui) = fraca.upgrade().filter(|_| !t.trim().is_empty()) {
            super::protegido::copiar(&ui, t.trim());
        }
    });
    pr.on_vender(com_id(ui, estado, abrir_venda));
    pr.on_mudou_qtd(com(ui, estado, ao_mudar_qtd));
    pr.on_calcular(com(ui, estado, |ui, e| calcular(ui, e)));
    pr.on_salvar_venda(com(ui, estado, ao_vender));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pr.on_recebi(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let l = produtos(&est.borrow().dados);
        let venda = l.into_iter().flat_map(|p| p.vendas).find(|v| v.id == id.as_str());
        if let Some(entrada) = venda.and_then(|v| v.entrada) {
            super::pagar::ao_receber(&ui, &est, entrada);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pr.on_sacar(move |id| {
        if let Some(ui) = fraca.upgrade() {
            com_desfazer(&ui, &est, |d, _| regras::sacar(d, &id).then(|| "✅ Saque da plataforma atualizado".into()));
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pr.on_desfazer_venda(move |id| {
        if let Some(ui) = fraca.upgrade() {
            com_desfazer(&ui, &est, |d, _| {
                regras::desfazer(d, &id).then(|| "↩️ Venda desfeita: o produto voltou para a lista".into())
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linhas_filtros_e_foto() {
        let p = Produto {
            nome: "Dom Casmurro".into(),
            tipo: LIVRO.into(),
            autor: "Machado de Assis".into(),
            estado: "Usado".into(),
            preco: Centavos(3_500),
            qtd: Some(1),
            anuncios: vec![Anuncio { onde: "Shopee".into(), link: String::new() }],
            ..Produto::default()
        };
        let l = linha(&Dados::default(), &p, None);
        assert_eq!((l.sub.as_str(), l.sit, l.qtd.as_str()), ("Machado de Assis · Usado", 0, "1"));
        let com = |f: Filtro| f.mostra(&p);
        assert!(com(Filtro::default()) && com(Filtro { busca: "assis dom".into(), ..Filtro::default() }));
        assert!(!com(Filtro { busca: "outro".into(), ..Filtro::default() }));
        assert!(!com(Filtro { onde: Some("Amazon".into()), ..Filtro::default() }));
        assert!(!com(Filtro { reservado: Some(true), ..Filtro::default() }));
        assert!(!Filtro::default().mostra(&Produto { qtd: Some(0), ..p.clone() }), "vendido sai da lista");

        let v =
            Venda { valor: Centavos(3_500), taxa: Centavos(500), custo: Centavos(4_000), qtd: 2, ..Venda::default() };
        let l = linha_venda(&Dados::default(), &p, &v, NaiveDate::default());
        assert_eq!((l.produto.as_str(), l.negativo, l.botao), ("Dom Casmurro (×2)", true, 2));
        assert!(ler_opcional("abc", "A taxa").is_err() && ler_opcional(" ", "A taxa") == Ok(None));

        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(1_000, 500).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let menor = image::load_from_memory(&reduzir(png.get_ref()).unwrap()).unwrap();
        assert_eq!((menor.width(), menor.height()), (480, 240), "reduz sem cortar");
        assert!(reduzir(b"nada").is_none());
    }
}
