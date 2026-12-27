//! Tela "Configurações" (notebook: seções à esquerda, como `mostrarAba`). As opções simples vêm da tabela `OPC`
//! do original (gravada pelo oráculo em `constantes.json`) e são desenhadas por um só componente; as seções com
//! quadros próprios (perfil, segurança, backup…) os ganham nas próximas partes do passo 13f.

pub mod ajuda;
mod bancos;
mod categorias;
mod comportamento;
pub mod dados;
pub mod eu;
mod eu_listas;
pub mod lancar;
pub mod listas;
mod perfil;
pub mod relatorios;
pub mod seguranca;
pub mod sync;

use fc_core::config::{CAMPOS_DINHEIRO, CONSTANTES, Config, padrao_legado};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_core::regras::categorizacao::sem_acento;
use serde_json::{Map, Value};
use slint::{ComponentHandle, SharedString};

use super::comum::{gravar, modelo, opcoes};
use crate::estado::{AppEstado, Estado};
use crate::registro::normalizar;
use crate::{Cf, Opcao, Pn, Principal, SecaoCf, servicos, tema};

/// Seções na ordem do menu do original (`abas-cfg`), com o grupo de cada uma.
const GRUPOS: [(&str, &[&str]); 4] = [
    ("Meu perfil", &["eu", "perfil", "seguranca"]),
    ("Visual", &["aparencia", "conforto", "formatos"]),
    ("Uso", &["avisos", "lancar", "listas", "calculos", "bancos", "categorias", "relatorios", "comportamento"]),
    ("Sistema", &["sync", "dados", "app"]),
];

/// O que as seções têm além das opções de `OPC`, para a busca: `(seção, nome, outras palavras)`.
const QUADROS: [(&str, &str, &str); 35] = [
    ("eu", "Foto ou avatar", "imagem emoji"),
    ("eu", "Dados pessoais", "nome cpf cnpj nascimento endereço telefone e-mail contato"),
    ("perfil", "Perfis", "trocar usuário novo perfil"),
    ("perfil", "Levar as configurações", "copiar exportar importar"),
    ("seguranca", "Usuário e senha", "trocar login"),
    ("seguranca", "PIN de acesso", "código bloquear"),
    ("seguranca", "Recuperar o acesso", "esqueci pergunta secreta windows hello"),
    ("aparencia", "Temas prontos", "cores"),
    ("aparencia", "Tema claro ou escuro", "noturno modo"),
    ("aparencia", "Fonte", "letra"),
    ("aparencia", "Tudo em maiúsculas", "letra caixa alta"),
    ("aparencia", "Cor de destaque e do menu", "cores"),
    ("aparencia", "O que aparece no Dashboard", "blocos ordem painel"),
    ("conforto", "Alto contraste", "cores acessibilidade"),
    ("conforto", "Menos animações", "movimento transições"),
    ("conforto", "Mostrar as dicas nas telas", "ajuda textos"),
    ("conforto", "Zoom geral", "tamanho letra fonte"),
    ("lancar", "Banco padrão por categoria", ""),
    ("lancar", "Lançamento rápido", "favoritos dashboard"),
    ("listas", "Colunas visíveis", "esconder mostrar"),
    ("bancos", "Bancos", "conta saldo encerrado"),
    ("bancos", "Cartões de crédito", "limite fechamento vencimento"),
    ("categorias", "Subcategorias", ""),
    ("categorias", "Regras aprendidas", "categoria automática"),
    ("categorias", "Entradas fixas", "lembrete fontes salário"),
    ("relatorios", "O que vai no relatório em PDF", "imprimir"),
    ("relatorios", "Exportar para Excel", "planilha"),
    ("comportamento", "Atalhos de teclado", "teclas"),
    ("sync", "PC e tablet com os mesmos dados", "sincronizar pasta nuvem"),
    ("sync", "Histórico de sincronizações", ""),
    ("dados", "Backup", "cópia restaurar salvar"),
    ("dados", "Modo demonstração", "exemplo teste"),
    ("dados", "Zona de perigo", "apagar tudo limpar excluir"),
    ("app", "Abrir com o Windows", "iniciar ligar computador"),
    ("app", "Ajuda", "versão novidades tour atualizar"),
];

/// O que a busca acha: seções e quadros (que abrem a seção) e as opções soltas, já prontas para mudar.
fn procurar(texto: &str) -> (Vec<SecaoCf>, Vec<Opc>) {
    let q = normalizar(texto.trim());
    let tem = |s: &str| q.split_whitespace().all(|p| normalizar(s).contains(p));
    let achado = |k: &str, nome: &str| SecaoCf {
        k: k.into(),
        icone: SharedString::new(),
        nome: nome.into(),
        grupo: texto_de("SECOES_CFG", k).into(),
    };
    let secoes = GRUPOS
        .iter()
        .flat_map(|g| g.1)
        .filter(|k| tem(texto_de("SECOES_CFG", k)))
        .map(|k| achado(k, texto_de("DESC_CFG", k)));
    let quadros = QUADROS.iter().filter(|(_, n, p)| tem(&format!("{n} {p}"))).map(|(k, n, _)| achado(k, n));
    // as de "Conforto e leitura" têm painel próprio e já estão em QUADROS
    let soltas = opcs()
        .filter(|o| o.sec != "conforto" && tem(&format!("{} {} {}", o.rot, o.dica, texto_de("SECOES_CFG", o.sec))));
    (secoes.chain(quadros).collect(), soltas.collect())
}

/// Uma linha de `OPC`: `[seção, chave, tipo, rótulo, dica, padrão, extra, só]`.
struct Opc {
    sec: &'static str,
    k: &'static str,
    tipo: &'static str,
    rot: &'static str,
    dica: &'static str,
    padrao: &'static Value,
    extra: &'static Value,
}

/// "Perguntar antes de excluir": desligada, exclui na hora e oferece "Desfazer".
pub const PERGUNTAR_EXCLUIR: &str = "perguntarExcluir";

/// Opções do app antigo que não fazem nada aqui (ou, no mês financeiro, que valiam só em parte das telas).
const SEM_EFEITO: [&str; 11] = [
    "semFundo",
    "centavos",
    "arredondar",
    "avisoQuando",
    "continuarCad",
    "esconderPagas",
    "esconderCatsVazias",
    "lembrarFiltro",
    "avSemana",
    "semanaDia",
    "diaInicio",
];

/// As opções deste aparelho (as "só no celular/tablet" ficam de fora).
fn opcs() -> impl Iterator<Item = Opc> {
    CONSTANTES["OPC"].as_array().into_iter().flatten().filter_map(|o| {
        let a = o.as_array()?;
        let txt = |i: usize| a.get(i).and_then(Value::as_str);
        if matches!(txt(7), Some("celular" | "tablet")) || SEM_EFEITO.contains(&txt(1)?) {
            return None;
        }
        // o app sempre perguntou, com o valor antigo guardado como "não": a chave nova começa ligada
        if txt(1) == Some("confirmarExcluir") {
            return Some(Opc {
                sec: txt(0)?,
                k: PERGUNTAR_EXCLUIR,
                tipo: txt(2)?,
                rot: txt(3)?,
                dica: txt(4).unwrap_or(""),
                padrao: &Value::Bool(true),
                extra: &Value::Null,
            });
        }
        Some(Opc {
            sec: txt(0)?,
            k: txt(1)?,
            tipo: txt(2)?,
            rot: txt(3)?,
            dica: txt(4).unwrap_or(""),
            padrao: a.get(5).unwrap_or(&Value::Null),
            extra: a.get(6).unwrap_or(&Value::Null),
        })
    })
}

fn texto_de(tabela: &str, k: &str) -> &'static str {
    CONSTANTES[tabela][k].as_str().unwrap_or("")
}

/// A seção pedida em `vis`, ou "Meu perfil" (a primeira, como `abaCfg = "eu"`).
fn secao(vis: &str) -> &'static str {
    GRUPOS.iter().flat_map(|g| g.1.iter()).find(|s| **s == vis).copied().unwrap_or("eu")
}

fn mapa(c: &Config) -> Map<String, Value> {
    match serde_json::to_value(c) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

/// Grava uma chave do `cfg` (campo tipado ou `extras`). `false` se nada mudou ou o valor não cabe no campo.
pub fn definir(d: &mut Dados, k: &str, v: Value) -> bool {
    let mut tudo = mapa(&d.cfg);
    if tudo.get(k) == Some(&v) {
        return false;
    }
    tudo.insert(k.into(), v);
    match serde_json::from_value(Value::Object(tudo)) {
        Ok(cfg) => {
            d.cfg = cfg;
            true
        }
        Err(_) => false,
    }
}

/// O padrão de uma chave no formato nativo (dinheiro em centavos).
fn padrao_nativo(k: &str, v: &Value) -> Value {
    if CAMPOS_DINHEIRO.contains(&k) { Value::from(Centavos::de_reais(v.as_f64().unwrap_or(0.0)).0) } else { v.clone() }
}

fn mesmo(a: &Value, b: &Value) -> bool {
    a == b
        || matches!((a.as_f64(), b.as_f64()), (Some(x), Some(y)) if (x - y).abs() < 1e-9)
        || a.as_str().is_some_and(|s| Some(s) == b.as_str())
}

/// As escolhas de uma lista: (valor gravado, texto mostrado).
fn escolhas(d: &Dados, o: &Opc) -> Vec<(Value, String)> {
    let mut l: Vec<(Value, String)> = match o.tipo {
        "sel" => o
            .extra
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some((p.get(0)?.clone(), p.get(1)?.as_str()?.to_owned())))
            .collect(),
        "selCat" => std::iter::once((Value::from(""), "— nenhuma —".to_owned()))
            .chain(d.cats.iter().map(|c| (Value::from(c.id.as_str()), an::nome_cat(d, Some(&c.id)))))
            .collect(),
        "selBanco" => std::iter::once((Value::from(""), "— nenhum —".to_owned()))
            .chain(an::bancos_ativos(d).map(|b| (Value::from(b.id.as_str()), b.nome.clone())))
            .collect(),
        _ => Vec::new(),
    };
    // números, tamanhos e prazos ficam na ordem deles; "— nenhum —" fica em cima
    let fixas = usize::from(o.tipo != "sel").min(l.len());
    if o.tipo != "sel" || ["telaInicial", "ordemContas", "ordemReceb", "cartaoMes"].contains(&o.k) {
        l[fixas..].sort_by_cached_key(|x| sem_acento(&x.1));
    }
    l
}

/// `lerOpc`: o que a pessoa digitou, no tipo do valor padrão. `Err` com o aviso se não serve.
fn ler(o: &Opc, txt: &str) -> Result<Value, &'static str> {
    let txt = txt.trim();
    match o.tipo {
        "sim" => Ok((txt == "true").into()),
        "num" => {
            let lim = |c: &str, p: f64| o.extra.get(c).and_then(Value::as_f64).unwrap_or(p);
            let v = txt.replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite()).map(f64::round);
            let v =
                v.unwrap_or_else(|| o.padrao.as_f64().unwrap_or(0.0)).clamp(lim("min", f64::MIN), lim("max", f64::MAX));
            #[allow(clippy::cast_possible_truncation, reason = "limitado por min e max da opção")]
            Ok(Value::from(v as i64))
        }
        "dinheiro" => {
            let c = if txt.is_empty() { Centavos(0) } else { Centavos::ler(txt).ok_or("⚠️ Valor inválido.")? };
            let c = if c.0 > 0 { c } else { Centavos(0) };
            Ok(if c.0 == 0 {
                0.into()
            } else if CAMPOS_DINHEIRO.contains(&o.k) {
                c.0.into()
            } else {
                c.reais().into()
            })
        }
        "hora" => {
            let ok = txt.is_empty()
                || txt.split_once(':').is_some_and(|(h, m)| {
                    h.len() == 2
                        && m.len() == 2
                        && h.parse::<u8>().is_ok_and(|h| h < 24)
                        && m.parse::<u8>().is_ok_and(|m| m < 60)
                });
            if ok { Ok(txt.into()) } else { Err("⚠️ Horário inválido: use HH:MM, como 09:00.") }
        }
        _ => Ok(txt.chars().take(40).collect::<String>().into()),
    }
}

fn opcao(d: &Dados, m: &Map<String, Value>, o: &Opc) -> Opcao {
    let v = m.get(o.k).unwrap_or(o.padrao);
    let lista = escolhas(d, o);
    let texto = match o.tipo {
        "dinheiro" => {
            let cent = if CAMPOS_DINHEIRO.contains(&o.k) {
                Centavos(v.as_i64().unwrap_or(0))
            } else {
                Centavos::de_reais(v.as_f64().unwrap_or(0.0))
            };
            if cent.0 == 0 { String::new() } else { cent.numero() }
        }
        "num" => v.as_f64().map_or_default(|n| format!("{n}")),
        _ => v.as_str().unwrap_or("").to_owned(),
    };
    Opcao {
        k: o.k.into(),
        sec: SharedString::new(),
        rot: o.rot.into(),
        dica: o.dica.into(),
        tipo: o.tipo.into(),
        ligado: v.as_bool().unwrap_or(false),
        texto: texto.into(),
        atual: lista.iter().position(|(x, _)| mesmo(x, v)).and_then(|i| i32::try_from(i).ok()).unwrap_or(0),
        escolhas: opcoes(lista.into_iter().map(|(_, t)| SharedString::from(t)).collect()),
        suf: o.extra.get("suf").and_then(Value::as_str).unwrap_or("").into(),
    }
}

/// `aplicarOpc`: o que muda fora do `cfg` quando uma opção muda.
fn aplicar(e: &mut AppEstado, k: &str) {
    match k {
        // troca entre abrir normal e minimizado, se já abre com o Windows
        "iniciarMin" if crate::sistema::com_windows() => {
            let _ = crate::sistema::abrir_com_windows(true, ajuda::iniciar_min(e));
        }
        "lembrarFiltro" if !e.dados.cfg.extras.get("lembrarFiltro").and_then(Value::as_bool).unwrap_or(false) => {
            e.dados.cfg.extras.insert("filtros".into(), Value::Object(Map::new()));
        }
        _ => {}
    }
}

/// As chaves de uma seção com o valor padrão de cada uma.
fn chaves_da_secao(sec: &str) -> Vec<(&'static str, Value)> {
    let extra = CONSTANTES["PADRAO_EXTRA"][sec].as_array().into_iter().flatten().filter_map(Value::as_str);
    opcs()
        .filter(|o| o.sec == sec)
        .map(|o| (o.k, padrao_nativo(o.k, o.padrao)))
        .chain(extra.map(|k| (k, padrao_legado().get(k).cloned().unwrap_or(Value::Null))))
        .collect()
}

/// "↺ Voltar ao padrão desta seção": só as chaves desta seção (e as listas de `PADRAO_EXTRA`).
fn padrao_secao(d: &mut Dados, sec: &str) -> Result<(), &'static str> {
    if sec == "aparencia" {
        tema::padrao(&mut d.cfg.extras);
        super::painel::blocos_padrao(d);
        return Ok(());
    }
    let chaves = chaves_da_secao(sec);
    if chaves.is_empty() {
        return Err("Esta seção não tem opções para voltar ao padrão.");
    }
    for (k, v) in chaves {
        definir(d, k, v);
    }
    Ok(())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let sec = secao(&e.vis);
    let cf = ui.global::<Cf>();
    cf.set_secao(sec.into());
    let m = mapa(&d.cfg);
    let busca = cf.get_busca();
    if !busca.trim().is_empty() {
        let (achadas, soltas) = procurar(&busca);
        let nada = achadas.is_empty() && soltas.is_empty();
        cf.set_titulo("🔎 Resultados da busca".into());
        let desc = if nada {
            "Nada encontrado. Tente outra palavra."
        } else {
            "Mude aqui mesmo ou clique para abrir a seção."
        };
        cf.set_desc(desc.into());
        cf.set_tem_padrao(false);
        cf.set_achadas(modelo(achadas));
        let linha = |o: &Opc| Opcao { sec: texto_de("SECOES_CFG", o.sec).into(), ..opcao(d, &m, o) };
        cf.set_opcoes(modelo(soltas.iter().map(linha).collect()));
        return;
    }
    cf.set_achadas(modelo(Vec::new()));
    cf.set_titulo(texto_de("SECOES_CFG", sec).into());
    cf.set_desc(texto_de("DESC_CFG", sec).into());
    cf.set_tem_padrao(sec == "aparencia" || !chaves_da_secao(sec).is_empty());
    // "Conforto e leitura" usa o painel do 12c (aparencia.slint), que já aplica as opções na hora
    let lista = if sec == "conforto" {
        Vec::new()
    } else {
        opcs().filter(|o| o.sec == sec).map(|o| opcao(d, &m, &o)).collect()
    };
    cf.set_opcoes(modelo(lista));
    if sec == "aparencia" {
        super::painel::mostrar_blocos(&ui.global::<Pn>(), d);
    }
    seguranca::mostrar(ui, e);
    dados::mostrar(ui, e);
    perfil::mostrar(ui, e);
    sync::mostrar(ui, e);
    lancar::mostrar(ui, e);
    listas::mostrar(ui, e);
    bancos::mostrar(ui, e);
    categorias::mostrar(ui, e);
    relatorios::mostrar(ui, e);
    comportamento::mostrar(ui, e);
    ajuda::mostrar(ui, e);
    eu::mostrar(ui, e);
    eu_listas::mostrar(ui, e);
}

fn mudar(ui: &Principal, e: &mut AppEstado, k: &str, v: Result<Value, &'static str>) {
    match v {
        Err(aviso) => {
            servicos::avisar(ui, aviso);
            crate::mostrar(ui, e);
        }
        Ok(v) => {
            if definir(&mut e.dados, k, v) {
                aplicar(e, k);
                gravar(ui, e);
                servicos::avisar(ui, "✅ Salvo");
            } else {
                // valor recusado ou igual: volta o campo ao que está gravado
                crate::mostrar(ui, e);
            }
        }
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cf = ui.global::<Cf>();
    let secoes: Vec<SecaoCf> = GRUPOS
        .iter()
        .flat_map(|(g, ks)| {
            ks.iter().enumerate().map(move |(i, k)| {
                let (icone, nome) = texto_de("SECOES_CFG", k).split_once(' ').unwrap_or_default();
                SecaoCf {
                    k: (*k).into(),
                    icone: icone.into(),
                    nome: nome.into(),
                    grupo: if i == 0 { (*g).into() } else { SharedString::new() },
                }
            })
        })
        .collect();
    cf.set_secoes(modelo(secoes));
    seguranca::ligar(ui);
    dados::ligar(ui, estado);
    perfil::ligar(ui, estado);
    sync::ligar(ui, estado);
    lancar::ligar(ui, estado);
    listas::ligar(ui, estado);
    bancos::ligar(ui, estado);
    categorias::ligar(ui, estado);
    relatorios::ligar(ui, estado);
    comportamento::ligar(ui, estado);
    ajuda::ligar(ui, estado);
    eu::ligar(ui, estado);
    eu_listas::ligar(ui, estado);

    let (fraca, est) = (ui.as_weak(), estado.clone());
    cf.on_abrir(move |k| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.mexeu();
        k.as_str().clone_into(&mut e.vis);
        ui.global::<Cf>().set_busca("".into());
        crate::mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cf.on_buscar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        e.mexeu();
        mostrar(&ui, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cf.on_mudar(move |k, txt| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(o) = opcs().find(|o| o.k == k.as_str()) else { return };
        mudar(&ui, &mut est.borrow_mut(), o.k, ler(&o, &txt));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cf.on_escolher(move |k, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(o) = opcs().find(|o| o.k == k.as_str()) else { return };
        let mut e = est.borrow_mut();
        let v = usize::try_from(i).ok().and_then(|i| escolhas(&e.dados, &o).into_iter().nth(i)).map(|x| x.0);
        mudar(&ui, &mut e, o.k, v.ok_or("⚠️ Escolha inválida."));
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cf.on_padrao(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let sec = secao(&e.vis);
        let antes = e.dados.cfg.clone();
        if let Err(aviso) = padrao_secao(&mut e.dados, sec) {
            servicos::avisar(&ui, aviso);
            return;
        }
        for o in opcs().filter(|o| o.sec == sec) {
            aplicar(&mut e, o.k);
        }
        gravar(&ui, &mut e);
        tema::atualizar(&ui, &e.dados.cfg.extras);
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::avisar_com(&ui, "🔄 Seção de volta ao padrão", "Desfazer", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.cfg = antes;
            gravar(&ui, &mut e);
            tema::atualizar(&ui, &e.dados.cfg.extras);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn achar(k: &str) -> Opc {
        opcs().find(|o| o.k == k).unwrap()
    }

    #[test]
    fn tabela_do_original() {
        assert_eq!(opcs().count(), 56, "as do original, sem as do tablet e as sem efeito");
        assert!(opcs().all(|o| !SEM_EFEITO.contains(&o.k)));
        assert!(opcs().all(|o| !o.rot.is_empty() && !o.sec.is_empty()));
        assert!(opcs().all(|o| o.k != "nome"), "\"nome\" é só do celular");
        assert_eq!(secao("seguranca"), "seguranca");
        assert_eq!(secao(""), "eu");
        assert_eq!(texto_de("SECOES_CFG", "avisos"), "🔔 Avisos e lembretes");
    }

    #[test]
    fn busca_acha_secao_quadro_e_opcao() {
        assert!(QUADROS.iter().all(|q| secao(q.0) == q.0), "todo quadro aponta para uma seção que existe");
        let (secoes, _) = procurar("esqueci");
        assert!(secoes.iter().any(|s| s.k == "seguranca" && s.nome == "Recuperar o acesso"));
        let (_, opcoes) = procurar("VENCIMENTO padrao");
        assert!(opcoes.iter().any(|o| o.sec == "lancar"), "sem acento, em qualquer ordem e caixa");
        let (secoes, opcoes) = procurar("xyzabc");
        assert!(secoes.is_empty() && opcoes.is_empty());
    }

    #[test]
    fn ler_como_o_original() {
        assert_eq!(ler(&achar("alerta"), "7"), Ok(7.into()));
        assert_eq!(ler(&achar("alerta"), "500"), Ok(60.into()), "acima do máximo fica no máximo");
        assert_eq!(ler(&achar("alerta"), "abc"), Ok(3.into()), "inválido volta ao padrão");
        assert_eq!(ler(&achar("limiteNeg"), "1.234,56"), Ok(123_456.into()), "limiteNeg é guardado em centavos");
        assert_eq!(ler(&achar("metaMes"), "500"), Ok(500.0.into()), "metaMes fica em reais");
        assert_eq!(ler(&achar("limiteNeg"), ""), Ok(0.into()));
        assert!(ler(&achar("horaAviso"), "25:00").is_err());
        assert_eq!(ler(&achar("silencioDe"), ""), Ok("".into()));
    }

    #[test]
    fn grava_campo_tipado_e_extra_e_volta_ao_padrao() {
        let mut d = Dados::default();
        assert!(definir(&mut d, "alerta", 9.into()));
        assert_eq!(d.cfg.alerta, 9);
        assert!(!definir(&mut d, "alerta", 9.into()), "igual não conta como mudança");
        assert!(definir(&mut d, "fmtData", "longa".into()));
        assert_eq!(d.cfg.extras["fmtData"], "longa");
        assert!(!definir(&mut d, "alerta", "nove".into()), "tipo errado é recusado");
        padrao_secao(&mut d, "avisos").unwrap();
        assert_eq!(d.cfg.alerta, 3);
        assert_eq!(d.cfg.extras["fmtData"], "longa", "outra seção fica como estava");
        assert!(padrao_secao(&mut d, "eu").is_err());
    }

    #[test]
    fn lista_mostra_o_valor_gravado() {
        let d = Dados::default();
        let m = mapa(&d.cfg);
        let o = opcao(&d, &m, &achar("bloqueio"));
        assert_eq!(o.atual, 1, "15 minutos é a 2ª escolha");
        let o = opcao(&d, &m, &achar("catPadrao"));
        assert_eq!(o.atual, 0);
    }
}
