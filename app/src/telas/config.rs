//! Tela "Configurações" (uma seção por aba). As opções simples vêm da tabela `OPC`
//! do original (gravada pelo oráculo em `constantes.json`) e são desenhadas por um só componente; as seções com
//! quadros próprios (perfil, segurança, backup…) os ganham nas próximas partes do passo 13f.

pub mod ajuda;
mod bancos;
mod categorias;
mod comportamento;
pub mod dados;
pub mod eu;
mod eu_listas;
pub use eu_listas::mascara_tel;
pub mod lancar;
pub mod listas;
mod perfil;
pub mod relatorios;
pub mod seguranca;
pub mod sync;

use std::sync::LazyLock;

use fc_core::config::{CAMPOS_DINHEIRO, CONSTANTES, Config, padrao_legado};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::regras::analises as an;
use fc_core::regras::categorizacao::sem_acento;
use serde_json::{Map, Value, json};
use slint::{ComponentHandle, SharedString};

use super::comum::{gravar, modelo, opcoes};
use crate::estado::{AppEstado, Estado};
use crate::registro::{MENU, normalizar};
use crate::{Cf, Opcao, Principal, QuadroCf, SecaoCf, servicos, tema};

/// Cada aba de Configurações (e Meu Perfil): `(aba, o que tem nela, assuntos à esquerda, assuntos à direita)`. Os
/// assuntos são as seções de `OPC`; os avisos se dividem nas duas colunas.
const ABAS: [(&str, &str, &[&str], &[&str]); 10] = [
    ("app", "Versão, novidades, tour e abrir com o Windows.", &["app"], &[]),
    ("aparencia", "Letra, tamanho, espaço, maiúsculas e claro ou escuro.", &["aparencia"], &["conforto"]),
    ("avisos", "O que o app avisa, quando e em que horário.", &["avisos"], &["avisos"]),
    ("dados", "Cópias de segurança, sincronização com o tablet e o que está guardado.", &["dados"], &["sync"]),
    (
        "bancos",
        "A ordem das contas e a categoria que o app aprendeu para cada descrição.",
        &["bancos"],
        &["categorias"],
    ),
    ("lancar", "O que já vem preenchido ao lançar, metas e cálculos.", &["lancar"], &["calculos"]),
    ("listas", "Ordem e colunas das listas, confirmações, sons e teclas de atalho.", &["listas"], &["comportamento"]),
    ("relatorios", "O que vai no PDF e como sai a planilha.", &["relatorios"], &[]),
    ("seguranca", "Senha, PIN, pergunta secreta, seus dados, acessos e perfis.", &["seguranca"], &["perfil"]),
    ("eu", "", &["eu"], &[]),
];

/// O último dos avisos que dizem quando avisar; os outros dizem o que avisar.
const FIM_DO_QUANDO: &str = "alerta";

/// O que as seções têm além das opções de `OPC`, para a busca: `(seção, nome, outras palavras)`.
const QUADROS: [(&str, &str, &str); 23] = [
    ("eu", "Foto ou avatar", "imagem emoji"),
    ("eu", "Dados pessoais", "nome cpf cnpj nascimento endereço telefone e-mail contato"),
    ("perfil", "Perfis", "trocar usuário novo perfil"),
    ("perfil", "Levar as configurações", "copiar exportar importar"),
    ("seguranca", "Usuário e senha", "trocar login"),
    ("seguranca", "PIN de acesso", "código bloquear"),
    ("seguranca", "Recuperar o acesso", "esqueci pergunta secreta windows hello"),
    ("seguranca", "Seus dados", "privacidade lgpd internet baixar pdf apagar pessoais"),
    ("seguranca", "Histórico de acessos", "entradas senha errada pin errado"),
    ("lancar", "Lançamento rápido", "favoritos dashboard"),
    ("listas", "Colunas visíveis", "esconder mostrar"),
    ("bancos", "Bancos", "conta ordem"),
    ("categorias", "Regras aprendidas", "categoria automática"),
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
        k: secao(k).into(),
        icone: SharedString::new(),
        nome: nome.into(),
        grupo: nome_aba(k).into(),
    };
    let secoes = ABAS
        .iter()
        .filter(|a| tem(&format!("{} {}", nome_aba(a.0), a.1)))
        .map(|a| achado(a.0, if a.1.is_empty() { "Foto, dados pessoais, endereços e contatos" } else { a.1 }));
    let quadros = QUADROS.iter().filter(|(_, n, p)| tem(&format!("{n} {p}"))).map(|(k, n, _)| achado(k, n));
    let soltas = opcs().filter(|o| tem(&format!("{} {} {}", o.rot, o.dica, texto_de("SECOES_CFG", o.sec))));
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

/// Opções do app antigo que não valem mais: não fazem nada aqui, valiam só em parte das telas (o mês financeiro) ou
/// ficaram fixas (data, cores e a tela que abre).
const SEM_EFEITO: [&str; 14] = [
    "telaInicial",
    "fmtData",
    "contraste",
    "zoom",
    "ordemReceb",
    "semFundo",
    "centavos",
    "arredondar",
    "avisoQuando",
    "continuarCad",
    "esconderPagas",
    "esconderCatsVazias",
    "lembrarFiltro",
    "diaInicio",
];

/// Opções que o app antigo não tinha, no formato de `OPC`.
static NOVAS: LazyLock<Value> = LazyLock::new(|| {
    json!([
        [
            "aparencia",
            tema::FONTE,
            "sel",
            "Letra",
            "Vale para todas as telas. O PDF usa sempre a Jost.",
            tema::FONTE_PADRAO,
            tema::FONTES.map(|f| [f[0], f[0]])
        ],
        [
            "aparencia",
            tema::TAMANHO,
            "sel",
            "Tamanho da letra",
            "",
            tema::TAMANHO_PADRAO,
            tema::TAMANHOS.map(|(n, nome)| json!([n, format!("{nome} ({n})")]))
        ],
        [
            "aparencia",
            tema::ESPACO,
            "sel",
            "Espaço entre as linhas",
            "Compacto mostra mais linhas de uma vez.",
            tema::ESPACO_PADRAO,
            tema::ESPACOS.map(|e| [e.0, e.1])
        ],
        [
            "aparencia",
            tema::MAIUSCULAS,
            "sim",
            "Tudo em maiúsculas",
            "Nas telas, no PDF e nos avisos do Windows. O que você digitou continua guardado como estava.",
            false
        ],
        [
            "aparencia",
            "tema",
            "sel",
            "Claro ou escuro",
            "No automático, muda sozinho: pelo Windows ou pela hora. O sol e a lua do alto escolhem um dos dois.",
            "claro",
            [
                ["hora", "Automático: escuro das 18h às 6h"],
                ["windows", "Automático: igual ao Windows"],
                ["claro", "Sempre claro"],
                ["escuro", "Sempre escuro"]
            ]
        ]
    ])
});

/// As opções deste aparelho (as "só no celular/tablet" ficam de fora).
fn opcs() -> impl Iterator<Item = Opc> {
    let tabela = |v: &'static Value| v.as_array().into_iter().flatten();
    tabela(&NOVAS).chain(tabela(&CONSTANTES["OPC"])).filter_map(|o| {
        let a = o.as_array()?;
        let txt = |i: usize| a.get(i).and_then(Value::as_str);
        // o que sobrou de "Formatos" cabe em "Listas e telas"
        let sec = txt(0).map(|s| if s == "formatos" { "listas" } else { s })?;
        if matches!(txt(7), Some("celular" | "tablet")) || SEM_EFEITO.contains(&txt(1)?) {
            return None;
        }
        // o app sempre perguntou, com o valor antigo guardado como "não": a chave nova começa ligada
        if txt(1) == Some("confirmarExcluir") {
            return Some(Opc {
                sec,
                k: PERGUNTAR_EXCLUIR,
                tipo: txt(2)?,
                rot: txt(3)?,
                dica: txt(4).unwrap_or(""),
                padrao: &Value::Bool(true),
                extra: &Value::Null,
            });
        }
        Some(Opc {
            sec,
            k: txt(1)?,
            tipo: txt(2)?,
            // o app do notebook só avisa pelo Windows
            rot: txt(3)?.trim_end_matches(" / Android"),
            dica: match txt(1) {
                // o do original fala de cores e menu, que ficaram fixos
                Some("syncCfg") => "Avisos e preferências vão para o outro aparelho. Desligado: só os dados.",
                // lá era uma janela
                Some("avSemana") => "Notificação do Windows com o que vence na semana e o que entrou na anterior.",
                _ => txt(4).unwrap_or(""),
            },
            padrao: a.get(5).unwrap_or(&Value::Null),
            extra: a.get(6).unwrap_or(&Value::Null),
        })
    })
}

fn texto_de(tabela: &str, k: &str) -> &'static str {
    CONSTANTES[tabela][k].as_str().unwrap_or("")
}

/// A aba de um assunto (ou da própria aba); a primeira, se não existe.
fn secao(k: &str) -> &'static str {
    ABAS.iter().find(|a| a.0 == k || a.2.contains(&k) || a.3.contains(&k)).map_or("app", |a| a.0)
}

/// "🔒 Senha e perfis".
fn nome_aba(k: &str) -> String {
    let mut itens = MENU.iter().flat_map(|(_, _, abas)| abas.iter());
    itens.find(|i| i.tela == "config" && i.vis == secao(k)).map_or_default(|i| format!("{} {}", i.icone, i.rotulo))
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
    if o.tipo != "sel" || ["ordemContas", "cartaoMes"].contains(&o.k) {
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
        // um valor que não existe mais (um tema antigo) vale como o padrão
        atual: [v, o.padrao]
            .into_iter()
            .find_map(|v| lista.iter().position(|(x, _)| mesmo(x, v)))
            .and_then(|i| i32::try_from(i).ok())
            .unwrap_or(0),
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

/// As chaves de uma aba com o valor padrão de cada uma.
fn chaves_da_secao(aba: &str) -> Vec<(&'static str, Value)> {
    let extra = CONSTANTES["PADRAO_EXTRA"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(sec, _)| secao(sec) == aba)
        .flat_map(|(_, l)| l.as_array().into_iter().flatten().filter_map(Value::as_str));
    opcs()
        .filter(|o| secao(o.sec) == aba)
        .map(|o| (o.k, padrao_nativo(o.k, o.padrao)))
        .chain(extra.map(|k| (k, padrao_legado().get(k).cloned().unwrap_or(Value::Null))))
        .collect()
}

/// "Voltar esta aba ao padrão": só as chaves desta aba (e as listas de `PADRAO_EXTRA`).
fn padrao_secao(d: &mut Dados, sec: &str) -> Result<(), &'static str> {
    let chaves = chaves_da_secao(sec);
    if chaves.is_empty() {
        return Err("Esta aba não tem opções para voltar ao padrão.");
    }
    for (k, v) in chaves {
        definir(d, k, v);
    }
    Ok(())
}

/// As opções de uma coluna, um quadro por assunto.
fn quadros(d: &Dados, m: &Map<String, Value>, aba: &str, direita: bool) -> Vec<QuadroCf> {
    let Some(a) = ABAS.iter().find(|a| a.0 == aba) else { return Vec::new() };
    let quadro = |titulo: &str, l: &[Opc]| QuadroCf {
        titulo: titulo.into(),
        opcoes: modelo(l.iter().map(|o| opcao(d, m, o)).collect()),
    };
    let mut v = Vec::new();
    for sec in if direita { a.3 } else { a.2 } {
        let l: Vec<Opc> = opcs().filter(|o| o.sec == *sec).collect();
        if *sec == "avisos" {
            let (quando, oque) = l.split_at(l.iter().position(|o| o.k == FIM_DO_QUANDO).map_or(0, |i| i + 1));
            v.push(if direita { quadro("🔔 O que avisar", oque) } else { quadro("🕘 Quando avisar", quando) });
        } else if !l.is_empty() {
            // o app antigo desenhava um celular: aqui é o computador
            v.push(quadro(&texto_de("SECOES_CFG", sec).replace("📱", "🖥️"), &l));
        }
    }
    v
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
        cf.set_titulo("Resultados da busca".into());
        cf.set_direita(modelo(Vec::new()));
        let desc = if nada {
            "Nada encontrado. Tente outra palavra."
        } else {
            "Mude aqui mesmo ou clique para abrir a seção."
        };
        cf.set_desc(desc.into());
        cf.set_tem_padrao(false);
        cf.set_achadas(modelo(achadas));
        let linha = |o: &Opc| Opcao { sec: nome_aba(o.sec).into(), ..opcao(d, &m, o) };
        let opcoes = modelo(soltas.iter().map(linha).collect());
        let quadro = QuadroCf { titulo: "⚙️ Opções".into(), opcoes };
        cf.set_esquerda(modelo(if soltas.is_empty() { Vec::new() } else { vec![quadro] }));
        return;
    }
    cf.set_achadas(modelo(Vec::new()));
    cf.set_desc(ABAS.iter().find(|a| a.0 == sec).map_or("", |a| a.1).into());
    cf.set_tem_padrao(!chaves_da_secao(sec).is_empty());
    cf.set_esquerda(modelo(quadros(d, &m, sec, false)));
    cf.set_direita(modelo(quadros(d, &m, sec, true)));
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
                tema::atualizar(ui, &e.dados.cfg.extras);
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
        secao(&k).clone_into(&mut e.vis);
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
        for o in opcs().filter(|o| secao(o.sec) == sec) {
            aplicar(&mut e, o.k);
        }
        gravar(&ui, &mut e);
        tema::atualizar(&ui, &e.dados.cfg.extras);
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::avisar_com(&ui, "🔄 Aba de volta ao padrão", "Desfazer", move || {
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
        assert_eq!(opcs().count(), 58, "as do original, sem as do tablet e as sem efeito, mais as da aparência");
        assert!(opcs().all(|o| !SEM_EFEITO.contains(&o.k)));
        assert!(opcs().all(|o| !o.rot.is_empty() && !o.sec.is_empty()));
        assert!(opcs().all(|o| o.k != "nome"), "\"nome\" é só do celular");
        assert_eq!(secao("seguranca"), "seguranca");
        assert_eq!(secao(""), "app");
        assert_eq!((secao("sync"), secao("perfil"), secao("eu")), ("dados", "seguranca", "eu"));
        assert!(ABAS.iter().all(|a| !nome_aba(a.0).is_empty()), "toda aba está no menu");
        // toda opção aparece uma vez, numa das colunas
        let (d, m) = (Dados::default(), mapa(&Config::default()));
        let quantas = |a: &str, dir| -> usize {
            quadros(&d, &m, a, dir).iter().map(|q| slint::Model::row_count(&q.opcoes)).sum()
        };
        assert_eq!(ABAS.iter().map(|a| quantas(a.0, false) + quantas(a.0, true)).sum::<usize>(), opcs().count());
        assert_eq!(texto_de("SECOES_CFG", "avisos"), "🔔 Avisos e lembretes");
    }

    #[test]
    fn busca_acha_secao_quadro_e_opcao() {
        assert!(
            QUADROS.iter().all(|q| ABAS.iter().any(|a| a.2.contains(&q.0) || a.3.contains(&q.0))),
            "todo quadro aponta para um assunto que existe"
        );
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
        assert!(definir(&mut d, "ordemContas", "valor".into()));
        assert_eq!(d.cfg.extras["ordemContas"], "valor");
        assert!(!definir(&mut d, "alerta", "nove".into()), "tipo errado é recusado");
        padrao_secao(&mut d, "avisos").unwrap();
        assert_eq!(d.cfg.alerta, 3);
        assert_eq!(d.cfg.extras["ordemContas"], "valor", "outra seção fica como estava");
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
