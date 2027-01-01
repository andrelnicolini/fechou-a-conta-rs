//! "Enviar documentos" (`fDoc` e a conferência `dlgLer`): escolhe os arquivos, lê um por um fora da interface
//! (XML, PDF ou foto, com o OCR do Windows) e mostra tudo para conferir e editar antes de salvar.

use std::cell::RefCell;
use std::collections::VecDeque;

use chrono::NaiveDate;
use fc_core::data::{add_dias, data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Anexo, Conta, Dados, Extras, ItemNota, Nota};
use fc_core::id::Id;
use fc_core::regras::categorizacao::sugerir_cat;
use fc_core::regras::pagamento::{self, Diferenca, Lugar, guardar_lugar, lugar};
use fc_import::comum::{chave_valida, cnpj_valido, cpf_valido};
use fc_import::documento::Leitura;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString};

use super::bancos::fmt_doc;
use super::comum::{self, gravar, indice, modelo, opcoes};
use super::contas::{cats_em_ordem, ler_data};
use super::lojas::acha_loja;
use super::notas::{
    MODELOS, atualizar, editar_item, eh_doc, grupo, linhas_itens, mover_item, novo_valor, texto_soma, vazio,
};
use super::pagar::{de_onde_sai, lugares};
use super::pagas::ler_pago_em;
use crate::estado::Estado;
use crate::{Ev, Principal, arquivos, leitura, servicos, trabalho};

/// Um arquivo já lido, esperando a conferência.
pub struct Lido {
    pub nome: String,
    pub bytes: Vec<u8>,
    pub l: Leitura,
}

#[derive(Default)]
struct Fila {
    lidos: Vec<Lido>,
    i: usize,
    salvos: Vec<String>,
    /// Os itens do documento aberto, como estão sendo editados.
    itens: Vec<ItemNota>,
    // as opções dos combos, na ordem mostrada (em categoria e banco o índice 0 é "nenhum")
    cats: Vec<Id>,
    lugares: Vec<Option<Lugar>>,
    contas: Vec<Option<Id>>,
    /// O que não deu certo, para dizer no fim: um aviso no meio some quando o próximo documento abre.
    falhas: Vec<String>,
}

thread_local! {
    // o resultado da leitura volta por closures `Send`: o estado (Rc) fica guardado aqui
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
    static FILA: RefCell<Fila> = RefCell::new(Fila::default());
}

fn estado() -> Estado {
    ESTADO.with(|e| e.borrow().clone().expect("envio::ligar já rodou"))
}

fn origem(o: &str) -> &'static str {
    match o {
        "xml" => "📄 lido do XML",
        "qr" => "🔎 lido pelo QR Code",
        "pdf" => "📄 lido do texto do PDF",
        "ocr" => "📷 lido pelo OCR (texto da imagem)",
        _ => "",
    }
}

fn digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn ler_iso(s: Option<&str>) -> Option<NaiveDate> {
    s.and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
}

fn iso_br(s: Option<&str>) -> String {
    ler_iso(s).map_or_else(String::new, data_br)
}

fn texto(v: &str) -> Option<String> {
    Some(v.to_owned()).filter(|v| !v.is_empty())
}

fn cheio(s: Option<&String>) -> Option<String> {
    s.filter(|s| !s.is_empty()).cloned()
}

/// `contaParaLer`: conta já lançada que é esta (mesmo valor, até 5 dias, sem documento).
fn conta_par<'a>(d: &'a Dados, l: &Leitura, hoje: NaiveDate) -> Option<&'a Conta> {
    let total = l.d.total.filter(|t| t.0 > 0)?;
    let quando = ler_iso(l.d.venc.as_deref()).or_else(|| ler_iso(l.d.data.as_deref())).unwrap_or(hoje);
    d.contas.iter().find(|c| !eh_doc(c) && c.valor == total && dias(c.venc, quando).abs() <= 5)
}

/// `opcoesContaLer`: a conta par primeiro, depois "Criar conta nova" e as contas abertas ou recentes.
#[must_use]
pub fn opcoes_conta(d: &Dados, l: &Leitura, hoje: NaiveDate) -> Vec<(Option<Id>, String)> {
    let par = conta_par(d, l, hoje);
    let lim = add_dias(hoje, -92);
    let mut cs: Vec<&Conta> =
        d.contas.iter().filter(|c| par.is_none_or(|p| p.id != c.id) && (!c.paga || c.venc >= lim)).collect();
    cs.sort_by_key(|c| std::cmp::Reverse(c.venc));
    let mut v: Vec<(Option<Id>, String)> = par
        .map(|p| (Some(p.id.clone()), format!("🔗 {} — {} (já lançada em {})", p.desc, p.valor, comum::dia(p.venc))))
        .into_iter()
        .collect();
    v.push((None, "➕ Criar conta nova".into()));
    v.extend(cs.into_iter().map(|c| {
        let paga = if c.paga { " (paga)" } else { "" };
        (Some(c.id.clone()), format!("{} — {} — {}{paga}", comum::dia(c.venc), c.desc, c.valor))
    }));
    v
}

/// A conferência como está na tela.
#[derive(Clone, Debug, Default)]
pub struct FormLer {
    pub tipo: String,
    pub paga: bool,
    pub loja: String,
    pub cnpj: String,
    pub numero: String,
    pub data: String,
    pub venc: String,
    pub total: String,
    pub cat: Option<Id>,
    /// De onde saiu (ou vai sair) o dinheiro.
    pub de: Option<Lugar>,
    pub pago_em: String,
    pub conta: Option<Id>,
    /// O documento diz outro valor, e é ele que fica na conta ligada.
    pub trocar: bool,
    pub obs: String,
    pub itens: Vec<ItemNota>,
}

/// O que foi salvo: a conta, o id do arquivo (para guardar os bytes) e o resumo do aviso.
#[derive(Debug)]
pub struct Salvo {
    pub conta: Id,
    pub anexo: Id,
    pub resumo: String,
}

/// O valor do documento e o da conta ligada, quando não são iguais.
#[must_use]
pub fn valores_diferentes(d: &Dados, f: &FormLer) -> Option<(Centavos, Centavos)> {
    let c = d.contas.iter().find(|c| Some(&c.id) == f.conta.as_ref())?;
    // o valor da fatura do cartão vem das compras lançadas
    let doc = Centavos::ler(&f.total).filter(|t| t.0 > 0 && c.cartao_id.is_none())?;
    let atual = c.valor_original.unwrap_or(c.valor);
    (doc != atual).then_some((doc, atual))
}

fn data_do_form(v: &str) -> Result<Option<NaiveDate>, String> {
    if v.trim().is_empty() {
        Ok(None)
    } else {
        ler_data(v).map(Some).ok_or_else(|| "Data inválida: use dd/mm/aaaa.".to_owned())
    }
}

/// O "Salvar" da conferência (`lerSalvar`): cria a conta ou liga à escolhida, com a nota, os itens e o arquivo.
///
/// # Errors
/// O aviso quando falta o emitente, o valor ou, se já está paga, o dia e de onde saiu o dinheiro; quando o CNPJ/CPF não
/// confere ou o documento já foi enviado.
pub fn salvar_lido(
    d: &mut Dados,
    l: &Leitura,
    f: &FormLer,
    arquivo: (&str, &str),
    hoje: NaiveDate,
    novo_id: &mut dyn FnMut() -> Id,
) -> Result<Salvo, String> {
    let loja = f.loja.trim();
    if loja.is_empty() {
        return Err("Informe o emitente ou estabelecimento.".into());
    }
    let total = Centavos::ler(&f.total).filter(|t| t.0 > 0).ok_or("Informe o valor.")?;
    let doc = digitos(&f.cnpj);
    let doc_ok = if doc.len() == 14 { cnpj_valido(&doc) } else { doc.len() == 11 && cpf_valido(&doc) };
    if !doc.is_empty() && !doc_ok {
        return Err("CNPJ ou CPF inválido. Corrija ou deixe em branco.".into());
    }
    let venc_lido = data_do_form(&f.venc)?;
    let data = data_do_form(&f.data)?.or(venc_lido).unwrap_or(hoje);
    let venc = venc_lido.unwrap_or(data);
    let ja_paga = d.contas.iter().any(|c| Some(&c.id) == f.conta.as_ref() && c.paga);
    let pago = if f.paga && !ja_paga {
        let em = ler_pago_em(&f.pago_em, hoje).map_err(|erro| format!("Pago em: {erro}"))?;
        Some((em, f.de.clone().ok_or("Escolha de onde saiu o dinheiro.")?))
    } else {
        None
    };
    let num = f.numero.trim();
    let num_dig = digitos(num);
    let chave = if chave_valida(&num_dig) {
        num_dig.clone()
    } else if let Some(k) = cheio(l.d.chave.as_ref()) {
        k
    } else if num.is_empty() {
        String::new()
    } else {
        format!("{}-{doc}-{num}", f.tipo)
    };
    if !chave.is_empty()
        && d.contas.iter().any(|c| c.nota.as_ref().and_then(|n| n.chave.as_deref()) == Some(chave.as_str()))
    {
        return Err("Este documento já foi enviado.".into());
    }
    let pos = if let Some(id) = &f.conta {
        d.contas.iter().position(|c| c.id == *id).ok_or("A conta escolhida não existe mais.")?
    } else {
        d.contas.push(Conta::nova(novo_id(), loja.to_owned(), total, venc));
        d.contas.len() - 1
    };
    let c = &mut d.contas[pos];
    // numa conta que já existia, a categoria e o banco dela não mudam sozinhos
    if c.cat_id.is_none() {
        c.cat_id.clone_from(&f.cat);
    }
    if let Some(de) = f.de.as_ref().filter(|_| lugar(c.banco_id.as_ref(), &c.extras).is_none()) {
        guardar_lugar(&mut c.banco_id, &mut c.extras, de);
    }
    if f.trocar {
        novo_valor(c, total);
    }
    let (id, valor) = (c.id.clone(), c.valor);
    if let Some((em, de)) = pago {
        pagamento::pagar(d, &id, (valor, em), &de, Diferenca::FaltaPagar, &mut *novo_id);
    }
    let anexo = novo_id();
    let c = &mut d.contas[pos];
    let obs = f.obs.trim();
    if !obs.is_empty() && !c.obs.as_deref().unwrap_or("").contains(obs) {
        c.obs = Some(c.obs.take().filter(|o| !o.is_empty()).map_or_else(|| obs.to_owned(), |o| format!("{o} · {obs}")));
    }
    let antiga = c.nota.take().unwrap_or_default();
    c.nota = Some(Nota {
        loja: Some(loja.to_owned()),
        cnpj: texto(&doc),
        cidade: cheio(l.d.cidade.as_ref()).or(antiga.cidade.clone()),
        itens: Some(f.itens.iter().filter(|i| !vazio(i)).cloned().collect()),
        chave: texto(&chave),
        modelo: Some(f.tipo.clone()),
        url: cheio(l.d.url.as_ref()).or(antiga.url.clone()),
        numero: if !num.is_empty() && !chave_valida(&num_dig) { Some(num.to_owned()) } else { antiga.numero.clone() },
        emissao: if data == venc { antiga.emissao } else { Some(data) },
        ..antiga
    });
    if f.tipo == "Fatura" {
        c.doc_fatura = Some(true);
    }
    let (nome, mime) = arquivo;
    c.anexos.get_or_insert_with(Vec::new).push(Anexo {
        id: anexo.clone(),
        nome: Some(nome.to_owned()),
        tipo: Some(mime.to_owned()),
        doc: Some(grupo(&f.tipo).to_owned()),
        extras: Extras::default(),
    });
    let conta = c.id.clone();
    // `lembrarLoja`: loja nova de uma nota entra sozinha no cadastro (uma vez)
    if !doc.is_empty() && acha_loja(d, &doc, loja).is_none() {
        let _ = super::lojas::adicionar(d, loja, &doc, f.cat.clone(), novo_id());
    }
    Ok(Salvo { conta, anexo, resumo: format!("{loja} {total}") })
}

/// `resumoXml`: as folhas do XML ("tag: texto"), para a prévia.
fn resumo_xml(t: &str) -> String {
    let mut out = Vec::new();
    for parte in t.split('<').skip(1) {
        let Some((tag, resto)) = parte.split_once('>') else { continue };
        let resto = resto.trim();
        if tag.starts_with(['/', '?', '!']) || resto.is_empty() {
            continue;
        }
        let nome = tag.split_whitespace().next().unwrap_or("");
        let nome = nome.rsplit(':').next().unwrap_or(nome);
        out.push(format!("{nome}: {resto}"));
        if out.len() >= 80 {
            break;
        }
    }
    if out.is_empty() { t.chars().take(3000).collect() } else { out.join("\n") }
}

fn imagem(bytes: &[u8]) -> Option<Image> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h)))
}

fn pos_mais_um<T: PartialEq>(lista: &[(T, String)], x: Option<T>) -> i32 {
    x.and_then(|x| lista.iter().position(|(y, _)| *y == x)).map_or(0, |p| i32::try_from(p + 1).unwrap_or(0))
}

/// Nota de produto ou fatura em que a leitura não achou nenhum item: sem o aviso, ela parecia completa.
fn sem_produtos(l: &Leitura) -> Option<&'static str> {
    if l.erro.is_some() || !l.d.itens.is_empty() {
        return None;
    }
    match l.tipo.as_str() {
        "NF-e" | "NFC-e" => {
            Some("Não achei os produtos nesta nota. Envie o XML dela, que traz todos, ou adicione abaixo.")
        }
        "Fatura" => Some("Não achei os gastos desta fatura. Se quiser, adicione abaixo."),
        _ => None,
    }
}

/// Abre a conferência no documento da vez (`mostrarLido`); sem mais nenhum, fecha.
fn mostrar_lido(ui: &Principal) {
    let est = estado();
    let e = est.borrow();
    let d = &e.dados;
    let ev = ui.global::<Ev>();
    let fim = FILA.with(|fila| {
        let mut fila = fila.borrow_mut();
        let total_docs = fila.lidos.len();
        let i = fila.i;
        let Some(lido) = fila.lidos.get(i) else { return true };
        let l = &lido.l;
        let dup = cheio(l.d.chave.as_ref())
            .and_then(|k| d.contas.iter().find(|c| c.nota.as_ref().and_then(|n| n.chave.as_ref()) == Some(&k)));
        let mut avisos: Vec<String> = l.erro.iter().cloned().collect();
        if let Some(c) = dup {
            avisos.push(format!(
                "Este documento já foi enviado (conta “{}”). Salvar de novo criaria uma duplicata.",
                c.desc
            ));
        }
        if !l.duvidas.is_empty() {
            let ocr = if l.origem == "ocr" { ": o OCR pode trocar números parecidos" } else { "" };
            avisos.push(format!("Confira os campos marcados{ocr}."));
        }
        avisos.extend(sem_produtos(l).map(str::to_owned));
        ev.set_passo(
            if total_docs > 1 { format!("Documento {} de {total_docs}", i + 1) } else { String::new() }.into(),
        );
        ev.set_titulo(lido.nome.as_str().into());
        ev.set_origem(origem(l.origem).into());
        ev.set_aviso(avisos.join("\n").into());
        ev.set_aviso_erro(l.erro.is_some() || dup.is_some());
        let chaves = MODELOS.map(|(k, _)| k);
        let tipo = if chaves.contains(&l.tipo.as_str()) { l.tipo.as_str() } else { "Nota" };
        ev.set_tipo(indice(&chaves, &tipo));
        let loja = l.d.loja.clone().unwrap_or_default();
        let cnpj = l.d.cnpj.clone().unwrap_or_default();
        ev.set_loja(loja.as_str().into());
        ev.set_cnpj(if matches!(cnpj.len(), 11 | 14) { fmt_doc(&cnpj) } else { cnpj.clone() }.into());
        let chave = l.d.chave.clone().unwrap_or_default();
        let do_app = ["BOL-", "GUIA-", "NFSe-", "CUPOM-"].iter().any(|p| chave.starts_with(p));
        ev.set_numero(cheio(l.d.numero.as_ref()).unwrap_or(if do_app { String::new() } else { chave }).into());
        ev.set_data(iso_br(l.d.data.as_deref()).into());
        ev.set_venc(iso_br(l.d.venc.as_deref()).into());
        ev.set_total(l.d.total.filter(|t| t.0 > 0).map_or_else(String::new, Centavos::numero).into());
        ev.set_obs(l.d.obs.clone().unwrap_or_default().into());
        ev.set_paga(
            ["NFC-e", "NF-e", "Recibo", "CT-e", "NFS-e"].contains(&l.tipo.as_str())
                && cheio(l.d.venc.as_ref()).is_none(),
        );
        let duvida = |campo: &str| l.duvidas.contains(&campo);
        ev.set_d_loja(duvida("loja"));
        ev.set_d_cnpj(duvida("cnpj"));
        ev.set_d_data(duvida("data"));
        ev.set_d_venc(duvida("venc"));
        ev.set_d_total(duvida("total"));
        // combos: categoria da loja (ou sugerida), banco padrão e a conta par
        let cats = cats_em_ordem(d);
        let cat = acha_loja(d, &cnpj, &loja).and_then(|x| x.cat_id.clone()).or_else(|| sugerir_cat(d, &loja));
        ev.set_cats(opcoes(
            std::iter::once("— sem categoria —".into()).chain(cats.iter().map(|(_, n)| n.into())).collect(),
        ));
        ev.set_cat(pos_mais_um(&cats, cat));
        let emissao = ler_iso(l.d.data.as_deref()).filter(|x| *x <= e.hoje);
        ev.set_pago_em(data_br(emissao.unwrap_or(e.hoje)).into());
        let contas = opcoes_conta(d, l, e.hoje);
        ev.set_contas(opcoes(contas.iter().map(|(_, r)| r.into()).collect()));
        ev.set_conta(0);
        // prévia: a foto ou a 1ª página do PDF; XML mostra as tags
        let previa = imagem(&l.previa);
        ev.set_tem_previa(previa.is_some());
        ev.set_previa(previa.unwrap_or_default());
        ev.set_previa_texto(if l.origem == "xml" { resumo_xml(&l.texto) } else { String::new() }.into());
        ev.set_salvar_texto(if i + 1 < total_docs { "💾 Salvar e ir para o próximo" } else { "💾 Salvar" }.into());
        let itens =
            l.d.itens
                .iter()
                .map(|i| ItemNota {
                    desc: i.desc.clone(),
                    qtd: Some(i.qtd),
                    un: i.un.clone(),
                    valor: i.valor,
                    extras: Extras::default(),
                })
                .collect();
        fila.itens = itens;
        fila.cats = cats.into_iter().map(|(id, _)| id).collect();
        fila.contas = contas.into_iter().map(|(id, _)| id).collect();
        false
    });
    drop(e);
    if fim {
        fechar_ler(ui);
        return;
    }
    ev.set_itens(modelo(Vec::new()));
    mostrar_itens(ui);
    de_sempre(ui);
    ev.set_aberto(true);
}

/// De onde costuma sair o dinheiro da conta ligada ou, sem ela, das contas desta loja.
fn de_sempre(ui: &Principal) {
    let ev = ui.global::<Ev>();
    let f = form(ui);
    let est = estado();
    let e = est.borrow();
    let d = &e.dados;
    let ligada = d.contas.iter().find(|c| Some(&c.id) == f.conta.as_ref());
    let mut nova = Conta::nova(Id(String::new()), f.loja.trim().to_owned(), Centavos::ZERO, e.hoje);
    nova.cat_id = f.cat;
    let c = ligada.unwrap_or(&nova);
    let (nomes, onde): (Vec<String>, Vec<_>) = lugares(d, c.banco_id.as_ref(), false).into_iter().unzip();
    ev.set_bancos(opcoes(nomes.into_iter().map(Into::into).collect()));
    ev.set_banco(indice(&onde, &de_onde_sai(d, c)));
    FILA.with(|f| f.borrow_mut().lugares = onde);
}

fn mostrar_itens(ui: &Principal) {
    let ev = ui.global::<Ev>();
    let base = Centavos::ler(&ev.get_total()).unwrap_or_default();
    FILA.with(|fila| {
        let fila = fila.borrow();
        if let Some(novo) = atualizar(&ev.get_itens(), linhas_itens(&fila.itens)) {
            ev.set_itens(novo);
        }
        let (s, difere) = texto_soma(&fila.itens, base, "o valor");
        ev.set_soma(s.into());
        ev.set_difere(difere);
    });
}

/// `fecharLer`: fecha a conferência e avisa o que foi salvo.
fn fechar_ler(ui: &Principal) {
    let ev = ui.global::<Ev>();
    ev.set_aberto(false);
    ev.set_previa(Image::default());
    let Fila { salvos, falhas, .. } = FILA.with(|f| std::mem::take(&mut *f.borrow_mut()));
    let feito = format!("✅ {} documento(s) salvo(s): {}", salvos.len(), salvos.join(" · "));
    match (salvos.is_empty(), falhas.is_empty()) {
        (true, true) => {}
        (false, true) => servicos::avisar(ui, &feito),
        (_, false) => servicos::alertar(ui, &format!("{}\n\n{feito}", falhas.join("\n"))),
    }
}

/// Lê os arquivos um por um em outra thread, mostrando o andamento; no fim abre a conferência.
fn ler_proximo(
    fraca: slint::Weak<Principal>,
    mut resto: VecDeque<(String, Vec<u8>)>,
    n: usize,
    mut feitos: Vec<Lido>,
    hoje: NaiveDate,
) {
    let Some(ui) = fraca.upgrade() else { return };
    let ev = ui.global::<Ev>();
    let Some((nome, bytes)) = resto.pop_front() else {
        ev.set_status(SharedString::new());
        ev.set_lendo(false);
        // as falhas ao abrir os arquivos já estão na fila
        FILA.with(|f| f.borrow_mut().lidos = feitos);
        mostrar_lido(&ui);
        return;
    };
    let k = n - resto.len();
    ev.set_lendo(true);
    let quantos = if n > 1 { format!("{k} de {n} · ") } else { String::new() };
    ev.set_status(format!("⏳ {quantos}{nome}: lendo…").into());
    trabalho::em_segundo_plano(
        move || {
            // um arquivo estranho não pode derrubar o app: vira "preencha os dados"
            let l = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| leitura::ler(&nome, &bytes, hoje)))
                .unwrap_or_else(|_| Leitura {
                    tipo: "Nota".into(),
                    conf: 100,
                    erro: Some("Não consegui ler este arquivo. Preencha os dados abaixo.".into()),
                    ..Leitura::default()
                });
            Lido { nome, bytes, l }
        },
        move |lido| {
            feitos.push(lido);
            ler_proximo(fraca, resto, n, feitos, hoje);
        },
    );
}

/// Um comprovante maior que isto deixa todo backup pesado; uma foto de celular tem de 3 a 8 MB.
const LIMITE_MB: u64 = 25;

fn abrir_arquivo(p: &std::path::Path) -> Result<Vec<u8>, String> {
    let tamanho = std::fs::metadata(p).map_err(|e| format!("não consegui abrir ({e})."))?.len();
    if tamanho > LIMITE_MB * 1024 * 1024 {
        return Err(format!("ele tem mais de {LIMITE_MB} MB. Mande uma foto menor ou o PDF."));
    }
    let bytes = std::fs::read(p).map_err(|e| format!("não consegui abrir ({e})."))?;
    if bytes.is_empty() { Err("o arquivo está vazio.".into()) } else { Ok(bytes) }
}

fn escolher(ui: &Principal) {
    if ui.global::<Ev>().get_lendo() {
        return;
    }
    // só em testes (build de depuração): FC_ARQUIVOS="a;b" pula o diálogo, para os testes da janela
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_ARQUIVOS").ok()).flatten();
    if let Some(lista) = teste {
        return ler_arquivos(ui, &lista.split(';').map(std::path::PathBuf::from).collect::<Vec<_>>());
    }
    let janela = arquivos::janela(ui, "ENVIAR DOCUMENTOS").add_filter(
        "Notas, cupons, boletos e faturas",
        &["xml", "pdf", "jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "heif", "tif", "tiff"],
    );
    arquivos::escolher(ui, janela.pick_files(), |ui, l| {
        ler_arquivos(ui, &l.iter().map(arquivos::caminho).collect::<Vec<_>>());
    });
}

fn ler_arquivos(ui: &Principal, arqs: &[std::path::PathBuf]) {
    let (mut lista, mut falhas) = (VecDeque::new(), Vec::new());
    for p in arqs {
        let nome = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // sem o arquivo inteiro na mão não há o que guardar: fica de fora, e a pessoa é avisada
        match abrir_arquivo(p) {
            Ok(bytes) => lista.push_back((nome, bytes)),
            Err(erro) => falhas.push(format!("⚠️ “{nome}” ficou de fora: {erro}")),
        }
    }
    FILA.with(|f| *f.borrow_mut() = Fila { falhas, ..Fila::default() });
    let hoje = estado().borrow().hoje;
    let n = lista.len();
    ler_proximo(ui.as_weak(), lista, n, Vec::new(), hoje);
}

/// Saiu do perfil: nada do documento que estava na tela fica para o próximo.
pub fn esvaziar(ui: &Principal) {
    FILA.with(|f| *f.borrow_mut() = Fila::default());
    let ev = ui.global::<Ev>();
    for limpar in [Ev::set_loja, Ev::set_cnpj, Ev::set_numero, Ev::set_data, Ev::set_venc, Ev::set_total, Ev::set_obs] {
        limpar(&ev, SharedString::new());
    }
}

fn form(ui: &Principal) -> FormLer {
    let ev = ui.global::<Ev>();
    let pega = |lista: &[Id], i: i32| {
        usize::try_from(i).ok().and_then(|i| i.checked_sub(1)).and_then(|i| lista.get(i).cloned())
    };
    FILA.with(|f| {
        let f = f.borrow();
        FormLer {
            tipo: MODELOS
                .get(usize::try_from(ev.get_tipo()).unwrap_or(usize::MAX))
                .map_or("Nota", |(k, _)| k)
                .to_owned(),
            paga: ev.get_paga(),
            loja: ev.get_loja().into(),
            cnpj: ev.get_cnpj().into(),
            numero: ev.get_numero().into(),
            data: ev.get_data().into(),
            venc: ev.get_venc().into(),
            total: ev.get_total().into(),
            cat: pega(&f.cats, ev.get_cat()),
            de: usize::try_from(ev.get_banco()).ok().and_then(|i| f.lugares.get(i).cloned()).flatten(),
            pago_em: ev.get_pago_em().into(),
            trocar: false,
            conta: usize::try_from(ev.get_conta()).ok().and_then(|i| f.contas.get(i).cloned()).flatten(),
            obs: ev.get_obs().into(),
            itens: f.itens.clone(),
        }
    })
}

/// "Salvar". O documento diz outro valor que o da conta ligada: pergunta qual fica.
fn salvar(ui: &Principal) {
    let f = form(ui);
    let Some((doc, atual)) = valores_diferentes(&estado().borrow().dados, &f) else { return salvar_com(ui, &f) };
    let trocada = FormLer { trocar: true, ..f.clone() };
    let (a, b) = (ui.as_weak(), ui.as_weak());
    servicos::escolher(
        ui,
        &format!("O documento é de {doc}, mas a conta escolhida está com {atual}. Qual valor fica na conta?"),
        (&format!("Trocar para {doc}"), move || {
            if let Some(ui) = a.upgrade() {
                salvar_com(&ui, &trocada);
            }
        }),
        (&format!("Manter {atual}"), move || {
            if let Some(ui) = b.upgrade() {
                salvar_com(&ui, &f);
            }
        }),
    );
}

fn salvar_com(ui: &Principal, f: &FormLer) {
    let est = estado();
    let mut e = est.borrow_mut();
    let hoje = e.hoje;
    let feito = FILA.with(|fila| {
        let fila = fila.borrow();
        let lido = fila.lidos.get(fila.i)?;
        let mime = leitura::mime(&lido.nome);
        let r = salvar_lido(&mut e.dados, &lido.l, f, (&lido.nome, mime), hoje, &mut crate::acesso::novo_id);
        Some(r.map(|s| {
            // demo não tem sessão: o arquivo não é guardado (os dados da demo não vão para o disco)
            let r = e.sessao.as_ref().map_or(Ok(()), |sess| {
                sess.guardar_anexo(s.anexo.as_str(), s.conta.as_str(), &lido.nome, mime, &lido.bytes)
            });
            if r.is_err() {
                // o arquivo não entrou: a conta não pode dizer que o tem
                for c in e.dados.contas.iter_mut().filter(|c| c.id == s.conta) {
                    c.anexos.iter_mut().for_each(|a| a.retain(|a| a.id != s.anexo));
                }
            }
            let falha = r.err().map(|erro| {
                format!("⚠️ A conta “{}” foi salva, mas o arquivo “{}” não: {}", s.resumo, lido.nome, erro.0)
            });
            (s.resumo, falha)
        }))
    });
    match feito {
        None => {}
        Some(Err(msg)) => servicos::avisar(ui, &format!("⚠️ {msg}")),
        Some(Ok((resumo, falha))) => {
            FILA.with(|f| {
                let mut f = f.borrow_mut();
                f.salvos.push(resumo);
                f.falhas.extend(falha);
                f.i += 1;
            });
            gravar(ui, &mut e);
            drop(e);
            mostrar_lido(ui);
        }
    }
}

fn fechar(ui: &Principal) {
    let falta = FILA.with(|f| {
        let f = f.borrow();
        f.lidos.len().saturating_sub(f.i)
    });
    if falta > 1 {
        let fraca = ui.as_weak();
        servicos::confirmar(
            ui,
            &format!("Fechar a conferência? {falta} documentos ainda não foram salvos."),
            move || {
                if let Some(ui) = fraca.upgrade() {
                    fechar_ler(&ui);
                }
            },
        );
    } else {
        fechar_ler(ui);
    }
}

pub fn ligar(ui: &Principal, inicial: &Estado) {
    ESTADO.with(|e| *e.borrow_mut() = Some(inicial.clone()));
    let ev = ui.global::<Ev>();
    let com_ui = |f: fn(&Principal)| {
        let fraca = ui.as_weak();
        move || {
            if let Some(ui) = fraca.upgrade() {
                f(&ui);
            }
        }
    };
    ev.on_escolher(com_ui(escolher));
    ev.on_salvar(com_ui(salvar));
    ev.on_fechar(com_ui(fechar));
    ev.on_recalcular(com_ui(mostrar_itens));
    ev.on_conta_mudou(com_ui(de_sempre));
    ev.on_pular(com_ui(|ui| {
        FILA.with(|f| f.borrow_mut().i += 1);
        mostrar_lido(ui);
    }));
    ev.on_usar_soma(com_ui(|ui| {
        let tot: Centavos = FILA.with(|f| f.borrow().itens.iter().map(|i| i.valor).sum());
        if tot.0 > 0 {
            ui.global::<Ev>().set_total(tot.numero().into());
        }
        mostrar_itens(ui);
    }));
    let fraca = ui.as_weak();
    ev.on_item(move |i, campo, v| {
        let Some(ui) = fraca.upgrade() else { return };
        let r =
            FILA.with(|f| editar_item(&mut f.borrow_mut().itens, usize::try_from(i).unwrap_or(usize::MAX), &campo, &v));
        if let Err(msg) = r {
            servicos::avisar(&ui, &format!("⚠️ {msg}"));
            ui.global::<Ev>().set_itens(modelo(Vec::new())); // volta o texto digitado ao valor de antes
        }
        mostrar_itens(&ui);
    });
    let fraca = ui.as_weak();
    ev.on_acao_item(move |acao, k| {
        let Some(ui) = fraca.upgrade() else { return };
        FILA.with(|f| mover_item(&mut f.borrow_mut().itens, &acao, usize::try_from(k).unwrap_or(usize::MAX)));
        mostrar_itens(&ui);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_import::comum::{Documento, Item};

    fn lido(total: i64, chave: &str) -> Leitura {
        Leitura {
            origem: "xml",
            tipo: "NFC-e".into(),
            d: Documento {
                loja: Some("Mercado Teste".into()),
                cnpj: Some("11222333000181".into()),
                cidade: Some("Campinas/SP".into()),
                itens: vec![Item { desc: "Arroz".into(), qtd: 1.0, un: None, valor: Centavos(total) }],
                data: Some("2026-12-10".into()),
                total: Some(Centavos(total)),
                chave: texto(chave),
                url: Some("https://sefaz".into()),
                ..Documento::default()
            },
            conf: 100,
            ..Leitura::default()
        }
    }

    fn form(total: &str) -> FormLer {
        FormLer {
            tipo: "NFC-e".into(),
            paga: true,
            pago_em: "10/12/2026".into(),
            de: Some(Lugar::Dinheiro),
            loja: "Mercado Teste".into(),
            cnpj: "11.222.333/0001-81".into(),
            data: "10/12/2026".into(),
            total: total.into(),
            itens: vec![
                ItemNota {
                    desc: "Arroz".into(),
                    qtd: Some(1.0),
                    un: None,
                    valor: Centavos(2_000),
                    extras: Extras::default(),
                },
                ItemNota {
                    desc: String::new(),
                    qtd: Some(1.0),
                    un: None,
                    valor: Centavos(0),
                    extras: Extras::default(),
                },
            ],
            ..FormLer::default()
        }
    }

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 15).expect("data")
    }

    #[test]
    fn avisa_nota_sem_produtos() {
        let mut l = Leitura { tipo: "NF-e".into(), ..Leitura::default() };
        assert!(sem_produtos(&l).is_some());
        l.d.itens.push(Item { desc: "Arroz".into(), qtd: 1.0, un: None, valor: Centavos(100) });
        assert!(sem_produtos(&l).is_none());
        assert!(sem_produtos(&Leitura { tipo: "Boleto".into(), ..Leitura::default() }).is_none());
    }

    #[test]
    fn salvar_cria_conta_nota_arquivo_e_loja() {
        let mut d = Dados::default();
        let mut seq = 0;
        let mut novo_id = || {
            seq += 1;
            Id(format!("id{seq}"))
        };
        let chave = "35261211222333000181650010000008911000012346";
        let l = lido(2_000, chave);
        let arq = ("a.xml", "text/xml");
        let sem_loja = FormLer { loja: " ".into(), ..form("20,00") };
        assert_eq!(
            salvar_lido(&mut d, &l, &sem_loja, arq, hoje(), &mut novo_id).unwrap_err(),
            "Informe o emitente ou estabelecimento."
        );
        let cnpj_ruim = FormLer { cnpj: "123".into(), ..form("20,00") };
        assert!(salvar_lido(&mut d, &l, &cnpj_ruim, arq, hoje(), &mut novo_id).is_err());
        let sem_banco = FormLer { de: None, ..form("20,00") };
        assert!(salvar_lido(&mut d, &l, &sem_banco, arq, hoje(), &mut novo_id).unwrap_err().starts_with("Escolha"));
        let amanha = FormLer { pago_em: "16/12/2026".into(), ..form("20,00") };
        assert!(salvar_lido(&mut d, &l, &amanha, arq, hoje(), &mut novo_id).unwrap_err().starts_with("Pago em"));
        assert!(d.contas.is_empty(), "com erro, nada é criado");
        let s = salvar_lido(&mut d, &l, &form("20,00"), arq, hoje(), &mut novo_id).unwrap();
        let c = &d.contas[0];
        assert_eq!((&c.id, c.desc.as_str(), c.valor, c.paga), (&s.conta, "Mercado Teste", Centavos(2_000), true));
        assert_eq!(c.paga_em, NaiveDate::from_ymd_opt(2026, 12, 10));
        assert_eq!(lugar(c.banco_id.as_ref(), &c.extras), Some(Lugar::Dinheiro));
        let nota = c.nota.as_ref().unwrap();
        assert_eq!(nota.chave.as_deref(), Some(chave));
        assert_eq!(nota.cidade.as_deref(), Some("Campinas/SP"));
        assert_eq!(nota.itens.as_ref().unwrap().len(), 1, "item em branco não entra");
        let anexo = &c.anexos.as_ref().unwrap()[0];
        assert_eq!((&anexo.id, anexo.doc.as_deref()), (&s.anexo, Some(grupo("NFC-e"))));
        assert_eq!(d.lojas.len(), 1, "a loja nova entrou no cadastro");
        assert_eq!(
            salvar_lido(&mut d, &l, &form("20,00"), arq, hoje(), &mut novo_id).unwrap_err(),
            "Este documento já foi enviado."
        );
    }

    #[test]
    fn liga_a_conta_ja_lancada() {
        let mut d = Dados::default();
        let venc = NaiveDate::from_ymd_opt(2026, 12, 12).expect("data");
        d.contas.push(Conta::nova(Id("luz".into()), "Conta de luz".into(), Centavos(15_000), venc));
        let l = lido(15_000, "");
        let op = opcoes_conta(&d, &l, hoje());
        assert_eq!(op[0].0, Some(Id("luz".into())), "a conta par vem primeiro");
        assert!(op[0].1.starts_with("🔗 Conta de luz"), "{}", op[0].1);
        assert_eq!(op[1].0, None, "depois, criar conta nova");
        (d.contas[0].banco_id, d.contas[0].cat_id) = (Some(Id("itau".into())), Some(Id("casa".into())));
        let f = FormLer {
            conta: op[0].0.clone(),
            tipo: "Fatura".into(),
            numero: "123".into(),
            cat: Some(Id("outra".into())),
            paga: false,
            ..form("163,20")
        };
        assert_eq!(valores_diferentes(&d, &f), Some((Centavos(16_320), Centavos(15_000))));
        assert_eq!(valores_diferentes(&d, &FormLer { total: "150,00".into(), ..f.clone() }), None);
        let mut trocada = d.clone();
        let mut novo_id = || Id("x".into());
        let com_troca = FormLer { trocar: true, ..f.clone() };
        salvar_lido(&mut trocada, &l, &com_troca, ("a.pdf", "application/pdf"), hoje(), &mut novo_id).unwrap();
        assert_eq!(trocada.contas[0].valor, Centavos(16_320));
        salvar_lido(&mut d, &l, &f, ("luz.pdf", "application/pdf"), hoje(), &mut novo_id).unwrap();
        assert_eq!(d.contas.len(), 1, "não criou outra conta");
        let c = &d.contas[0];
        assert_eq!((c.desc.as_str(), c.doc_fatura), ("Conta de luz", Some(true)));
        assert_eq!((c.valor, c.paga), (Centavos(15_000), false), "sem mandar trocar, o valor fica");
        let (banco, cat) = (c.banco_id.as_ref().map(Id::as_str), c.cat_id.as_ref().map(Id::as_str));
        assert_eq!((banco, cat), (Some("itau"), Some("casa")), "o banco e a categoria não mudam sozinhos");
        let nota = c.nota.as_ref().unwrap();
        assert_eq!(nota.chave.as_deref(), Some("Fatura-11222333000181-123"));
        assert_eq!(nota.numero.as_deref(), Some("123"));
    }

    #[test]
    fn resumo_do_xml() {
        let r =
            resumo_xml("<?xml version=\"1.0\"?><nfe:NFe><emit><xNome>Loja</xNome><CNPJ>123</CNPJ></emit></nfe:NFe>");
        assert_eq!(r, "xNome: Loja\nCNPJ: 123");
    }
}
