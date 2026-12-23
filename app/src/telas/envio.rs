//! "Enviar documentos" (`fDoc` e a conferência `dlgLer`): escolhe os arquivos, lê um por um fora da interface
//! (XML, PDF ou foto, com o OCR do Windows) e mostra tudo para conferir e editar antes de salvar.

use std::cell::RefCell;
use std::collections::VecDeque;

use chrono::NaiveDate;
use fc_core::data::{add_dias, data_br, dias};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Anexo, Conta, Dados, Extras, ItemNota, Nota};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::categorizacao::sugerir_cat;
use fc_core::regras::lancamentos::banco_padrao;
use fc_import::comum::{chave_valida, cnpj_valido, cpf_valido};
use fc_import::documento::Leitura;
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString};

use super::bancos::fmt_doc;
use super::comum::{gravar, indice, modelo, opcoes};
use super::contas::{cats_em_ordem, ler_data};
use super::lojas::acha_loja;
use super::notas::{MODELOS, atualizar, editar_item, eh_doc, grupo, linhas_itens, mover_item, texto_soma, vazio};
use crate::estado::Estado;
use crate::{Ev, Principal, leitura, servicos, trabalho};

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
    bancos: Vec<Id>,
    contas: Vec<Option<Id>>,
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
    ler_iso(s).map_or_else(String::new, |d| data_br(d, "%d/%m/%Y"))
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
        .map(|p| {
            (Some(p.id.clone()), format!("🔗 {} — {} (já lançada em {})", p.desc, p.valor, data_br(p.venc, "%d/%m/%Y")))
        })
        .into_iter()
        .collect();
    v.push((None, "➕ Criar conta nova".into()));
    v.extend(cs.into_iter().map(|c| {
        let paga = if c.paga { " (paga)" } else { "" };
        (Some(c.id.clone()), format!("{} — {} — {}{paga}", data_br(c.venc, "%d/%m/%Y"), c.desc, c.valor))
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
    pub banco: Option<Id>,
    pub conta: Option<Id>,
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
/// O aviso quando falta o emitente ou o valor, o CNPJ/CPF não confere ou o documento já foi enviado.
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
    // cupom: pago na hora da compra; numa fatura não dá para saber o dia (fica sem data)
    let pago_em = Some(data).filter(|p| *p == venc && *p <= hoje);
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
        let pos = d.contas.iter().position(|c| c.id == *id).ok_or("A conta escolhida não existe mais.")?;
        let c = &mut d.contas[pos];
        if f.cat.is_some() {
            c.cat_id.clone_from(&f.cat);
        }
        if f.banco.is_some() {
            c.banco_id.clone_from(&f.banco);
        }
        if f.paga && !c.paga {
            c.paga = true;
            c.paga_em = pago_em;
        }
        pos
    } else {
        let mut c = Conta::nova(novo_id(), loja.to_owned(), total, venc);
        c.paga = f.paga;
        c.paga_em = pago_em.filter(|_| f.paga);
        c.cat_id.clone_from(&f.cat);
        c.banco_id.clone_from(&f.banco);
        d.contas.push(c);
        d.contas.len() - 1
    };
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
        let bancos: Vec<(Id, String)> = bancos_ativos(d).map(|b| (b.id.clone(), b.nome.clone())).collect();
        ev.set_bancos(opcoes(
            std::iter::once("— nenhum —".into()).chain(bancos.iter().map(|(_, n)| n.into())).collect(),
        ));
        ev.set_banco(pos_mais_um(&bancos, banco_padrao(&d.cfg, &d.bancos, None)));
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
        fila.bancos = bancos.into_iter().map(|(id, _)| id).collect();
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
    ev.set_aberto(true);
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
    let salvos = FILA.with(|f| std::mem::take(&mut *f.borrow_mut()).salvos);
    if !salvos.is_empty() {
        servicos::avisar(ui, &format!("✅ {} documento(s) salvo(s): {}", salvos.len(), salvos.join(" · ")));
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
        FILA.with(|f| *f.borrow_mut() = Fila { lidos: feitos, ..Fila::default() });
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

fn escolher(ui: &Principal) {
    if ui.global::<Ev>().get_lendo() {
        return;
    }
    // só em testes (build de depuração): FC_ARQUIVOS="a;b" pula o diálogo, para os testes da janela
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_ARQUIVOS").ok()).flatten();
    let arqs = if let Some(lista) = teste {
        Some(lista.split(';').map(std::path::PathBuf::from).collect())
    } else {
        rfd::FileDialog::new()
            .set_title("Enviar documentos")
            .add_filter(
                "Notas, cupons, boletos e faturas",
                &["xml", "pdf", "jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "heif", "tif", "tiff"],
            )
            .pick_files()
    };
    let Some(arqs) = arqs else { return };
    let lista: VecDeque<(String, Vec<u8>)> = arqs
        .iter()
        .map(|p| {
            let nome = p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            // arquivo que não abre segue vazio: a leitura avisa e a pessoa preenche
            (nome, std::fs::read(p).unwrap_or_default())
        })
        .collect();
    let hoje = estado().borrow().hoje;
    let n = lista.len();
    ler_proximo(ui.as_weak(), lista, n, Vec::new(), hoje);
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
            banco: pega(&f.bancos, ev.get_banco()),
            conta: usize::try_from(ev.get_conta()).ok().and_then(|i| f.contas.get(i).cloned()).flatten(),
            obs: ev.get_obs().into(),
            itens: f.itens.clone(),
        }
    })
}

fn salvar(ui: &Principal) {
    let f = form(ui);
    let est = estado();
    let mut e = est.borrow_mut();
    let hoje = e.hoje;
    let feito = FILA.with(|fila| {
        let fila = fila.borrow();
        let lido = fila.lidos.get(fila.i)?;
        let mime = leitura::mime(&lido.nome);
        let r = salvar_lido(&mut e.dados, &lido.l, &f, (&lido.nome, mime), hoje, &mut crate::acesso::novo_id);
        Some(r.map(|s| {
            // demo não tem sessão: o arquivo não é guardado (os dados da demo não vão para o disco)
            let guardou = e.sessao.as_ref().is_none_or(|sess| {
                sess.guardar_anexo(s.anexo.as_str(), s.conta.as_str(), &lido.nome, mime, &lido.bytes).is_ok()
            });
            (s.resumo, guardou)
        }))
    });
    match feito {
        None => {}
        Some(Err(msg)) => servicos::avisar(ui, &format!("⚠️ {msg}")),
        Some(Ok((resumo, guardou))) => {
            if !guardou {
                servicos::avisar(ui, "⚠️ A conta foi salva, mas o arquivo não pôde ser guardado.");
            }
            FILA.with(|f| {
                let mut f = f.borrow_mut();
                f.salvos.push(resumo);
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
        let s = salvar_lido(&mut d, &l, &form("20,00"), arq, hoje(), &mut novo_id).unwrap();
        let c = &d.contas[0];
        assert_eq!((&c.id, c.desc.as_str(), c.valor, c.paga), (&s.conta, "Mercado Teste", Centavos(2_000), true));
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
        let f = FormLer { conta: op[0].0.clone(), tipo: "Fatura".into(), numero: "123".into(), ..form("150,00") };
        let mut novo_id = || Id("x".into());
        salvar_lido(&mut d, &l, &f, ("luz.pdf", "application/pdf"), hoje(), &mut novo_id).unwrap();
        assert_eq!(d.contas.len(), 1, "não criou outra conta");
        let c = &d.contas[0];
        assert_eq!((c.desc.as_str(), c.doc_fatura), ("Conta de luz", Some(true)));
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
