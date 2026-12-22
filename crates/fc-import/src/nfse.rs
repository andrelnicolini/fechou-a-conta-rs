//! NFS-e em XML (padrão ABRASF e nacional), igual a `parseNFSe`: lido por expressões, como no original.

use crate::comum::{Documento, acha, captura, centavos, parse_float, re, regex, round2, so_digitos};

/// `tag(src, ...nomes)`: texto da primeira tag com um desses nomes (com ou sem prefixo de namespace).
fn tag(src: &str, nomes: &[&str]) -> String {
    nomes
        .iter()
        .find_map(|n| {
            captura(&re(&format!(r"(?i)<(?:\w+:)?{n}(?:\s[^>]*)?>([^<]+)</")), src, 1).map(|s| s.trim().to_owned())
        })
        .unwrap_or_default()
}

#[must_use]
pub fn parse_nfse(txt: &str) -> Option<Documento> {
    let prest = regex!(r"(?i)<(?:\w+:)?(PrestadorServico|Prestador|emit)[\s>][\s\S]*?</(?:\w+:)?\1>")
        .find(txt)
        .ok()
        .flatten()
        .map_or(txt, |m| m.as_str());
    let total = round2(parse_float(&tag(txt, &["ValorLiquidoNfse", "vLiq", "ValorServicos", "vServ", "ValorTotal"])));
    if total == 0.0 || total.is_nan() {
        return None;
    }
    let cnpj = so_digitos(&tag(prest, &["Cnpj", "CNPJ"]));
    let numero = tag(txt, &["nNFSe", "Numero"]);
    let d: String = tag(txt, &["DataEmissao", "dhEmi", "dCompet", "Competencia"]).chars().take(10).collect();
    let chave = Some(tag(txt, &["chNFSe", "CodigoVerificacao"]))
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| if numero.is_empty() { String::new() } else { format!("NFSe-{cnpj}-{numero}") });
    Some(Documento {
        loja: Some(tag(prest, &["RazaoSocial", "xNome", "NomeFantasia"])),
        cnpj: Some(cnpj),
        cidade: Some(String::new()),
        itens: Vec::new(),
        data: Some(if acha(regex!(r"^\d{4}-\d\d-\d\d$"), &d) { d } else { String::new() }),
        total: Some(centavos(total)),
        chave: Some(chave),
        modelo: Some("NFS-e".into()),
        url: Some(String::new()),
        ..Documento::default()
    })
}
