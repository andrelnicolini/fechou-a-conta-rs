//! Configurações › Meu perfil (parte 2): as listas `LISTAS_EU` — endereços (com CEP pelo `ViaCEP`), telefones e
//! e-mails, contatos de emergência e redes. Cada uma vira cartões (⭐ principal, 📋 copiar, ✏️ editar, 🗑️ excluir)
//! e um formulário embaixo, que vira edição. Ficam em `eu[0].<lista>`, como no original.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;

use fc_core::entidades::{Dados, Eu};
use fc_report::csv::Cel;
use serde_json::{Map, Value};
use slint::ComponentHandle;

use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{gravar, modelo};
use crate::{CampoEuF, CardEu, CardMural, CfEuL, LinhaEuF, LinhaMural, ListaEuV, Principal, servicos};

struct Campo {
    k: &'static str,
    rot: &'static str,
    /// Com opções vira lista de escolha (a primeira é o padrão; "—" grava vazio).
    opcoes: &'static [&'static str],
    dica: &'static str,
    obrigatorio: bool,
}

const fn c(k: &'static str, rot: &'static str, dica: &'static str, obrigatorio: bool) -> Campo {
    Campo { k, rot, opcoes: &[], dica, obrigatorio }
}

const fn sel(k: &'static str, rot: &'static str, opcoes: &'static [&'static str]) -> Campo {
    Campo { k, rot, opcoes, dica: "", obrigatorio: false }
}

struct Lista {
    k: &'static str,
    titulo: &'static str,
    vazio: &'static str,
    item: &'static str,
    novo: &'static str,
    botao: &'static str,
    /// Os campos, de dois em dois por linha.
    campos: &'static [Campo],
}

const UFS: [&str; 28] = [
    "—", "AC", "AL", "AM", "AP", "BA", "CE", "DF", "ES", "GO", "MA", "MG", "MS", "MT", "PA", "PB", "PE", "PI", "PR",
    "RJ", "RN", "RO", "RR", "RS", "SC", "SE", "SP", "TO",
];

const LISTAS: [Lista; 4] = [
    Lista {
        k: "enderecos",
        titulo: "🏠 Endereços",
        vazio: "Nenhum endereço ainda.",
        item: "Endereço",
        novo: "Novo endereço",
        botao: "Adicionar endereço",
        campos: &[
            sel("tipo", "Tipo", &["Casa", "Cobrança", "Outro", "Trabalho"]),
            c("cep", "CEP", "00000-000", false),
            c("numero", "Número", "", false),
            c("rua", "Rua / avenida", "", true),
            c("compl", "Complemento", "Ex.: apto 32, bloco B", false),
            c("bairro", "Bairro", "", false),
            c("cidade", "Cidade", "", false),
            sel("uf", "UF", &UFS),
        ],
    },
    Lista {
        k: "contatos",
        titulo: "📞 Telefones e e-mails",
        vazio: "Nenhum telefone ou e-mail ainda.",
        item: "Contato",
        novo: "Novo telefone ou e-mail",
        botao: "Adicionar contato",
        campos: &[
            sel("tipo", "Tipo", &["Celular", "E-mail", "Fixo", "Trabalho", "WhatsApp"]),
            c("valor", "Número ou e-mail", "(11) 98765-4321", true),
        ],
    },
    Lista {
        k: "emergencia",
        titulo: "🆘 Contatos de emergência",
        vazio: "Nenhum contato de emergência ainda.",
        item: "Contato de emergência",
        novo: "Nova pessoa de confiança",
        botao: "Adicionar contato de emergência",
        campos: &[
            c("nome", "Nome", "", true),
            c("parentesco", "Parentesco", "Ex.: Mãe", false),
            c("tel", "Telefone", "(11) 98765-4321", true),
        ],
    },
    Lista {
        k: "redes",
        titulo: "🌐 Redes sociais e site",
        vazio: "Nenhuma rede ou site ainda.",
        item: "Rede",
        novo: "Nova rede ou site",
        botao: "Adicionar rede",
        campos: &[
            sel(
                "tipo",
                "Rede",
                &["Facebook", "Instagram", "LinkedIn", "Outro", "Site", "TikTok", "X (Twitter)", "YouTube"],
            ),
            c("valor", "Usuário ou endereço", "@seuusuario ou https://…", true),
        ],
    },
];

/// O formulário de cada lista: o que está digitado, o item em edição e a linha do CEP.
#[derive(Default)]
struct Rascunho {
    id: Option<String>,
    campos: BTreeMap<String, String>,
    info: String,
    /// Muda quando o app troca o que está no formulário (a tela devolve o texto aos campos).
    versao: i32,
}

thread_local! {
    static RASCUNHO: RefCell<[Rascunho; 4]> = RefCell::default();
}

const INFO_CEP: &str = "Preenche rua, bairro e cidade sozinho.";

fn s<'a>(x: &'a Map<String, Value>, k: &str) -> &'a str {
    x.get(k).and_then(Value::as_str).unwrap_or("")
}

fn so_digitos(v: &str) -> String {
    v.chars().filter(char::is_ascii_digit).collect()
}

/// `encaixa` com a máscara de telefone do original (11 dígitos = celular).
pub fn mascara_tel(v: &str) -> String {
    let mut d = so_digitos(v);
    // número colado com o código do Brasil na frente
    if (12..=13).contains(&d.len()) && d.starts_with("55") {
        d.drain(..2);
    }
    let v = d.as_str();
    let m = if d.len() > 10 { "(##) #####-####" } else { "(##) ####-####" };
    super::eu::mascara(v, m)
}

fn itens(d: &Dados, lista: &str) -> Vec<Map<String, Value>> {
    d.eu.first()
        .and_then(|e| e.extras.get(lista))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_object().cloned())
        .collect()
}

fn guardar(d: &mut Dados, lista: &str, v: Vec<Map<String, Value>>) {
    if d.eu.is_empty() {
        d.eu.push(Eu::default());
    }
    d.eu[0].extras.insert(lista.into(), Value::Array(v.into_iter().map(Value::Object).collect()));
}

/// Quem disputa o "principal": um endereço; um telefone e um e-mail. Emergência e redes não têm.
fn grupo(lista: &str, x: &Map<String, Value>) -> Option<&'static str> {
    match lista {
        "enderecos" => Some("end"),
        "contatos" => Some(if s(x, "tipo") == "E-mail" { "email" } else { "tel" }),
        _ => None,
    }
}

/// `card`: título, linha e linha de baixo.
fn cartao(lista: &str, x: &Map<String, Value>) -> (String, String, String) {
    let junta =
        |partes: &[String], sep: &str| partes.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(sep);
    match lista {
        "enderecos" => {
            let mut linha = s(x, "rua").to_owned();
            if !s(x, "numero").is_empty() {
                let _ = write!(linha, ", {}", s(x, "numero"));
            }
            if !s(x, "compl").is_empty() {
                let _ = write!(linha, " — {}", s(x, "compl"));
            }
            let cidade = if s(x, "cidade").is_empty() {
                String::new()
            } else if s(x, "uf").is_empty() {
                s(x, "cidade").to_owned()
            } else {
                format!("{}/{}", s(x, "cidade"), s(x, "uf"))
            };
            let cep = if s(x, "cep").is_empty() { String::new() } else { format!("CEP {}", s(x, "cep")) };
            (format!("🏠 {}", s(x, "tipo")), linha, junta(&[s(x, "bairro").to_owned(), cidade, cep], " · "))
        }
        "contatos" => {
            let icone = match s(x, "tipo") {
                "Celular" => "📱",
                "WhatsApp" => "💬",
                "Fixo" => "☎️",
                "Trabalho" => "🏢",
                "E-mail" => "✉️",
                _ => "📞",
            };
            (format!("{icone} {}", s(x, "tipo")), s(x, "valor").to_owned(), String::new())
        }
        "emergencia" => (format!("🆘 {}", s(x, "nome")), s(x, "tel").to_owned(), s(x, "parentesco").to_owned()),
        _ => (format!("🌐 {}", s(x, "tipo")), s(x, "valor").to_owned(), String::new()),
    }
}

/// `texto`: o que vai para a área de transferência (e para a pergunta de excluir).
fn texto(lista: &str, x: &Map<String, Value>) -> String {
    match lista {
        "enderecos" => {
            let mut t = s(x, "rua").to_owned();
            for (k, pre) in [("numero", ", "), ("compl", " - "), ("bairro", " - "), ("cidade", ", "), ("uf", "/")] {
                if !s(x, k).is_empty() {
                    let _ = write!(t, "{pre}{}", s(x, k));
                }
            }
            if !s(x, "cep").is_empty() {
                let _ = write!(t, " - CEP {}", s(x, "cep"));
            }
            t
        }
        "emergencia" => {
            let par = if s(x, "parentesco").is_empty() { String::new() } else { format!(" ({})", s(x, "parentesco")) };
            format!("{}{par}: {}", s(x, "nome"), s(x, "tel"))
        }
        _ => s(x, "valor").to_owned(),
    }
}

/// `validar` + campos obrigatórios + máscaras. Devolve o item pronto (sem `id`).
fn preparar(l: &Lista, r: &BTreeMap<String, String>) -> Result<Map<String, Value>, String> {
    let mut x = Map::new();
    for c in l.campos {
        let v = r.get(c.k).map_or("", |v| v.trim());
        let v = if c.opcoes.is_empty() {
            v.to_owned()
        } else if v.is_empty() {
            c.opcoes[0].replace('—', "")
        } else {
            v.replace('—', "")
        };
        if c.obrigatorio && v.is_empty() {
            return Err(format!("Preencha {}.", c.rot.to_lowercase()));
        }
        x.insert(c.k.into(), v.into());
    }
    let tel_ok = |v: &str| so_digitos(v).len() >= 10;
    match l.k {
        "enderecos" if !s(&x, "cep").is_empty() => {
            let cep = super::eu::mascara(s(&x, "cep"), "#####-###");
            x.insert("cep".into(), cep.into());
        }
        "contatos" if s(&x, "tipo") == "E-mail" => {
            let v = s(&x, "valor");
            let ok = v.split_once('@').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !v.contains(char::is_whitespace)
                    && b.split_once('.').is_some_and(|(c, d)| !c.is_empty() && !d.is_empty())
            });
            if !ok {
                return Err("Confira o e-mail.".into());
            }
        }
        "contatos" | "emergencia" => {
            let campo = if l.k == "contatos" { "valor" } else { "tel" };
            if !tel_ok(s(&x, campo)) {
                return Err("Confira o telefone: DDD + número.".into());
            }
            let m = mascara_tel(s(&x, campo));
            x.insert(campo.into(), m.into());
        }
        _ => {}
    }
    Ok(x)
}

/// Adiciona ou altera (`id`); o primeiro de cada grupo vira principal. `true` se alterou.
fn salvar_item(d: &mut Dados, li: usize, id: Option<&str>, novo: Map<String, Value>) -> bool {
    let k = LISTAS[li].k;
    let mut v = itens(d, k);
    let g = grupo(k, &novo);
    let alterou = if let Some(item) = id.and_then(|id| v.iter_mut().find(|item| s(item, "id") == id)) {
        for (a, b) in novo {
            item.insert(a, b);
        }
        true
    } else {
        let mut item = novo;
        item.insert("id".into(), crate::acesso::novo_id().0.into());
        if g.is_some() {
            let tem = v.iter().any(|y| y.get("principal") == Some(&Value::Bool(true)) && grupo(k, y) == g);
            item.insert("principal".into(), (!tem).into());
        }
        v.push(item);
        false
    };
    // mudou de grupo (ex.: celular virou e-mail) e o outro grupo já tem principal
    if alterou && let Some(i) = id.and_then(|id| v.iter().position(|item| s(item, "id") == id)) {
        let g = grupo(k, &v[i]);
        let outro = v
            .iter()
            .enumerate()
            .any(|(j, y)| j != i && y.get("principal") == Some(&Value::Bool(true)) && grupo(k, y) == g);
        if outro && v[i].get("principal") == Some(&Value::Bool(true)) {
            v[i].insert("principal".into(), false.into());
        }
    }
    guardar(d, k, v);
    alterou
}

fn tornar_principal(dados: &mut Dados, li: usize, i: usize) {
    let k = LISTAS[li].k;
    let mut v = itens(dados, k);
    let Some(g) = v.get(i).and_then(|x| grupo(k, x)) else { return };
    for (j, y) in v.iter_mut().enumerate() {
        if grupo(k, y) == Some(g) {
            y.insert("principal".into(), (j == i).into());
        }
    }
    guardar(dados, k, v);
}

fn excluir(dados: &mut Dados, li: usize, i: usize) {
    let k = LISTAS[li].k;
    let mut v = itens(dados, k);
    if i >= v.len() {
        return;
    }
    let x = v.remove(i);
    if x.get("principal") == Some(&Value::Bool(true))
        && let Some(outro) = v.iter_mut().find(|y| grupo(k, y) == grupo(k, &x))
    {
        outro.insert("principal".into(), true.into());
    }
    guardar(dados, k, v);
}

fn card(l: &Lista, x: &Map<String, Value>) -> CardEu {
    let (tit, linha, sub) = cartao(l.k, x);
    CardEu {
        tit: tit.into(),
        linha: linha.into(),
        sub: sub.into(),
        principal: x.get("principal") == Some(&Value::Bool(true)),
        pode_principal: grupo(l.k, x).is_some(),
        link: l.k == "redes" && s(x, "valor").starts_with("https://"),
        copia: texto(l.k, x).into(),
    }
}

/// Cada lista com as linhas dela, para "Baixar meus dados".
pub(super) fn para_pdf(d: &Dados) -> Vec<(&'static str, Vec<Vec<Cel>>)> {
    let sem_icone = |t: &str| t.split_once(' ').map_or(t, |x| x.1).to_owned();
    LISTAS
        .iter()
        .map(|l| {
            let linha = |x: &Map<String, Value>| {
                let (tit, dado, det) = cartao(l.k, x);
                vec![Cel::Txt(sem_icone(&tit)), Cel::Txt(dado), Cel::Txt(det)]
            };
            (l.titulo.split_once(' ').map_or(l.titulo, |x| x.1), itens(d, l.k).iter().map(linha).collect())
        })
        .collect()
}

/// Larga o que estava sendo digitado em todas as listas.
pub(super) fn esvaziar() {
    (0..LISTAS.len()).for_each(limpar);
}

/// Os cartões do mural, de todas as listas; a lista vazia aparece com um traço.
fn mural(d: &Dados) -> Vec<CardMural> {
    let n = |x: usize| i32::try_from(x).unwrap_or(0);
    let mut v = Vec::new();
    for (li, l) in LISTAS.iter().enumerate() {
        let itens = itens(d, l.k);
        if itens.is_empty() {
            let c = CardEu { tit: l.titulo.into(), linha: "—".into(), ..CardEu::default() };
            v.push(CardMural { li: n(li), i: 0, vazio: true, c });
        }
        v.extend(itens.iter().enumerate().map(|(i, x)| CardMural { li: n(li), i: n(i), vazio: false, c: card(l, x) }));
    }
    v
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let cards = mural(d);
    ui.global::<CfEuL>().set_mural(modelo(
        cards.chunks(super::eu::por_linha(cards.len())).map(|l| LinhaMural { cards: modelo(l.to_vec()) }).collect(),
    ));
    let listas = RASCUNHO.with(|r| {
        let r = r.borrow();
        LISTAS
            .iter()
            .zip(r.iter())
            .map(|(l, rasc)| {
                let cards = itens(d, l.k).iter().map(|x| card(l, x)).collect();
                let email = rasc.campos.get("tipo").map(String::as_str) == Some("E-mail");
                let campos: Vec<CampoEuF> = l
                    .campos
                    .iter()
                    .map(|c| {
                        let valor = rasc.campos.get(c.k).cloned().unwrap_or_default();
                        let atual =
                            c.opcoes.iter().position(|o| *o == valor || (valor.is_empty() && *o == "—")).unwrap_or(0);
                        let dica =
                            if l.k == "contatos" && c.k == "valor" && email { "voce@exemplo.com" } else { c.dica };
                        CampoEuF {
                            k: c.k.into(),
                            rotulo: c.rot.into(),
                            valor: valor.into(),
                            opcoes: modelo(c.opcoes.iter().map(|o| (*o).into()).collect()),
                            atual: i32::try_from(atual).unwrap_or(0),
                            dica: dica.into(),
                        }
                    })
                    .collect();
                let linhas = campos.chunks(2).map(|par| LinhaEuF { campos: modelo(par.to_vec()) }).collect();
                let editando = rasc.id.as_ref().and_then(|id| itens(d, l.k).into_iter().find(|x| s(x, "id") == id));
                let form_tit = editando.as_ref().map_or_else(
                    || l.novo.to_owned(),
                    |x| format!("Editando: {}", texto(l.k, x).chars().take(60).collect::<String>()),
                );
                let info =
                    if l.k == "enderecos" && rasc.info.is_empty() { INFO_CEP.to_owned() } else { rasc.info.clone() };
                ListaEuV {
                    titulo: l.titulo.into(),
                    vazio: l.vazio.into(),
                    cards: modelo(cards),
                    form_tit: form_tit.into(),
                    editando: editando.is_some(),
                    versao: rasc.versao,
                    botao: if editando.is_some() { "Salvar alterações" } else { l.botao }.into(),
                    linhas: modelo(linhas),
                    info: info.into(),
                }
            })
            .collect()
    });
    ui.global::<CfEuL>().set_listas(modelo(listas));
}

fn redesenhar(ui: &Principal, est: &Estado) {
    mostrar(ui, &est.borrow());
}

fn limpar(li: usize) {
    RASCUNHO.with(|r| {
        let mut r = r.borrow_mut();
        let versao = r[li].versao + 1;
        r[li] = Rascunho { versao, ..Rascunho::default() };
    });
}

/// CEP com 8 dígitos no formulário de endereço: busca no `ViaCEP` em segundo plano.
fn buscar_cep(ui: &Principal, est: &Estado, cep: String) {
    RASCUNHO.with(|r| "Buscando o CEP…".clone_into(&mut r.borrow_mut()[0].info));
    redesenhar(ui, est);
    let fraca = ui.as_weak();
    crate::trabalho::em_segundo_plano(
        move || fc_import::cep::buscar(&cep).map(|e| (cep, e)),
        move |res| {
            let Some(ui) = fraca.upgrade() else { return };
            RASCUNHO.with(|r| {
                let mut r = r.borrow_mut();
                let rasc = &mut r[0];
                let info = match res {
                    // digitou outro CEP enquanto buscava
                    Ok((cep, _))
                        if so_digitos(rasc.campos.get("cep").map_or("", String::as_str)) != so_digitos(&cep) =>
                    {
                        return;
                    }
                    Ok((_, None)) => "CEP não encontrado: preencha à mão.",
                    Ok((_, Some(end))) => {
                        for (k, v) in [
                            ("rua", end.logradouro),
                            ("bairro", end.bairro),
                            ("cidade", end.localidade),
                            ("uf", end.uf),
                        ] {
                            if !v.is_empty() {
                                rasc.campos.insert(k.into(), v);
                            }
                        }
                        rasc.versao += 1;
                        "✅ Preenchido pelo CEP. Falta o número."
                    }
                    Err(_) => "Sem internet agora: preencha à mão.",
                };
                info.clone_into(&mut rasc.info);
            });
            // o estado não atravessa threads: pega o da interface de volta
            redesenhar(&ui, &crate::acesso::tela::estado());
        },
    );
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cfg = ui.global::<CfEuL>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cfg.on_campo(move |li, k, v| {
        let Some(ui) = fraca.upgrade() else { return };
        let Ok(li) = usize::try_from(li) else { return };
        let Some(l) = LISTAS.get(li) else { return };
        let escolha = l.campos.iter().any(|c| c.k == k.as_str() && !c.opcoes.is_empty());
        RASCUNHO.with(|r| r.borrow_mut()[li].campos.insert(k.to_string(), v.to_string()));
        if l.k == "enderecos" && k == "cep" && so_digitos(&v).len() == 8 {
            buscar_cep(&ui, &est, v.to_string());
        } else if escolha {
            // a escolha muda a dica do campo ao lado (ex.: e-mail)
            redesenhar(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cfg.on_salvar(move |li| {
        let Some(ui) = fraca.upgrade() else { return };
        let Ok(li) = usize::try_from(li) else { return };
        let Some(l) = LISTAS.get(li) else { return };
        let (id, campos) = RASCUNHO.with(|r| {
            let r = r.borrow();
            (r[li].id.clone(), r[li].campos.clone())
        });
        match preparar(l, &campos) {
            Err(aviso) => servicos::avisar(&ui, &format!("⚠️ {aviso}")),
            Ok(x) => {
                limpar(li);
                let mut e = est.borrow_mut();
                let alterou = salvar_item(&mut e.dados, li, id.as_deref(), x);
                gravar(&ui, &mut e);
                let aviso =
                    if alterou { format!("💾 {} alterado", l.item) } else { format!("✅ {} adicionado", l.item) };
                servicos::avisar(&ui, &aviso);
            }
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cfg.on_cancelar(move |li| {
        let Some(ui) = fraca.upgrade() else { return };
        if let Ok(li) = usize::try_from(li) {
            limpar(li);
            redesenhar(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cfg.on_acao(move |li, i, acao| {
        let Some(ui) = fraca.upgrade() else { return };
        let (Ok(li), Ok(i)) = (usize::try_from(li), usize::try_from(i)) else { return };
        let Some(l) = LISTAS.get(li) else { return };
        let Some(x) = itens(&est.borrow().dados, l.k).into_iter().nth(i) else { return };
        match acao.as_str() {
            "principal" => {
                let mut e = est.borrow_mut();
                tornar_principal(&mut e.dados, li, i);
                gravar(&ui, &mut e);
                servicos::avisar(&ui, "⭐ Agora é o principal");
            }
            "abrir" => {
                let _ = open::that_detached(s(&x, "valor"));
            }
            "editar" => {
                RASCUNHO.with(|r| {
                    let mut r = r.borrow_mut();
                    r[li].id = Some(s(&x, "id").to_owned());
                    r[li].campos = l.campos.iter().map(|c| (c.k.to_owned(), s(&x, c.k).to_owned())).collect();
                    r[li].info.clear();
                    r[li].versao += 1;
                });
                redesenhar(&ui, &est);
            }
            "excluir" => {
                let (fraca, est) = (ui.as_weak(), est.clone());
                servicos::confirmar(&ui, &format!("Excluir “{}”?", texto(l.k, &x)), move || {
                    let Some(ui) = fraca.upgrade() else { return };
                    let mut e = est.borrow_mut();
                    excluir(&mut e.dados, li, i);
                    gravar(&ui, &mut e);
                    servicos::avisar(&ui, "🗑️ Excluído");
                });
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(pares: &[(&str, &str)]) -> BTreeMap<String, String> {
        pares.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    #[test]
    fn listas_principal_mascaras_e_validacao() {
        let mut d = crate::acesso::dados_novos();
        // contatos: o primeiro telefone e o primeiro e-mail viram principal
        assert!(preparar(&LISTAS[1], &r(&[("valor", "1234")])).is_err());
        assert!(preparar(&LISTAS[1], &r(&[("tipo", "E-mail"), ("valor", "ana@")])).is_err());
        let tel = preparar(&LISTAS[1], &r(&[("valor", "11987654321")])).unwrap();
        assert_eq!(s(&tel, "valor"), "(11) 98765-4321");
        assert_eq!(s(&tel, "tipo"), "Celular", "a primeira opção é o padrão");
        salvar_item(&mut d, 1, None, tel);
        let fixo = preparar(&LISTAS[1], &r(&[("tipo", "Fixo"), ("valor", "1133334444")])).unwrap();
        assert_eq!(s(&fixo, "valor"), "(11) 3333-4444");
        salvar_item(&mut d, 1, None, fixo);
        salvar_item(&mut d, 1, None, preparar(&LISTAS[1], &r(&[("tipo", "E-mail"), ("valor", "ana@ex.com")])).unwrap());
        let p: Vec<bool> = itens(&d, "contatos").iter().map(|x| x["principal"] == true).collect();
        assert_eq!(p, [true, false, true]);
        tornar_principal(&mut d, 1, 1);
        let p: Vec<bool> = itens(&d, "contatos").iter().map(|x| x["principal"] == true).collect();
        assert_eq!(p, [false, true, true], "o e-mail continua principal do grupo dele");
        excluir(&mut d, 1, 1);
        let p: Vec<bool> = itens(&d, "contatos").iter().map(|x| x["principal"] == true).collect();
        assert_eq!(p, [true, true], "excluiu o principal: o outro telefone assume");

        // endereço: rua obrigatória, CEP com máscara, UF "—" grava vazio
        assert!(preparar(&LISTAS[0], &r(&[("cep", "01001000")])).is_err());
        let end = preparar(
            &LISTAS[0],
            &r(&[("cep", "01001000"), ("rua", "Praça da Sé"), ("numero", "1"), ("cidade", "São Paulo"), ("uf", "SP")]),
        )
        .unwrap();
        assert_eq!(s(&end, "cep"), "01001-000");
        assert_eq!(texto("enderecos", &end), "Praça da Sé, 1, São Paulo/SP - CEP 01001-000");
        let (_, linha, sub) = cartao("enderecos", &end);
        assert_eq!((linha.as_str(), sub.as_str()), ("Praça da Sé, 1", "São Paulo/SP · CEP 01001-000"));
        assert_eq!(s(&preparar(&LISTAS[0], &r(&[("rua", "X"), ("uf", "—")])).unwrap(), "uf"), "");

        // editar: muda o item e não cria outro
        salvar_item(&mut d, 0, None, end);
        let id = s(&itens(&d, "enderecos")[0], "id").to_owned();
        let mut novo = preparar(&LISTAS[0], &r(&[("rua", "Rua Nova")])).unwrap();
        novo.remove("principal");
        assert!(salvar_item(&mut d, 0, Some(&id), novo));
        assert_eq!(itens(&d, "enderecos").len(), 1);
        assert_eq!(s(&itens(&d, "enderecos")[0], "rua"), "Rua Nova");

        let emerg =
            preparar(&LISTAS[2], &r(&[("nome", "Maria"), ("parentesco", "Mãe"), ("tel", "11987654321")])).unwrap();
        assert_eq!(texto("emergencia", &emerg), "Maria (Mãe): (11) 98765-4321");
        // mural: 1 endereço, 2 contatos, e um traço para cada lista vazia
        let m: Vec<(i32, bool)> = mural(&d).iter().map(|c| (c.li, c.vazio)).collect();
        assert_eq!(m, [(0, false), (1, false), (1, false), (2, true), (3, true)]);
    }
}
