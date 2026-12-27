//! Regras de `categorizacao`: chave da descrição e categorias aprendidas.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// `semAcento`: sem acentos, minúsculas, sem espaços nas pontas.
#[must_use]
pub fn sem_acento(s: &str) -> String {
    let t: String = s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase();
    t.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_owned()
}

/// `chaveDesc`: descrição sem números e pontuação, para "PIX ENEL 12/11" e "Pix Enel 10/12" virarem a mesma chave.
#[must_use]
pub fn chave_desc(desc: &str) -> String {
    let base = sem_acento(desc);
    let trocado: String =
        base.chars().map(|c| if c.is_ascii_digit() || "/.,:;()*#_-".contains(c) { ' ' } else { c }).collect();
    let junto = trocado.split_whitespace().collect::<Vec<_>>().join(" ");
    // slice(0, 60) do JS conta unidades UTF-16
    let mut n = 0;
    junto
        .chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= 60
        })
        .collect()
}

fn tamanho_js(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// `aprender`: guarda (ou troca) a categoria da chave da descrição. Devolve se mudou.
pub fn aprender(d: &mut crate::entidades::Dados, desc: &str, cat_id: &crate::id::Id) -> bool {
    let k = chave_desc(desc);
    if tamanho_js(&k) < 3 || cat_id.as_str().is_empty() {
        return false;
    }
    match d.regras.iter_mut().find(|r| r.chave == k) {
        Some(r) if r.cat_id == *cat_id => false,
        Some(r) => {
            r.cat_id = cat_id.clone();
            true
        }
        None => {
            d.regras.push(crate::entidades::RegraCategoria {
                chave: k,
                cat_id: cat_id.clone(),
                extras: crate::entidades::Extras::new(),
            });
            true
        }
    }
}

/// Palavras que aparecem em qualquer lançamento de banco: sozinhas, não dizem com o que foi o gasto.
const GENERICAS: [&str; 26] = [
    "pix",
    "ted",
    "doc",
    "transf",
    "transferencia",
    "transferido",
    "pagamento",
    "pagto",
    "pgto",
    "compra",
    "debito",
    "credito",
    "cartao",
    "boleto",
    "conta",
    "enviado",
    "enviada",
    "recebido",
    "recebida",
    "qr",
    "code",
    "no",
    "de",
    "da",
    "do",
    "para",
];

/// `a` tem todas as palavras de `b`, seguidas ("luz" está em "conta de luz", mas não em "luzia"), e `b` diz algo.
fn tem_palavras(a: &str, b: &str) -> bool {
    a == b || (format!(" {a} ").contains(&format!(" {b} ")) && b.split(' ').any(|p| !GENERICAS.contains(&p)))
}

/// `sugerirCat`: a regra cuja chave contém ou está contida na da descrição (e cuja categoria existe); a mais longa ganha.
#[must_use]
pub fn sugerir_cat(d: &crate::entidades::Dados, desc: &str) -> Option<crate::id::Id> {
    let k = chave_desc(desc);
    if tamanho_js(&k) < 3 {
        return None;
    }
    let mut achadas: Vec<&crate::entidades::RegraCategoria> = d
        .regras
        .iter()
        .filter(|r| {
            d.cats.iter().any(|c| c.id == r.cat_id) && (tem_palavras(&k, &r.chave) || tem_palavras(&r.chave, &k))
        })
        .collect();
    achadas.sort_by_key(|r| std::cmp::Reverse(tamanho_js(&r.chave))); // estável, como o sort do JS
    achadas.first().map(|r| r.cat_id.clone())
}

/// A descrição é de dinheiro que foi do banco para uma aplicação ou cofrinho ("APLICACAO CDB", "Aplicação Porquinho",
/// "APL APLIC AUT MAIS", "Dinheiro reservado"). Resgate, rendimento, imposto e tarifa da aplicação não são aporte.
#[must_use]
pub fn eh_aporte(desc: &str) -> bool {
    const SIM: [&str; 15] = [
        "aplicacao",
        "aplicacoes",
        "aplic",
        "aporte",
        "aportes",
        "investimento",
        "investimentos",
        "invest",
        "cofrinho",
        "porquinho",
        "caixinha",
        "cdb",
        "rdb",
        "lci",
        "lca",
    ];
    const NAO: [&str; 10] =
        ["resgate", "resg", "rendimento", "rendimentos", "rend", "ir", "irrf", "iof", "imposto", "tarifa"];
    let k = chave_desc(desc);
    let tem = |l: &[&str]| k.split(' ').any(|p| l.contains(&p));
    let frase = ["dinheiro guardado", "dinheiro reservado", "valor guardado", "valor reservado"];
    !tem(&NAO) && (tem(&SIM) || frase.iter().any(|f| k.contains(f)))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aporte_pela_descricao_do_banco() {
        for sim in ["APLICACAO CDB 123", "Aplicação: Porquinho", "APL APLIC AUT MAIS", "Dinheiro reservado - Viagem"]
        {
            assert!(eh_aporte(sim), "{sim}");
        }
        for nao in ["RESGATE CDB", "IOF S/ APLICACAO", "REND APLIC AUT", "Uber aplicativo", "PIX MARIA", ""] {
            assert!(!eh_aporte(nao), "{nao}");
        }
    }

    #[test]
    fn chave_igual_ao_original() {
        assert_eq!(chave_desc("PIX ENEL 12/11"), chave_desc("Pix Enel 10/12")); // console.assert da linha 6897
        let g: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../../../../fixtures/golden/funcoes/chaveDesc/soltos.json")).unwrap();
        for (d, v) in g {
            assert_eq!(chave_desc(&d), v.as_str().unwrap(), "{d:?}");
        }
        assert_eq!(sem_acento("  Água São João  "), "agua sao joao");
    }
}

#[cfg(test)]
mod testes_palavras {
    use super::tem_palavras;

    #[test]
    fn so_palavra_inteira_e_que_diga_algo() {
        assert!(tem_palavras("conta de luz", "luz") && tem_palavras("pix enel", "enel") && tem_palavras("pix", "pix"));
        assert!(!tem_palavras("luzia manicure", "luz"));
        assert!(
            !tem_palavras("pix joao da silva", "pix")
                && !tem_palavras("pagamento de boleto agua", "pagamento de boleto")
        );
    }
}
