//! PDFs com Typst embutido (ADR 0005): relatório do mês, anual e fechamento. Cada um é um modelo `.typ` que lê
//! `dados.json`; nada vem do disco além das fontes de emoji do Windows, quando existem.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES, MESES_LONGOS, add_dias, add_meses, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Dados};
use fc_core::regras::analises::{
    bancos_ativos, contas_do_mes, entradas_por_fonte, gastos_por_loja, nome_cat, receb_do_mes, saidas_por_categoria,
    serie_meses,
};
use fc_core::regras::conciliacao::saldo_real;
use fc_core::regras::lancamentos::economia;
use fc_core::regras::relatorios::{self, Situacao, lancamentos_mes};
use serde_json::{Value, json};
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

use crate::csv::{Cel, Secao};
use crate::graficos;

#[derive(Debug, thiserror::Error)]
pub enum ErroPdf {
    #[error("não consegui montar o PDF: {0}")]
    Modelo(String),
    #[error("não consegui gravar o PDF: {0}")]
    Io(#[from] std::io::Error),
}

/// A Jost e a cópia dela em que as minúsculas têm o desenho das maiúsculas ("Caixa Alta 09"), para quem liga "Tudo em
/// maiúsculas": o texto copiado do PDF continua como foi digitado.
const LETRAS: [&[u8]; 2] =
    [include_bytes!("../../../app/fonts/jost.ttf"), include_bytes!("../../../app/fonts/maiusculas/jost.ttf")];
const ICONE: &[u8] = include_bytes!("../modelos/icone.png");
const MODELO_MES: &str = include_str!("../modelos/mes.typ");
const MODELO_ANUAL: &str = include_str!("../modelos/anual.typ");
const MODELO_TABELAS: &str = include_str!("../modelos/tabelas.typ");
const MODELO_FECHAMENTO: &str = include_str!("../modelos/fechamento.typ");
/// Capa, cartões e tabelas comuns aos três modelos (`#import "estilo.typ": *`).
const ESTILO: &str = include_str!("../modelos/estilo.typ");
/// Emoji e símbolos que aparecem em descrições ("💳 Fatura…"): fontes do Windows, se houver.
const FONTES_SISTEMA: [&str; 2] = ["C:/Windows/Fonts/seguiemj.ttf", "C:/Windows/Fonts/seguisym.ttf"];

fn fontes() -> &'static (LazyHash<FontBook>, Vec<Font>) {
    static F: OnceLock<(LazyHash<FontBook>, Vec<Font>)> = OnceLock::new();
    F.get_or_init(|| {
        let mut v: Vec<Font> = LETRAS.iter().flat_map(|l| Font::iter(Bytes::new(*l))).collect();
        for p in FONTES_SISTEMA {
            if let Ok(b) = std::fs::read(p) {
                v.extend(Font::iter(Bytes::new(b)));
            }
        }
        (LazyHash::new(FontBook::from_fonts(&v)), v)
    })
}

fn id(nome: &str) -> FileId {
    RootedPath::new(VirtualRoot::Project, VirtualPath::new(nome).expect("caminho fixo")).intern()
}

struct Mundo {
    lib: LazyHash<Library>,
    main: Source,
    estilo: Source,
    arquivos: HashMap<FileId, Bytes>,
}

impl World for Mundo {
    fn library(&self) -> &LazyHash<Library> {
        &self.lib
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &fontes().0
    }
    fn main(&self) -> FileId {
        self.main.id()
    }
    fn source(&self, i: FileId) -> FileResult<Source> {
        if i == self.main.id() {
            Ok(self.main.clone())
        } else if i == self.estilo.id() {
            Ok(self.estilo.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }
    fn file(&self, i: FileId) -> FileResult<Bytes> {
        self.arquivos.get(&i).cloned().ok_or(FileError::AccessDenied)
    }
    fn font(&self, i: usize) -> Option<Font> {
        fontes().1.get(i).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

fn erro(e: &[SourceDiagnostic]) -> ErroPdf {
    ErroPdf::Modelo(e.iter().map(|d| d.message.to_string()).collect::<Vec<_>>().join("; "))
}

/// Compila um modelo com `dados.json`, `icone.png` e os SVG dados.
fn compilar(d: &Dados, modelo: &str, dados: &Value, svgs: Vec<(&str, String)>) -> Result<Vec<u8>, ErroPdf> {
    let alta = d.cfg.extras.get("letraMaiusculas").and_then(Value::as_bool) != Some(false);
    let na_letra = |t: &str| if alta { t.replace("\"Jost\"", "\"Caixa Alta 09\"") } else { t.to_owned() };
    let mut arquivos = HashMap::from([
        (id("dados.json"), Bytes::new(dados.to_string().into_bytes())),
        (id("icone.png"), Bytes::new(ICONE)),
    ]);
    for (nome, svg) in svgs {
        arquivos.insert(id(nome), Bytes::new(na_letra(&svg).into_bytes()));
    }
    let mundo = Mundo {
        lib: LazyHash::new(Library::default()),
        main: Source::new(id("main.typ"), modelo.to_owned()),
        estilo: Source::new(id("estilo.typ"), na_letra(ESTILO)),
        arquivos,
    };
    let doc = typst::compile::<typst_layout::PagedDocument>(&mundo).output.map_err(|e| erro(&e))?;
    typst_pdf::pdf(&doc, &typst_pdf::PdfOptions::default()).map_err(|e| erro(&e))
}

fn txt(v: Centavos) -> String {
    v.to_string()
}

fn mes_longo(mes: u32) -> &'static str {
    MESES_LONGOS[mes as usize - 1]
}

fn nome_mes(m: AnoMes) -> String {
    format!("{} de {}", mes_longo(m.mes), m.ano)
}

fn extra<'a>(d: &'a Dados, k: &str) -> &'a str {
    d.cfg.extras.get(k).and_then(Value::as_str).unwrap_or("")
}

/// Capa: `pdfTitulo`, senão o nome das Preferências; e "Meu perfil" (nome completo, CPF/CNPJ).
fn capa(d: &Dados, titulo: &str, gerado_em: NaiveDate) -> Value {
    let nome = if extra(d, "pdfTitulo").is_empty() { extra(d, "nome") } else { extra(d, "pdfTitulo") };
    let eu = d.eu.first().map(|e| &e.extras);
    let s = |k: &str| eu.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or("").to_owned();
    let (completo, doc) = (s("nomeCompleto"), s("doc"));
    let perfil = if completo.is_empty() {
        String::new()
    } else if doc.is_empty() {
        completo
    } else {
        format!("{completo} · {} {doc}", if s("tipo") == "pj" { "CNPJ" } else { "CPF" })
    };
    let gerado = format!("Gerado em {} de {} de {}", gerado_em.day(), mes_longo(gerado_em.month()), gerado_em.year());
    json!({ "titulo": titulo, "nome": nome, "perfil": perfil, "gerado": gerado })
}

/// `PARTES_PDF`: seções que o usuário pode tirar do PDF do mês (Configurações › Relatórios, `pdfOcultos`).
pub const PARTES_PDF: [(&str, &str); 6] = [
    ("graf", "Gráfico dos últimos 6 meses (na capa)"),
    ("cats", "Saídas por categoria"),
    ("fontes", "Entradas por fonte"),
    ("lojas", "Onde gastei"),
    ("bancos", "Saldos dos bancos"),
    ("lanc", "Todos os lançamentos do mês"),
];

fn rotulo(s: Situacao) -> &'static str {
    match s {
        Situacao::Conta(s) => s.rotulo(),
        Situacao::Receb(s) => s.rotulo(),
    }
}

/// `corCatNome`.
fn cor_cat(d: &Dados, nome: &str) -> String {
    d.cats
        .iter()
        .find(|c| c.nome == nome || nome_cat(d, Some(&c.id)) == nome)
        .and_then(|c| c.cor.clone())
        .unwrap_or_else(|| graficos::NEUTRO.into())
}

/// `(p / sai * 100).toFixed(1)` com vírgula.
#[allow(clippy::cast_precision_loss)]
fn pct(p: Centavos, total: Centavos) -> String {
    if total.0 == 0 { "0%".into() } else { format!("{:.1}%", p.0 as f64 / total.0 as f64 * 100.0).replace('.', ",") }
}

/// O ícone de um banco: um quadradinho de `cor` com o desenho (`svg`) ou, sem ele, a `letra` em `tinta`.
#[derive(Clone, Debug, Default)]
pub struct Selo {
    pub cor: String,
    pub tinta: String,
    pub letra: String,
    pub svg: String,
}

/// `htmlRelatorioPdf`: o PDF caprichado do mês (capa com cartões e gráfico; categorias, fontes, lojas e bancos;
/// todos os lançamentos). As seções em `pdfOcultos` ficam de fora.
///
/// # Errors
/// Falha do Typst (não deveria acontecer com os modelos embutidos).
pub fn relatorio_mes(
    d: &Dados,
    m: AnoMes,
    hoje: NaiveDate,
    gerado_em: NaiveDate,
    selo: &dyn Fn(&Banco) -> Selo,
) -> Result<Vec<u8>, ErroPdf> {
    let ocultos: Vec<&str> = d
        .cfg
        .extras
        .get("pdfOcultos")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
    let tem = |k: &str| !ocultos.contains(&k);
    let (cm, rm) = (contas_do_mes(d, m), receb_do_mes(d, m));
    let ent: Centavos = rm.iter().map(|r| r.valor).sum();
    let sai: Centavos = cm.iter().map(|c| c.valor).sum();
    let pago: Centavos = cm.iter().filter(|c| c.paga).map(|c| c.valor).sum();
    let receb: Centavos = rm.iter().filter(|r| r.recebido).map(|r| r.valor).sum();
    let economia: Centavos = cm.iter().map(|c| economia(c)).sum();
    let cats = saidas_por_categoria(d, m);
    let fim_mes = add_dias(add_meses(m.primeiro_dia(), 1), -1);
    let serie: Vec<_> = serie_meses(d, m, 6)
        .into_iter()
        .map(|p| (format!("{}/{:02}", MESES[p.mes.mes as usize - 1], p.mes.ano % 100), p.entradas, p.saidas))
        .collect();
    let dados = json!({
        "capa": capa(d, &format!("Relatório de {}", nome_mes(m)), gerado_em),
        "cards": [
            ["Entradas", txt(ent), format!("recebido {}", txt(receb)), ent.0 < 0],
            ["Saídas", txt(sai), format!("pago {}", txt(pago)), sai.0 < 0],
            ["Resultado", txt(ent - sai), "previsto", (ent - sai).0 < 0],
            ["Economia com descontos", txt(economia), "", economia.0 < 0],
        ],
        "graf": tem("graf"),
        "cats": tem("cats").then(|| cats.iter().map(|g| [g.nome.clone(), txt(g.previsto), txt(g.realizado), pct(g.previsto, sai)]).collect::<Vec<_>>()),
        "fontes": tem("fontes").then(|| entradas_por_fonte(d, m).iter().map(|g| [g.nome.clone(), txt(g.previsto), txt(g.realizado)]).collect::<Vec<_>>()),
        "lojas": tem("lojas").then(|| gastos_por_loja(d, &m.to_string()).into_iter().take(10).map(|(l, v, n)| [l, n.to_string(), txt(v)]).collect::<Vec<_>>()),
        "bancos": tem("bancos").then(|| bancos_ativos(d).map(|b| {
            let s = selo(b);
            json!({ "nome": b.nome, "saldo": txt(saldo_real(d, b, fim_mes, hoje)), "cor": s.cor, "tinta": s.tinta, "letra": s.letra, "svg": s.svg })
        }).collect::<Vec<_>>()),
        "lanc": tem("lanc").then(|| lancamentos_mes(d, m, hoje).into_iter().map(|x| [data_br(x.data), x.tipo.into(), x.desc.trim_start_matches("💳 ").into(), x.grupo, x.banco, txt(x.valor), rotulo(x.sit).into()]).collect::<Vec<_>>()),
    });
    let barras: Vec<_> = cats.iter().map(|g| (g.nome.clone(), g.previsto, cor_cat(d, &g.nome))).collect();
    compilar(
        d,
        MODELO_MES,
        &dados,
        vec![("colunas.svg", graficos::colunas(&serie, None)), ("barras.svg", graficos::barras(&barras))],
    )
}

/// Relatório anual (a tela "Relatório anual" impressa): cartões, gráfico mês a mês, tabela mês a mês, categorias
/// × meses, fontes e lojas.
///
/// # Errors
/// Falha do Typst.
pub fn anual(d: &Dados, ano: i32, gerado_em: NaiveDate) -> Result<Vec<u8>, ErroPdf> {
    let a = relatorios::anual(d, ano);
    let res = a.entradas - a.saidas;
    let traco = |v: Centavos| if v.0 == 0 { "—".to_owned() } else { txt(v) };
    let meses: Vec<_> = a
        .meses
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let marca = if a.melhor == Some(i) {
                " 🏆 melhor mês"
            } else if a.pior == Some(i) {
                " ⚠️ pior mês"
            } else {
                ""
            };
            [
                format!("{}{marca}", mes_longo(x.mes.mes)),
                txt(x.entradas),
                txt(x.saidas),
                txt(x.entradas - x.saidas),
                txt(x.acumulado),
            ]
        })
        .collect();
    let categorias: Vec<Vec<String>> = a
        .categorias
        .iter()
        .map(|(n, v, t)| std::iter::once(n.clone()).chain(v.iter().map(|x| traco(*x))).chain([txt(*t)]).collect())
        .collect();
    let dados = json!({
        "capa": capa(d, &format!("Relatório anual de {ano}"), gerado_em),
        "cards": [
            ["Entradas no ano", txt(a.entradas), "", false],
            ["Saídas no ano", txt(a.saidas), "", false],
            ["Resultado do ano", txt(res), "", res.0 < 0],
            ["Média de saídas por mês", txt(a.media_saidas), format!("{} mês(es) com movimento", a.com_movimento), false],
        ],
        "meses": meses,
        "cab_meses": MESES,
        "categorias": categorias,
        "fontes": a.fontes.iter().map(|g| [g.nome.clone(), txt(g.previsto), txt(g.realizado)]).collect::<Vec<_>>(),
        "lojas": a.lojas.iter().map(|(l, v, n)| [l.clone(), n.to_string(), txt(*v)]).collect::<Vec<_>>(),
    });
    let pontos: Vec<_> =
        a.meses.iter().map(|x| (MESES[x.mes.mes as usize - 1].to_owned(), x.entradas, x.saidas)).collect();
    let acc: Vec<_> = a.meses.iter().map(|x| x.acumulado).collect();
    compilar(d, MODELO_ANUAL, &dados, vec![("colunas.svg", graficos::colunas(&pontos, Some(&acc)))])
}

/// Resumo do ano para o imposto de renda: `cards` são os totais (nome, valor) e `secoes`, as tabelas da tela.
///
/// # Errors
/// Falha do Typst.
pub fn imposto(
    d: &Dados,
    ano: i32,
    gerado_em: NaiveDate,
    cards: &[(&str, Centavos)],
    secoes: &[Secao],
) -> Result<Vec<u8>, ErroPdf> {
    let nota = "Só organiza os números lançados no app: não calcula imposto nem diz o que pode ser descontado.";
    tabelas(d, &format!("Imposto de renda · ano {ano}"), gerado_em, nota, cards, secoes)
}

/// "Baixar meus dados": tudo o que o app sabe de quem usa, em tabelas.
///
/// # Errors
/// Falha do Typst.
pub fn meus_dados(d: &Dados, gerado_em: NaiveDate, secoes: &[Secao]) -> Result<Vec<u8>, ErroPdf> {
    let nota = "Este arquivo não tem senha: guarde num lugar seguro.";
    tabelas(d, "Meus dados", gerado_em, nota, &[], secoes)
}

/// Capa, cartões e tabelas, uma embaixo da outra.
fn tabelas(
    d: &Dados,
    titulo: &str,
    gerado_em: NaiveDate,
    nota: &str,
    cards: &[(&str, Centavos)],
    secoes: &[Secao],
) -> Result<Vec<u8>, ErroPdf> {
    let tabela = |s: &Secao| {
        let numero = |i: &usize| s.linhas.iter().any(|l| matches!(l.get(*i), Some(Cel::Num(_))));
        json!({
            "titulo": s.titulo,
            "cab": s.cab,
            "linhas": s.linhas.iter().map(|l| l.iter().map(Cel::to_string).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "num": (0..s.cab.len()).filter(numero).collect::<Vec<_>>(),
            "larga": s.larga,
            "vazio": s.vazio,
        })
    };
    let dados = json!({
        "capa": capa(d, titulo, gerado_em),
        "nota": nota,
        "cards": cards.iter().map(|(t, v)| json!([t, txt(*v), "", false])).collect::<Vec<_>>(),
        "secoes": secoes.iter().map(tabela).collect::<Vec<_>>(),
    });
    compilar(d, MODELO_TABELAS, &dados, vec![])
}

/// Fechamento do mês: os 6 passos com o que falta em cada um (textos da tela do original).
///
/// # Errors
/// Falha do Typst.
pub fn fechamento(d: &Dados, m: AnoMes, gerado_em: NaiveDate) -> Result<Vec<u8>, ErroPdf> {
    let f = relatorios::fechamento(d, m);
    let lista = |v: &[String]| if v.len() > 4 { format!("{}…", v[..4].join(", ")) } else { v.join(", ") };
    let saldos = if f.falta_saldo.is_empty() {
        "Todos os saldos digitados.".into()
    } else {
        format!("Falta o saldo final de {}: {}", f.falta_saldo.len(), lista(&f.falta_saldo))
    };
    let extrato = match (f.extrato_sem_par, f.extrato_no_mes) {
        (0, true) => "Extrato do mês todo conciliado.".into(),
        (0, false) => "Nenhum extrato importado neste mês (opcional).".into(),
        (n, _) => format!("{n} lançamento(s) do extrato sem par."),
    };
    let contas = if f.contas_abertas == 0 {
        "Todas pagas.".into()
    } else {
        format!("{} conta(s) em aberto: {}", f.contas_abertas, txt(f.valor_aberto))
    };
    let entradas = if f.nao_recebidas == 0 {
        "Tudo recebido.".into()
    } else {
        format!("{} entrada(s) ainda não marcada(s) como recebida(s): {}", f.nao_recebidas, txt(f.valor_nao_recebido))
    };
    let orcamentos = if f.estourados.is_empty() {
        "Nenhum orçamento estourado.".into()
    } else {
        format!(
            "Estourou: {}",
            f.estourados.iter().map(|(n, p)| format!("{n} ({p:.0}%)")).collect::<Vec<_>>().join(", ")
        )
    };
    let fim = f.fechado.as_ref().map_or_else(
        || "Confira o relatório, gere o PDF e marque o mês como fechado.".to_owned(),
        |dia| format!("Mês fechado em {}.", dia.parse::<NaiveDate>().map_or_else(|_| dia.clone(), data_br)),
    );
    let passos: [(&str, bool, String); 6] = [
        ("📒 Saldos do 1º e do último dia", f.falta_saldo.is_empty(), saldos),
        ("🔗 Conciliação com o extrato", f.extrato_sem_par == 0, extrato),
        ("🧾 Contas do mês pagas", f.contas_abertas == 0, contas),
        ("📥 Entradas recebidas", f.nao_recebidas == 0, entradas),
        ("🎯 Orçamentos", f.estourados.is_empty(), orcamentos),
        ("📑 Relatório e fechamento", f.fechado.is_some(), fim),
    ];
    let dados = json!({
        "capa": capa(d, &format!("Fechamento de {}", nome_mes(m)), gerado_em),
        "resumo": format!("{} de 6 passos em dia", f.passos_ok()),
        "passos": passos.iter().map(|(t, ok, det)| json!({ "titulo": t, "ok": ok, "detalhe": det })).collect::<Vec<_>>(),
    });
    compilar(d, MODELO_FECHAMENTO, &dados, vec![])
}

/// Mês que o relatório automático deve salvar hoje (`relatorioAutomatico`): o mês passado, se `relAuto` está
/// ligado, não é modo demo, ainda não foi salvo (`relAutoFeito`) e tem alguma conta ou entrada.
#[must_use]
pub fn mes_do_automatico(d: &Dados, hoje: NaiveDate, demo: bool) -> Option<AnoMes> {
    let m = AnoMes::de(hoje).somar(-1);
    let ligado = d.cfg.extras.get("relAuto").and_then(Value::as_bool).unwrap_or(false);
    let feito = extra(d, "relAutoFeito") == m.to_string();
    (ligado && !demo && !feito && (!contas_do_mes(d, m).is_empty() || !receb_do_mes(d, m).is_empty())).then_some(m)
}

/// Salva o relatório automático em `pasta/relatorio-AAAA-MM.pdf`, sem perguntar onde, e marca `relAutoFeito`.
/// `None` se não há o que salvar hoje.
///
/// # Errors
/// Falha ao montar ou gravar o PDF; aí `relAutoFeito` não muda e ele tenta de novo na próxima abertura.
pub fn salvar_automatico(d: &mut Dados, hoje: NaiveDate, demo: bool, pasta: &Path) -> Result<Option<PathBuf>, ErroPdf> {
    let Some(m) = mes_do_automatico(d, hoje, demo) else { return Ok(None) };
    let pdf = relatorio_mes(d, m, hoje, hoje, &|_| Selo {
        cor: "#64748b".into(),
        tinta: "#ffffff".into(),
        ..Selo::default()
    })?;
    std::fs::create_dir_all(pasta)?;
    let arq = pasta.join(format!("relatorio-{m}.pdf"));
    std::fs::write(&arq, pdf)?;
    d.cfg.extras.insert("relAutoFeito".into(), Value::String(m.to_string()));
    Ok(Some(arq))
}
