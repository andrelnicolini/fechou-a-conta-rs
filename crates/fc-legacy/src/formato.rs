//! Conversão entre o JSON do app original (reais em `f64`) e as entidades de `fc-core` (centavos).
//! Serve ao backup v4, à sincronização v5 e ao `localStorage`: todos guardam as 17 coleções do mesmo jeito.

use fc_core::config::CAMPOS_DINHEIRO;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use serde_json::{Map, Value};

/// Campos de dinheiro de cada coleção; `x[]` = cada item da lista `x`.
const DINHEIRO: [(&str, &[&str]); 11] = [
    ("contas", &["valor", "valorOriginal", "nota.total", "nota.itens[].valor"]),
    ("receb", &["valor", "venda"]),
    ("bancos", &["saldoInicial", "saldoExtrato.valor", "saldoReal.valor"]),
    ("aplic", &["meta", "movs[].valor"]),
    ("extrato", &["valor"]),
    ("cats", &["limite"]),
    ("fixas", &["valor"]),
    ("cartoes", &["limite"]),
    ("compras", &["valor"]),
    ("saldos", &["inicio", "fim"]),
    ("eu", &["renda"]),
];

#[derive(Debug, thiserror::Error)]
pub enum ErroFormato {
    #[error("o arquivo não tem as coleções do Fechou a Conta!")]
    NaoEhObjeto,
    #[error("dados inválidos na coleção {colecao}: {erro}")]
    Colecao { colecao: String, erro: serde_json::Error },
}

/// JSON do original (o objeto `db`, um backup v4 ou um pacote de sincronização v5) → `Dados`.
/// Chaves de fora das 17 coleções (`versao`, `perfil`, `salvoEm`, `dispositivo`) são ignoradas.
///
/// # Errors
/// Se não for um objeto ou se alguma coleção tiver um campo com tipo errado.
pub fn dados_de_legado(v: Value) -> Result<Dados, ErroFormato> {
    de_legado_contando(v, None).map(|(d, _)| d)
}

/// Como `dados_de_legado`, contando os valores com mais de 2 casas que foram arredondados ao virar centavos. Com
/// `ruins`, um registro que não dá para ler fica de fora e é descrito ali, em vez de impedir todo o resto.
pub(crate) fn de_legado_contando(v: Value, mut ruins: Option<&mut Vec<String>>) -> Result<(Dados, usize), ErroFormato> {
    let Value::Object(mut m) = v else { return Err(ErroFormato::NaoEhObjeto) };
    let arredondados = std::cell::Cell::new(0);
    converter_dinheiro(&mut m, |v| match v {
        Value::Number(n) => n.as_f64().map(|r| {
            let c = Centavos::de_reais(r);
            if (c.reais() - r).abs() > 1e-9 {
                arredondados.set(arredondados.get() + 1);
            }
            Value::from(c.0)
        }),
        // dado antigo com o valor em texto; "10.999" e afins arredondam, como os números
        Value::String(s) => Centavos::ler(s)
            .or_else(|| s.trim().parse::<f64>().ok().filter(|r| r.is_finite()).map(Centavos::de_reais))
            .map(|c| Value::from(c.0)),
        _ => None,
    });
    let mut d = Dados::default();
    for (colecao, valor) in m {
        if valor.is_null() {
            continue;
        }
        let erro = |erro| ErroFormato::Colecao { colecao: colecao.clone(), erro };
        macro_rules! ler {
            ($($c:ident),*) => {
                match colecao.as_str() {
                    $(stringify!($c) => {
                        d.$c = match serde_json::from_value(valor.clone()) {
                            Ok(lista) => lista,
                            Err(e) => match (&mut ruins, valor) {
                                (Some(ruins), Value::Array(itens)) => um_a_um(&colecao, itens, ruins),
                                _ => return Err(erro(e)),
                            },
                        };
                    })*
                    "cfg" => d.cfg = fc_core::config::com_padrao(valor).map_err(erro)?,
                    _ => {}
                }
            };
        }
        ler!(
            contas, receb, bancos, aplic, pix, extrato, cats, plats, fixas, regras, cartoes, compras, lojas, favs,
            saldos, eu
        );
    }
    Ok((d, arredondados.get()))
}

/// Os registros que dá para ler; os outros são descritos em `ruins`.
fn um_a_um<T: serde::de::DeserializeOwned>(colecao: &str, itens: Vec<Value>, ruins: &mut Vec<String>) -> Vec<T> {
    let nome = |v: &Value| {
        ["desc", "nome", "origem", "id"].iter().find_map(|k| v.get(k)?.as_str()).unwrap_or("sem nome").to_owned()
    };
    itens
        .into_iter()
        .filter_map(|v| {
            let nome = nome(&v);
            let lido = serde_json::from_value(v).ok();
            if lido.is_none() {
                ruins.push(format!("⚠️ Um registro de {colecao} não deu para ler e ficou de fora: “{nome}”"));
            }
            lido
        })
        .collect()
}

/// `Dados` → JSON das 17 coleções como o original grava (reais; número inteiro sem ".0").
///
/// # Panics
/// Nunca: `Dados` sempre vira JSON.
#[must_use]
pub fn dados_para_legado(d: &Dados) -> Map<String, Value> {
    let Value::Object(mut m) = serde_json::to_value(d).expect("Dados vira JSON") else { unreachable!() };
    converter_dinheiro(&mut m, |v| v.as_i64().map(|c| Value::from(Centavos(c).reais())));
    for v in m.values_mut() {
        inteiros_sem_ponto(v);
    }
    m
}

fn converter_dinheiro(m: &mut Map<String, Value>, f: impl Fn(&Value) -> Option<Value> + Copy) {
    for (colecao, caminhos) in DINHEIRO {
        if let Some(Value::Array(itens)) = m.get_mut(colecao) {
            for item in itens {
                for caminho in caminhos {
                    aplicar(item, caminho, f);
                }
            }
        }
    }
    if let Some(Value::Object(cfg)) = m.get_mut("cfg") {
        for k in CAMPOS_DINHEIRO {
            if let Some(v) = cfg.get_mut(k)
                && let Some(novo) = f(v)
            {
                *v = novo;
            }
        }
    }
}

fn aplicar(v: &mut Value, caminho: &str, f: impl Fn(&Value) -> Option<Value> + Copy) {
    let (campo, resto) = caminho.split_once('.').map_or((caminho, None), |(a, b)| (a, Some(b)));
    let (nome, lista) = campo.strip_suffix("[]").map_or((campo, false), |n| (n, true));
    let Some(alvo) = v.get_mut(nome) else { return };
    match (lista, resto) {
        (true, Some(r)) => alvo.as_array_mut().into_iter().flatten().for_each(|x| aplicar(x, r, f)),
        (false, Some(r)) => aplicar(alvo, r, f),
        (_, None) => {
            if let Some(novo) = f(alvo) {
                *alvo = novo;
            }
        }
    }
}

/// `JSON.stringify` escreve `2`, nunca `2.0`.
fn inteiros_sem_ponto(v: &mut Value) {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap_or_default();
            #[allow(clippy::cast_possible_truncation, reason = "só converte inteiros exatos abaixo de 2^53")]
            if x.fract() == 0.0 && x.abs() < 9_007_199_254_740_992.0 {
                *v = Value::from(x as i64);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(inteiros_sem_ponto),
        Value::Object(o) => o.values_mut().for_each(inteiros_sem_ponto),
        _ => {}
    }
}
