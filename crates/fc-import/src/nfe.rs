//! NF-e / NFC-e e CT-e em XML, iguais a `parseNFe` e `parseCTe`. Uma árvore mínima imita o
//! `getElementsByTagName` e o `textContent` do navegador.

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::comum::{Documento, Item, centavos, num, ou, round2, soma};

/// Elemento XML com o nome como está no arquivo (com prefixo, se houver).
#[derive(Debug, Default)]
pub(crate) struct No {
    nome: String,
    attrs: Vec<(String, String)>,
    filhos: Vec<Filho>,
}

#[derive(Debug)]
enum Filho {
    No(No),
    Texto(String),
}

fn entidade(nome: &str) -> String {
    match nome {
        "amp" => "&".into(),
        "lt" => "<".into(),
        "gt" => ">".into(),
        "quot" => "\"".into(),
        "apos" => "'".into(),
        n => n
            .strip_prefix("#x")
            .map_or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()), |h| u32::from_str_radix(h, 16).ok())
            .and_then(char::from_u32)
            .map_or_else(String::new, String::from),
    }
}

/// Lê o XML; `None` se estiver malformado (o navegador devolveria um documento de erro).
pub(crate) fn arvore(txt: &str) -> Option<No> {
    let mut r = Reader::from_str(txt);
    let mut pilha = vec![No::default()];
    loop {
        match r.read_event().ok()? {
            Event::Start(e) => {
                let mut n = No { nome: AsRef::<str>::as_ref(&e.name()).to_owned(), ..No::default() };
                for a in e.attributes().flatten() {
                    let v = a
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .map_or_else(|_| String::new(), std::borrow::Cow::into_owned);
                    n.attrs.push((AsRef::<str>::as_ref(&a.key).to_owned(), v));
                }
                // notas de verdade têm uns 10 níveis; milhares deles, feitos de propósito, derrubariam o app
                if pilha.len() > 200 {
                    return None;
                }
                pilha.push(n);
            }
            Event::Empty(e) => {
                let n = No { nome: AsRef::<str>::as_ref(&e.name()).to_owned(), ..No::default() };
                pilha.last_mut()?.filhos.push(Filho::No(n));
            }
            Event::End(_) => {
                let n = pilha.pop()?;
                pilha.last_mut()?.filhos.push(Filho::No(n));
            }
            Event::Text(t) => pilha.last_mut()?.filhos.push(Filho::Texto(t.xml10_content().into_owned())),
            Event::CData(c) => pilha.last_mut()?.filhos.push(Filho::Texto(c.xml10_content().into_owned())),
            Event::GeneralRef(g) => pilha.last_mut()?.filhos.push(Filho::Texto(entidade(&g.xml10_content()))),
            Event::Eof => break,
            _ => {}
        }
    }
    (pilha.len() == 1).then(|| pilha.pop()).flatten()
}

impl No {
    /// `getElementsByTagName(t)[0]`: o primeiro descendente com esse nome, em ordem de documento.
    pub(crate) fn el(&self, t: &str) -> Option<&No> {
        self.filhos.iter().find_map(|f| match f {
            Filho::No(n) if n.nome == t => Some(n),
            Filho::No(n) => n.el(t),
            Filho::Texto(_) => None,
        })
    }

    pub(crate) fn todos<'a>(&'a self, t: &str, out: &mut Vec<&'a No>) {
        for f in &self.filhos {
            if let Filho::No(n) = f {
                if n.nome == t {
                    out.push(n);
                }
                n.todos(t, out);
            }
        }
    }

    pub(crate) fn texto(&self) -> String {
        self.filhos
            .iter()
            .map(|f| match f {
                Filho::No(n) => n.texto(),
                Filho::Texto(t) => t.clone(),
            })
            .collect()
    }

    pub(crate) fn attr(&self, a: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == a).map(|(_, v)| v.as_str())
    }
}

/// `tx(pai, t)`: texto do primeiro `t` dentro de `pai`, sem espaços nas pontas.
fn tx(pai: Option<&No>, t: &str) -> String {
    pai.and_then(|p| p.el(t)).map_or(String::new(), |n| n.texto().trim().to_owned())
}

fn ou_str(a: String, b: impl FnOnce() -> String) -> String {
    if a.is_empty() { b() } else { a }
}

fn cidade(end: Option<&No>) -> String {
    [tx(end, "xMun"), tx(end, "UF")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/")
}

#[must_use]
pub fn parse_nfe(txt: &str) -> Option<Documento> {
    let xml = arvore(txt)?;
    let inf = xml.el("infNFe")?;
    let (emit, ide) = (inf.el("emit"), inf.el("ide"));
    let ender = emit.and_then(|e| e.el("enderEmit"));
    let mut dets = Vec::new();
    inf.todos("det", &mut dets);
    let itens: Vec<Item> = dets
        .iter()
        .map(|d| {
            let p = d.el("prod");
            Item {
                desc: tx(p, "xProd"),
                qtd: ou(num(&tx(p, "qCom")), 1.0),
                un: Some(tx(p, "uCom")),
                valor: centavos(round2(ou(num(&tx(p, "vProd")), 0.0) - ou(num(&tx(p, "vDesc")), 0.0))),
            }
        })
        .collect();
    let dh = ou_str(tx(ide, "dhEmi"), || tx(ide, "dEmi"));
    let vnf = num(&tx(inf.el("ICMSTot"), "vNF"));
    let total = if vnf == 0.0 || vnf.is_nan() { soma(&itens) } else { centavos(round2(vnf)) };
    let id = inf.attr("Id").unwrap_or_default();
    Some(Documento {
        loja: Some(ou_str(tx(emit, "xFant"), || tx(emit, "xNome"))),
        cnpj: Some(ou_str(tx(emit, "CNPJ"), || tx(emit, "CPF"))),
        cidade: Some(cidade(ender)),
        data: Some(dh.chars().take(10).collect()),
        total: Some(total),
        itens,
        chave: Some(id.strip_prefix("NFe").unwrap_or(id).to_owned()),
        modelo: Some(if tx(ide, "mod") == "65" { "NFC-e" } else { "NF-e" }.to_owned()),
        url: Some(tx(Some(&xml), "urlChave")),
        ..Documento::default()
    })
}

#[must_use]
pub fn parse_cte(txt: &str) -> Option<Documento> {
    let xml = arvore(txt)?;
    let inf = xml.el("infCte")?;
    let (emit, ide, vp) = (inf.el("emit"), inf.el("ide"), inf.el("vPrest"));
    let end = emit.and_then(|e| e.el("enderEmit"));
    let total = ou(ou(num(&tx(vp, "vTPrest")), num(&tx(vp, "vRec"))), 0.0);
    let id = inf.attr("Id").unwrap_or_default();
    let obs = if tx(ide, "xMunIni").is_empty() {
        String::new()
    } else {
        format!("Transporte {}/{} → {}/{}", tx(ide, "xMunIni"), tx(ide, "UFIni"), tx(ide, "xMunFim"), tx(ide, "UFFim"))
    };
    Some(Documento {
        loja: Some(ou_str(tx(emit, "xFant"), || tx(emit, "xNome"))),
        cnpj: Some(ou_str(tx(emit, "CNPJ"), || tx(emit, "CPF"))),
        cidade: Some(cidade(end)),
        data: Some(tx(ide, "dhEmi").chars().take(10).collect()),
        total: Some(centavos(round2(total))),
        itens: Vec::new(),
        numero: Some(tx(ide, "nCT")),
        chave: Some(id.strip_prefix("CTe").unwrap_or(id).to_owned()),
        modelo: Some("CT-e".into()),
        url: Some(String::new()),
        obs: Some(obs),
        ..Documento::default()
    })
}
