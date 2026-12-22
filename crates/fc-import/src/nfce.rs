//! Página da NFC-e na SEFAZ (modelo nacional usado pela maioria dos estados), igual a `parseNFCeHtml`.

use scraper::{ElementRef, Html, Selector};

use crate::comum::{Documento, Item, captura, centavos, ou, parse_valor, regex, round2, so_digitos, soma};

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("seletor fixo")
}

/// `textContent` com os espaços juntados.
fn t(el: Option<ElementRef<'_>>) -> String {
    el.map_or(String::new(), |e| regex!(r"\s+").replace_all(&e.text().collect::<String>(), " ").trim().to_owned())
}

fn primeiro<'a>(tr: ElementRef<'a>, s: &Selector) -> Option<ElementRef<'a>> {
    tr.select(s).next()
}

fn numero(s: &str) -> f64 {
    ou(parse_valor(&regex!(r"^[^\d-]*").replace(s, "")), 0.0)
}

#[must_use]
pub fn parse_nfce_html(html: &str) -> Option<Documento> {
    let doc = Html::parse_document(html);
    let (tit, qtd, un, valor) = (sel(".txtTit"), sel(".Rqtd"), sel(".RUN"), sel(".valor"));
    let linhas: Vec<ElementRef<'_>> =
        doc.select(&sel("#tabResult tr")).filter(|tr| primeiro(*tr, &tit).is_some()).collect();
    if linhas.is_empty() {
        return None;
    }
    let itens: Vec<Item> = linhas
        .iter()
        .map(|tr| Item {
            desc: t(primeiro(*tr, &tit)),
            qtd: ou(numero(&t(primeiro(*tr, &qtd))), 1.0),
            un: Some(regex!(r"(?i)^UN:?\s*").replace(&t(primeiro(*tr, &un)), "").into_owned()),
            valor: centavos(round2(numero(&t(primeiro(*tr, &valor))))),
        })
        .collect();
    let corpo = t(doc.select(&sel("body")).next());
    let em = regex!(r"(?i)Emiss[aã]o:?\s*(\d{2})/(\d{2})/(\d{4})").captures(corpo.as_str()).ok().flatten();
    let pagar = doc
        .select(&sel("#totalNota .totalNumb"))
        .find(|x| x.parent().and_then(ElementRef::wrap).is_some_and(|p| t(Some(p)).to_lowercase().contains("a pagar")));
    let total = numero(&t(pagar));
    Some(Documento {
        loja: Some(t(doc.select(&sel("#u20, .txtTopo")).next())),
        cnpj: Some(so_digitos(captura(regex!(r"(?i)CNPJ:?\s*([\d./-]{14,18})"), &corpo, 1).unwrap_or_default())),
        cidade: Some(String::new()),
        itens: itens.clone(),
        data: Some(em.map_or(String::new(), |m| format!("{}-{}-{}", &m[3], &m[2], &m[1]))),
        total: Some(if total == 0.0 { soma(&itens) } else { centavos(round2(total)) }),
        ..Documento::default()
    })
}
