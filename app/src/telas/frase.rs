//! Lançar escrevendo (Ctrl+K): "mercado 85,90 nubank ontem" vira a janela de lançar já preenchida, para conferir.

use chrono::{Datelike, NaiveDate};
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::categorizacao::sem_acento;

use crate::estado::AppEstado;
use crate::{Principal, ResultadoBusca};

#[derive(Clone, Debug, PartialEq)]
pub struct Frase {
    pub entrada: bool,
    pub desc: String,
    pub valor: Centavos,
    pub quando: NaiveDate,
    pub banco: Option<Id>,
}

const ENTRADA: [&str; 6] = ["recebi", "ganhei", "entrou", "caiu", "entrada", "receber"];
const SAIDA: [&str; 6] = ["paguei", "gastei", "comprei", "saida", "pagar", "saiu"];
/// Ligam as partes da frase: não começam nem terminam a descrição.
const LIGACAO: [&str; 21] = [
    "a", "o", "e", "de", "do", "da", "dia", "em", "no", "na", "com", "por", "pelo", "pela", "para", "pra", "um", "uma",
    "reais", "real", "r$",
];

/// O que a pessoa escreveu, em qualquer ordem. `None` sem um valor ou sem dizer o que é.
#[must_use]
pub fn ler(d: &Dados, texto: &str, hoje: NaiveDate) -> Option<Frase> {
    let mut palavras: Vec<&str> = texto.split_whitespace().collect();
    let chave = |p: &str| sem_acento(p.trim_matches([',', ';', ':', '.']));

    // o dia: "ontem", "25/12", "dia 25"
    let mut quando = None;
    for i in 0..palavras.len() {
        let com_dia = i > 0 && chave(palavras[i - 1]) == "dia";
        if let Some(x) = dia(&chave(palavras[i]), com_dia, hoje) {
            quando = Some(x);
            palavras.drain(i - usize::from(com_dia)..=i);
            break;
        }
        // "dia 99" não é valor nem dia
        if com_dia && chave(palavras[i]).parse::<u32>().is_ok() {
            return None;
        }
    }
    // o banco: o nome inteiro, o mais comprido primeiro ("Caixa Tem" antes de "Caixa")
    let mut bancos: Vec<(Vec<String>, &Id)> =
        bancos_ativos(d).map(|b| (b.nome.split_whitespace().map(chave).collect(), &b.id)).collect();
    bancos.sort_by_key(|b| std::cmp::Reverse(b.0.len()));
    let achado = bancos.iter().filter(|b| !b.0.is_empty()).find_map(|(nome, id)| {
        let em = palavras.windows(nome.len()).rposition(|w| w.iter().map(|p| chave(p)).eq(nome.iter().cloned()))?;
        Some((em, nome.len(), (*id).clone()))
    });
    // o valor: o que tem centavos; senão, o último número ("iphone 15 3500")
    let numero = |p: &&str| p.contains(|c: char| c.is_ascii_digit()).then(|| Centavos::ler(p)).flatten();
    let valores: Vec<(usize, Centavos)> = palavras
        .iter()
        .enumerate()
        .filter(|(i, _)| achado.as_ref().is_none_or(|(em, n, _)| !(*em..em + n).contains(i)))
        .filter_map(|(i, p)| numero(p).filter(|v| v.0 > 0).map(|v| (i, v)))
        .collect();
    let (em, valor) = *valores.iter().rfind(|(i, _)| palavras[*i].contains(',')).or(valores.last())?;

    let do_banco = |i: usize| achado.as_ref().is_some_and(|(x, n, _)| (*x..x + n).contains(&i));
    // "no Nubank": o "no" sai junto, mesmo no meio da frase
    let antes_do_banco = |i: usize| do_banco(i + 1) && !do_banco(i) && LIGACAO.contains(&chave(palavras[i]).as_str());
    let mut resto: Vec<&str> = (0..palavras.len())
        .filter(|i| *i != em && !do_banco(*i) && !antes_do_banco(*i))
        .map(|i| palavras[i])
        .filter(|p| chave(p) != "r$")
        .collect();
    let verbo = resto.first().map_or_default(|p| chave(p));
    let entrada = ENTRADA.contains(&verbo.as_str());
    if entrada || SAIDA.contains(&verbo.as_str()) {
        resto.remove(0);
    }
    let liga = |p: &&str| LIGACAO.contains(&chave(p).as_str());
    let ini = resto.iter().position(|p| !liga(p))?;
    let fim = resto.iter().rposition(|p| !liga(p))?;
    let desc = resto[ini..=fim].join(" ");
    let mut letras = desc.chars();
    let desc = letras.next().map(|c| c.to_uppercase().chain(letras).collect())?;
    Some(Frase { entrada, desc, valor, quando: quando.unwrap_or(hoje), banco: achado.map(|a| a.2) })
}

/// Um dia escrito de qualquer jeito comum; sem o mês ou o ano, valem os de hoje.
fn dia(p: &str, com_dia: bool, hoje: NaiveDate) -> Option<NaiveDate> {
    match p {
        "hoje" => return Some(hoje),
        "ontem" => return hoje.pred_opt(),
        "anteontem" => return hoje.pred_opt()?.pred_opt(),
        "amanha" => return hoje.succ_opt(),
        _ => {}
    }
    if com_dia && let Ok(n) = p.parse() {
        return hoje.with_day(n);
    }
    let mut partes = p.split('/');
    let (d, m) = (partes.next()?.parse().ok()?, partes.next()?.parse().ok()?);
    let ano = match partes.next() {
        None => hoje.year(),
        Some(a) if a.len() == 2 => 2000 + a.parse::<i32>().ok()?,
        Some(a) if a.len() == 4 => a.parse().ok()?,
        Some(_) => return None,
    };
    NaiveDate::from_ymd_opt(ano, m, d).filter(|_| partes.next().is_none())
}

/// A linha "Lançar…" da busca; `vis` leva a frase de volta para `abrir`.
pub fn resultado(e: &AppEstado, texto: &str) -> Option<ResultadoBusca> {
    let f = ler(&e.dados, texto, e.hoje)?;
    let banco = f.banco.as_ref().and_then(|id| e.dados.bancos.iter().find(|b| b.id == *id));
    let banco = banco.map_or_else(String::new, |b| format!(" · {}", b.nome));
    let tipo = if f.entrada { "entrada" } else { "saída" };
    Some(ResultadoBusca {
        tela: "lancar".into(),
        vis: texto.into(),
        icone: "➕".into(),
        rotulo: format!("Lançar {tipo}: {} · {}{banco} · {}", f.desc, f.valor, data_br(f.quando)).into(),
    })
}

/// Abre a janela preenchida; nada é gravado até a pessoa salvar.
pub fn abrir(ui: &Principal, e: &AppEstado, texto: &str) {
    match ler(&e.dados, texto, e.hoje) {
        Some(f) if f.entrada => super::receb::abrir_frase(ui, e, &f),
        Some(f) => super::contas::abrir_frase(ui, e, &f),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dados() -> Dados {
        let mut d = Dados::default();
        for (id, nome) in [("n", "Nubank"), ("c", "Caixa"), ("t", "Caixa Tem"), ("m", "Mercado Pago")] {
            d.bancos.push(serde_json::from_value(serde_json::json!({ "id": id, "nome": nome })).unwrap());
        }
        d
    }

    fn le(t: &str) -> Option<(bool, String, i64, String, Option<String>)> {
        let hoje = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        let f = ler(&dados(), t, hoje)?;
        Some((f.entrada, f.desc, f.valor.0, data_br(f.quando), f.banco.map(|b| b.0.clone())))
    }

    #[test]
    fn entende_a_frase_em_qualquer_ordem() {
        let quer = |entrada, desc: &str, valor, dia: &str, banco: Option<&str>| {
            Some((entrada, desc.to_owned(), valor, dia.to_owned(), banco.map(str::to_owned)))
        };
        assert_eq!(le("mercado 85,90 nubank ontem"), quer(false, "Mercado", 8590, "28/12/2026", Some("n")));
        assert_eq!(le("ontem paguei R$ 85,90 de mercado no Nubank"), le("mercado 85,90 nubank ontem"));
        assert_eq!(le("recebi 1.500 de freela na caixa tem"), quer(true, "Freela", 150_000, "29/12/2026", Some("t")));
        assert_eq!(le("iphone 15 3500 dia 5"), quer(false, "Iphone 15", 350_000, "05/12/2026", None));
        assert_eq!(le("gás 120 reais 02/01/2027"), quer(false, "Gás", 12_000, "02/01/2027", None));
        // o mercado da compra não é o Mercado Pago
        assert_eq!(le("mercado 50"), quer(false, "Mercado", 5000, "29/12/2026", None));
        assert_eq!(le("mercado 50 mercado pago"), quer(false, "Mercado", 5000, "29/12/2026", Some("m")));
        assert_eq!(le("conta de luz 90 amanhã"), quer(false, "Conta de luz", 9000, "30/12/2026", None));
    }

    #[test]
    fn sem_valor_ou_sem_o_que_e_continua_so_uma_busca() {
        for t in ["", "contas", "85,90", "nubank 50", "luz 31/12", "luz 0", "dia 99 x"] {
            assert_eq!(le(t), None, "{t}");
        }
    }
}
