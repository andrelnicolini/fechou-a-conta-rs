//! Importar dados do app antigo: backup v4 (automático ou manual), sincronização v5 ou cópia do `localStorage`.
//! Aplica as mesmas correções que o `carregar()` do original faz ao abrir e devolve um relatório.

use std::collections::HashSet;
use std::fmt;

use fc_core::config::{CFG_LOCAL, CONSTANTES};
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::conciliacao::eh_saldo;
use serde_json::{Map, Value, json};

use crate::formato::{ErroFormato, de_legado_contando};

/// De onde veio o arquivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origem {
    BackupV4,
    SyncV5,
    LocalStorage,
}

/// O que a importação encontrou, para mostrar ao usuário antes de gravar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relatorio {
    /// (coleção, itens), na ordem de `KEYS`.
    pub por_colecao: Vec<(String, usize)>,
    /// "contas.catId → cats: 2 sem destino".
    pub referencias_quebradas: Vec<String>,
    /// Valores com mais de 2 casas decimais, arredondados ao virar centavos.
    pub arredondados: usize,
    /// Correções que o `carregar()` do original faria (linhas de saldo tiradas, fontes criadas…).
    pub correcoes: Vec<String>,
    /// Nome do perfil gravado no backup automático, se houver.
    pub perfil: Option<String>,
}

impl fmt::Display for Relatorio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(p) = &self.perfil {
            writeln!(f, "Perfil: {p}")?;
        }
        for (c, n) in self.por_colecao.iter().filter(|(_, n)| *n > 0) {
            writeln!(f, "{c}: {n}")?;
        }
        if self.arredondados > 0 {
            writeln!(f, "{} valor(es) com mais de 2 casas arredondado(s) para centavos", self.arredondados)?;
        }
        for x in self.correcoes.iter().chain(&self.referencias_quebradas) {
            writeln!(f, "{x}")?;
        }
        Ok(())
    }
}

/// Reconhece o formato e importa.
///
/// `novo_id` gera ids no formato de `uid()` (categorias e fontes criadas) e também o `dispositivo` novo.
///
/// # Errors
/// JSON que não é do app, ou configurações com campo de tipo errado.
pub fn importar(v: Value, novo_id: &mut dyn FnMut() -> Id) -> Result<(Dados, Relatorio, Origem), ErroFormato> {
    let Value::Object(mut m) = v else { return Err(ErroFormato::NaoEhObjeto) };
    let origem = match m.get("versao").and_then(Value::as_i64) {
        Some(5) => Origem::SyncV5,
        Some(_) => Origem::BackupV4,
        None if m.keys().any(|k| k.contains("contas-simples")) => Origem::LocalStorage,
        None if m.contains_key("contas") => Origem::BackupV4,
        None => return Err(ErroFormato::NaoEhObjeto),
    };
    if origem == Origem::LocalStorage {
        m = de_local_storage(&m);
    }
    let mut rel =
        Relatorio { perfil: m.get("perfil").and_then(Value::as_str).map(str::to_owned), ..Relatorio::default() };
    carregar(&mut m, novo_id, &mut rel.correcoes);
    // senhas, PIN e o que é deste aparelho ficam para trás; o app novo é outro aparelho na sincronização
    if let Some(Value::Object(cfg)) = m.get_mut("cfg") {
        for k in CFG_LOCAL {
            cfg.remove(k);
        }
        cfg.insert("dispositivo".into(), Value::String(novo_id().0));
    }
    let mut ruins = Vec::new();
    let (d, arredondados) = de_legado_contando(Value::Object(m), Some(&mut ruins))?;
    rel.correcoes.splice(0..0, ruins);
    rel.arredondados = arredondados;
    rel.por_colecao = contar(&d);
    rel.referencias_quebradas = referencias_quebradas(&d);
    Ok((d, rel, origem))
}

/// Cópia do `localStorage` (chaves `contas-simples:*`, com prefixo `demo:` ou `perfil-<id>:`) → objeto `db`.
fn de_local_storage(ls: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in ls {
        let base = k.rsplit_once("contas-simples").map(|(_, resto)| resto);
        let nome = match base {
            Some("") => "contas",
            Some(r) => match r.strip_prefix(':') {
                Some(n) if fc_core::entidades::COLECOES.contains(&n) => n,
                _ => continue,
            },
            None => continue,
        };
        // o app grava cada coleção com JSON.stringify; a cópia pode vir como texto ou já como objeto
        let valor = match v {
            Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
            outro => outro.clone(),
        };
        m.insert(nome.to_owned(), valor);
    }
    m
}

/// As correções do `carregar()` do original (linhas 2660–2700), na mesma ordem.
fn carregar(m: &mut Map<String, Value>, novo_id: &mut dyn FnMut() -> Id, correcoes: &mut Vec<String>) {
    let k = &*CONSTANTES;
    let cores: Vec<&str> = k["CORES_CAT"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let cores_v1: Vec<&str> = k["CORES_CAT_V1"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut cfg = match m.remove("cfg") {
        Some(Value::Object(c)) => c,
        _ => Map::new(),
    };
    let flag = |cfg: &Map<String, Value>, n: &str| cfg.get(n).and_then(Value::as_bool).unwrap_or(false);

    if !matches!(m.get("cats"), Some(Value::Array(_))) {
        let cats: Vec<Value> = k["CATS_PADRAO"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|n| json!({ "id": novo_id().0, "nome": n }))
            .collect();
        m.insert("cats".into(), Value::Array(cats));
        correcoes.push("Categorias padrão criadas".into());
    }
    for c in fc_core::entidades::COLECOES.iter().filter(|c| **c != "cfg") {
        if !matches!(m.get(*c), Some(Value::Array(_))) {
            m.insert((*c).to_owned(), Value::Array(Vec::new()));
        }
    }

    let novas = [("Salário", "#2563eb", "💼"), ("Férias", "#0891b2", "🏖️"), ("13º salário", "#7c3aed", "🎁")];
    let plats = m.get_mut("plats").and_then(Value::as_array_mut).expect("plats é lista");
    if plats.is_empty() {
        for p in k["PLATS_PADRAO"].as_array().into_iter().flatten() {
            plats.push(json!({ "id": novo_id().0, "nome": p[0], "cor": p[1], "icone": p[2] }));
        }
    } else if !flag(&cfg, "fontesV2") {
        for (nome, cor, icone) in novas {
            if !plats.iter().any(|x| x["nome"] == nome) {
                let i = plats.iter().position(|x| x["nome"] == "Outra").unwrap_or(plats.len());
                plats.insert(i, json!({ "id": novo_id().0, "nome": nome, "cor": cor, "icone": icone }));
            }
        }
    }
    cfg.insert("fontesV2".into(), Value::Bool(true));

    let extrato = m.get_mut("extrato").and_then(Value::as_array_mut).expect("extrato é lista");
    let antes = extrato.len();
    extrato.retain(|l| !l["conc"].is_null() && l["conc"] != false || !eh_saldo(l["desc"].as_str().unwrap_or_default()));
    if extrato.len() != antes {
        correcoes.push(format!("{} linha(s) de saldo tirada(s) do extrato", antes - extrato.len()));
    }

    let mut origens: Vec<String> = Vec::new();
    for r in m["receb"].as_array().into_iter().flatten() {
        if let Some(o) = r["origem"].as_str().filter(|o| !o.is_empty())
            && !origens.iter().any(|x| x == o)
        {
            origens.push(o.to_owned());
        }
    }
    let plats = m.get_mut("plats").and_then(Value::as_array_mut).expect("plats é lista");
    for nome in origens {
        if !plats.iter().any(|x| x["nome"] == nome.as_str()) {
            let cor = cores[plats.len() % cores.len()];
            plats.push(json!({ "id": novo_id().0, "nome": nome, "cor": cor, "icone": "💼" }));
            correcoes.push(format!("Fonte de entrada “{nome}” cadastrada"));
        }
    }

    let cats = m.get_mut("cats").and_then(Value::as_array_mut).expect("cats é lista");
    cats.retain(Value::is_object);
    if cats.iter().any(|c| vazio(&c["cor"]) || vazio(&c["icone"])) {
        for (i, c) in cats.iter_mut().enumerate() {
            if vazio(&c["cor"]) {
                c["cor"] = cores[i % cores.len()].into();
            }
            if vazio(&c["icone"]) {
                let nome = c["nome"].as_str().unwrap_or_default().to_owned();
                c["icone"] = k["ICONES_CAT"].get(&nome).cloned().unwrap_or_else(|| "🏷️".into());
            }
        }
    }
    if !flag(&cfg, "coresV2") {
        for lista in ["cats", "plats"] {
            for c in m.get_mut(lista).and_then(Value::as_array_mut).into_iter().flatten() {
                if let Some(i) = c["cor"].as_str().and_then(|cor| cores_v1.iter().position(|x| *x == cor)) {
                    c["cor"] = cores[i].into();
                }
            }
        }
        cfg.insert("coresV2".into(), Value::Bool(true));
    }

    ajustar_cfg(&mut cfg);
    m.insert("cfg".into(), Value::Object(cfg));
}

/// Ordem do menu e do painel (blocos novos no fim; "bi" e "medidor" depois dos avisos) e o visual da v1.15.
fn ajustar_cfg(cfg: &mut Map<String, Value>) {
    let k = &*CONSTANTES;
    let flag = |cfg: &Map<String, Value>, n: &str| cfg.get(n).and_then(Value::as_bool).unwrap_or(false);
    // ordem do menu e do painel: blocos novos no fim; "bi" e "medidor" logo depois dos avisos (uma vez)
    let padrao = |n: &str| -> Vec<String> {
        k["CFG_PADRAO"][n].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    };
    let salvo = |cfg: &Map<String, Value>, n: &str| -> Option<Vec<String>> {
        cfg.get(n).and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
    };
    let menu_padrao = padrao("menuOrdem");
    let menu = salvo(cfg, "menuOrdem").unwrap_or_else(|| menu_padrao.clone());
    let mut menu: Vec<String> = menu.into_iter().filter(|x| menu_padrao.contains(x)).collect();
    menu.extend(menu_padrao.iter().filter(|x| !menu.contains(x)).cloned().collect::<Vec<_>>());
    cfg.insert("menuOrdem".into(), json!(menu));
    let blocos: Vec<String> = k["BLOCOS"].as_object().into_iter().flatten().map(|(b, _)| b.clone()).collect();
    let painel = salvo(cfg, "painelOrdem").unwrap_or_else(|| padrao("painelOrdem"));
    let mut painel: Vec<String> = painel.into_iter().filter(|x| blocos.contains(x)).collect();
    painel.extend(blocos.iter().filter(|x| !painel.contains(x)).cloned().collect::<Vec<_>>());
    if !flag(cfg, "biV1") {
        painel.retain(|x| x != "bi" && x != "medidor");
        let i = painel.iter().position(|x| x == "alertas").map_or(0, |i| i + 1);
        painel.splice(i..i, ["bi".to_owned(), "medidor".to_owned()]);
        cfg.insert("biV1".into(), Value::Bool(true));
    }
    cfg.insert("painelOrdem".into(), json!(painel));
    if !flag(cfg, "visualV3") {
        let num = |v: Option<&Value>, min: f64| v.and_then(Value::as_f64).filter(|x| *x != 0.0).unwrap_or(min).max(min);
        cfg.insert("maiusculas".into(), Value::Bool(false));
        cfg.insert("tamanho".into(), json!(num(cfg.get("tamanho"), 16.0)));
        cfg.insert("linha".into(), json!(num(cfg.get("linha"), 1.5)));
        cfg.insert("visualV3".into(), Value::Bool(true));
    }
}

fn vazio(v: &Value) -> bool {
    v.is_null() || v.as_str() == Some("") || v == &Value::Bool(false)
}

fn contar(d: &Dados) -> Vec<(String, usize)> {
    let v = serde_json::to_value(d).unwrap_or_default();
    fc_core::entidades::COLECOES
        .iter()
        .filter(|c| **c != "cfg")
        .map(|c| ((*c).to_owned(), v[*c].as_array().map_or(0, Vec::len)))
        .collect()
}

/// Ids que apontam para itens que não existem (o original não impede; aqui só avisa).
fn referencias_quebradas(d: &Dados) -> Vec<String> {
    let ids = |it: &mut dyn Iterator<Item = &Id>| -> HashSet<String> { it.map(|i| i.0.clone()).collect() };
    let cats = ids(&mut d.cats.iter().map(|x| &x.id));
    let bancos = ids(&mut d.bancos.iter().map(|x| &x.id));
    let cartoes = ids(&mut d.cartoes.iter().map(|x| &x.id));
    let favs = ids(&mut d.favs.iter().map(|x| &x.id));
    let contas = ids(&mut d.contas.iter().map(|x| &x.id));
    let receb = ids(&mut d.receb.iter().map(|x| &x.id));
    let mut com_aplic = bancos.clone();
    com_aplic.extend(d.aplic.iter().map(|a| a.id.0.clone()));

    let mut out = Vec::new();
    let mut conferir = |rotulo: &str, alvo: &HashSet<String>, refs: Vec<Option<&Id>>| {
        let n = refs.into_iter().flatten().filter(|i| !i.0.is_empty() && !alvo.contains(&i.0)).count();
        if n > 0 {
            out.push(format!("{rotulo}: {n} sem destino"));
        }
    };
    conferir("contas.catId → cats", &cats, d.contas.iter().map(|x| x.cat_id.as_ref()).collect());
    conferir("contas.bancoId → bancos", &bancos, d.contas.iter().map(|x| x.banco_id.as_ref()).collect());
    conferir("contas.cartaoId → cartoes", &cartoes, d.contas.iter().map(|x| x.cartao_id.as_ref()).collect());
    conferir("receb.bancoId → bancos", &bancos, d.receb.iter().map(|x| x.banco_id.as_ref()).collect());
    conferir("compras.cartaoId → cartoes", &cartoes, d.compras.iter().map(|x| Some(&x.cartao_id)).collect());
    conferir("compras.catId → cats", &cats, d.compras.iter().map(|x| x.cat_id.as_ref()).collect());
    conferir("extrato.bancoId → bancos", &bancos, d.extrato.iter().map(|x| x.banco_id.as_ref()).collect());
    conferir("fixas.catId → cats", &cats, d.fixas.iter().map(|x| x.cat_id.as_ref()).collect());
    conferir("regras.catId → cats", &cats, d.regras.iter().map(|x| Some(&x.cat_id)).collect());
    conferir("lojas.catId → cats", &cats, d.lojas.iter().map(|x| x.cat_id.as_ref()).collect());
    conferir("cats.paiId → cats", &cats, d.cats.iter().map(|x| x.pai_id.as_ref()).collect());
    conferir("pix.favId → favs", &favs, d.pix.iter().map(|x| x.fav_id.as_ref()).collect());
    conferir("aplic.bancoId → bancos", &bancos, d.aplic.iter().map(|x| x.banco_id.as_ref()).collect());
    conferir("saldos.ref → bancos/aplic", &com_aplic, d.saldos.iter().map(|x| Some(&x.referencia)).collect());
    let conc = |tipo: &str| {
        d.extrato.iter().filter_map(|l| l.conc.as_ref()).filter(|c| c.tipo == tipo).map(|c| Some(&c.id)).collect()
    };
    conferir("extrato.conc → contas", &contas, conc("conta"));
    conferir("extrato.conc → receb", &receb, conc("receb"));
    out
}
