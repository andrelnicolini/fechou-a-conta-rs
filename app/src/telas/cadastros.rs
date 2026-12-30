//! Cadastros: a mesma tela para categorias, contas, cartões, chaves PIX, fornecedores, lojas, aplicações, assinaturas,
//! fontes de entrada e motivos: a lista, o painel do item escolhido (em `ficha`) e a janela de editar. As regras de cada
//! coleção (criar, excluir, o que é válido) ficam no módulo da tela dela; aqui ficam os campos e a leitura deles.

use std::cell::RefCell;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::cartao::limite_usado;
use fc_core::regras::categorizacao::sem_acento;
use fc_core::regras::compras::proximas;
use fc_core::regras::conciliacao::saldo_real;
use slint::{ComponentHandle, Model, SharedString};

use super::comum::{
    BANDEIRAS, SIMBOLOS, com, cor as cor_num, cor_hex, gravar, modelo, nome_banco, opcoes, rotulo_cat, selo_banco,
    tinta,
};
use super::{aplic, assinaturas, bancos, cartoes, categorias, contas, entradas, lojas, motivos, pix};
use crate::estado::{AppEstado, Estado};
use crate::{
    Amostra, Ap, Bc, CampoCad, Cc, Cd, CelCad, ColCad, Cx, Form, GrupoCad, ItemCad, Lj, ParCad, Principal, Px, servicos,
};

mod ficha;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cad {
    Categorias,
    Bancos,
    Cartoes,
    Pix,
    Fornecedores,
    Lojas,
    Aplicacoes,
    Fontes,
    Motivos,
    Assinaturas,
}

impl Cad {
    /// O cadastro que esta tela e vista mostram, se for um.
    #[must_use]
    pub fn de(tela: &str, vis: &str) -> Option<Self> {
        Some(match (tela, vis) {
            ("categorias", _) => Self::Categorias,
            ("bancos", "cad") => Self::Bancos,
            ("cartoes", "cad") => Self::Cartoes,
            ("pix", _) => Self::Pix,
            ("lojas", _) => Self::Lojas,
            ("aplic", "cad") => Self::Aplicacoes,
            ("entradas", _) => Self::Fontes,
            ("motivos", _) => Self::Motivos,
            ("compras", "assinaturas-cad") => Self::Assinaturas,
            _ => return None,
        })
    }

    fn dica(self) -> &'static str {
        match self {
            Self::Categorias => "Com orçamento, o Dashboard mostra quanto já foi gasto e avisa a partir de 80%.",
            Self::Bancos => {
                "O saldo atual parte do último saldo digitado (o inicial ou o de Saldos do mês) e soma o que entrou e saiu depois. Os saldos ficam em Meus Bancos › Contas."
            }
            Self::Cartoes => {
                "Ao mudar os dias ou o nome, as faturas ainda não pagas acompanham. As compras ficam em Meus Bancos › Cartões."
            }
            Self::Pix => "Cadastro só para controle: o app não faz pagamentos.",
            Self::Lojas | Self::Fornecedores => {
                "As notas fiscais reconhecem a loja pelo CNPJ e já entram com esta categoria. Lojas novas das notas aparecem aqui sozinhas. Fornecedor é quem você paga (pintor, diarista, aluguel…), com o banco à mão na hora de pagar."
            }
            Self::Aplicacoes => {
                "Mudou o saldo aqui? A diferença entra no histórico como rendimento de hoje e a conta do banco não muda. Aportes e resgates, que saem e voltam para a conta, ficam em Meus Bancos › Aplicações."
            }
            Self::Fontes => {
                "Renomear atualiza todas as entradas da fonte. Com um dia de lembrete, o Dashboard avisa enquanto a entrada do mês não for lançada."
            }
            Self::Motivos => {
                "Aparecem como sugestão ao pagar uma conta com desconto. As contas já pagas guardam o nome da época."
            }
            Self::Assinaturas => {
                "Quando chega o dia, o app avisa no Dashboard. Para lançar e ver as que o app descobriu sozinho, use Meu Movimento › Assinaturas."
            }
        }
    }

    /// Os grupos da lista desta aba: o cadastro de cada um e o título. Quase todas têm um só, sem título.
    fn secoes(self) -> Vec<(Self, &'static str)> {
        match self {
            Self::Pix => vec![(self, "Minhas chaves"), (self, "Chaves de terceiros")],
            Self::Lojas => vec![(self, "Estabelecimentos"), (Self::Fornecedores, "Fornecedores")],
            _ => vec![(self, "")],
        }
    }

    /// O que a linha de baixo da lista soma; vazio, não tem.
    fn soma(self) -> &'static str {
        match self {
            Self::Categorias => "Orçamento por mês",
            Self::Bancos => "Saldo nas contas",
            Self::Cartoes => "Limite dos cartões",
            Self::Lojas => "Gasto nos estabelecimentos",
            Self::Aplicacoes => "Total guardado",
            Self::Assinaturas => "Por mês, em média",
            Self::Pix | Self::Fornecedores | Self::Fontes | Self::Motivos => "",
        }
    }
}

/// O que a coluna aceita; os números são os do `ColCad.tipo` em `cadastros.slint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tipo {
    Ler = 0,
    Texto = 1,
    Data = 2,
    Mes = 3,
    Lista = 4,
    Cor = 5,
    Valor = 6,
    LerValor = 7,
    Icone = 8,
    Simbolo = 9,
}

struct Col {
    titulo: &'static str,
    tipo: Tipo,
    opcoes: Vec<String>,
}

fn col(titulo: &'static str, tipo: Tipo) -> Col {
    Col { titulo, tipo, opcoes: Vec::new() }
}

fn lista(titulo: &'static str, opcoes: Vec<String>) -> Col {
    Col { titulo, tipo: Tipo::Lista, opcoes }
}

fn textos(l: &[&str]) -> Vec<String> {
    l.iter().map(|t| (*t).to_owned()).collect()
}

fn com_nenhum(l: impl Iterator<Item = String>) -> Vec<String> {
    std::iter::once("—".to_owned()).chain(l).collect()
}

fn contas_do_app(d: &Dados) -> Vec<String> {
    com_nenhum(bancos_ativos(d).map(|b| b.nome.clone()))
}

/// O banco na posição `i` de `contas_do_app`.
fn banco_em(d: &Dados, i: usize) -> Option<Id> {
    i.checked_sub(1).and_then(|i| bancos_ativos(d).nth(i)).map(|b| b.id.clone())
}

/// As categorias que podem ter outras dentro.
fn grupos(d: &Dados) -> impl Iterator<Item = &fc_core::entidades::Categoria> {
    d.cats.iter().filter(|c| c.pai_id.is_none())
}

fn colunas(c: Cad, d: &Dados) -> Vec<Col> {
    use Tipo::{Cor, Data, Icone, Ler, LerValor, Mes, Simbolo, Texto, Valor};
    let nome = || col("Nome", Texto);
    let conta = |t| lista(t, contas_do_app(d));
    match c {
        Cad::Categorias => vec![
            nome(),
            lista("Fica dentro de", com_nenhum(grupos(d).map(|c| c.nome.clone()))),
            col("Orçamento por mês", Valor),
            conta("Banco padrão"),
            col("Contas", Ler),
            col("Gasto no mês", LerValor),
            col("Cor", Cor),
            col("Ícone", Icone),
        ],
        Cad::Bancos => vec![
            nome(),
            lista("Tipo", textos(&bancos::TIPOS)),
            col("Agência", Texto),
            col("Conta", Texto),
            col("Saldo inicial", Valor),
            col("No dia", Data),
            lista("Encerrada", textos(&["Não", "Sim"])),
            col("Saldo hoje", LerValor),
            col("Cor", Cor),
            col("Símbolo", Simbolo),
        ],
        Cad::Cartoes => vec![
            nome(),
            col("Apelido", Texto),
            col("Final", Texto),
            lista("Bandeira", com_nenhum(BANDEIRAS.iter().map(|b| b.1.to_owned()))),
            conta("Paga pela conta"),
            col("Limite", Valor),
            col("Fecha no dia", Texto),
            col("Vence no dia", Texto),
            col("Usado agora", LerValor),
            col("Cor", Cor),
            col("Símbolo", Simbolo),
        ],
        Cad::Pix => vec![
            nome(),
            lista("De quem", textos(&["De terceiros", "Minha"])),
            col("Chave", Texto),
            lista("Tipo", textos(&pix::TIPOS)),
            col("Banco", Texto),
        ],
        Cad::Fornecedores => vec![
            nome(),
            col("CPF ou CNPJ", Texto),
            col("Banco", Texto),
            lista("Tipo", textos(&bancos::TIPOS)),
            col("Agência", Texto),
            col("Conta", Texto),
        ],
        Cad::Lojas => vec![
            nome(),
            col("CNPJ", Texto),
            lista("Categoria das compras", com_nenhum(contas::cats_em_ordem(d).into_iter().map(|c| c.1))),
            col("Compras", Ler),
            col("Total gasto", LerValor),
        ],
        Cad::Aplicacoes => vec![
            nome(),
            lista("Tipo", textos(&aplic::TIPOS.map(aplic::rotulo))),
            conta("Conta de origem"),
            col("Saldo", Valor),
            col("Abertura", Data),
            col("Meta", Valor),
            col("Alcançar até", Mes),
            col("Ícone", Icone),
        ],
        Cad::Fontes => {
            vec![nome(), col("Lembrar no dia", Texto), col("Entradas", Ler), col("Cor", Cor), col("Ícone", Icone)]
        }
        Cad::Motivos => vec![nome(), col("Contas", Ler)],
        // tem a própria janela, a mesma de Meu Movimento
        Cad::Assinaturas => vec![
            col("Nome", Ler),
            col("Categoria", Ler),
            col("Cobrada em", Ler),
            col("Quando", Ler),
            col("Próxima cobrança", Ler),
            col("Valor", LerValor),
            col("Por ano", LerValor),
        ],
    }
}

struct Linha {
    id: String,
    nome: String,
    celulas: Vec<CelCad>,
}

fn txt(t: impl Into<SharedString>) -> CelCad {
    CelCad { texto: t.into(), indice: -1, ..CelCad::default() }
}

fn valor(v: Option<Centavos>) -> CelCad {
    txt(v.map_or_default(Centavos::numero))
}

/// Uma escolha: `i` é a posição nas opções da coluna; fora delas aparece só o texto.
fn opcao(i: Option<usize>, t: &str) -> CelCad {
    CelCad { indice: i.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1), ..txt(crate::icones::separar(t).1) }
}

fn entre(l: &[&str], t: Option<&str>) -> CelCad {
    opcao(l.iter().position(|x| Some(*x) == t), t.unwrap_or("—"))
}

fn banco_cel(d: &Dados, id: Option<&Id>) -> CelCad {
    let i = id.map_or(Some(0), |id| bancos_ativos(d).position(|b| b.id == *id).map(|i| i + 1));
    opcao(i, &nome_banco(d, id))
}

fn selo_cel((cor, letra, inicial): (slint::Color, slint::Color, String), hex: &str) -> CelCad {
    CelCad { cor, letra, inicial: inicial.into(), ..txt(hex) }
}

/// O símbolo escolhido (vazio = o do banco) e o que aparece hoje.
fn simbolo_cel(x: &Extras, hoje: String) -> CelCad {
    CelCad { inicial: hoje.into(), ..txt(x.get("simbolo").and_then(|v| v.as_str()).unwrap_or("")) }
}

fn cor_cel(hex: Option<&str>) -> CelCad {
    CelCad { cor: cor_hex(hex), ..txt(hex.unwrap_or("")) }
}

#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    reason = "uma lista por cadastro, na ordem das colunas"
)]
fn linhas(c: Cad, e: &AppEstado) -> Vec<Linha> {
    let d = &e.dados;
    let o = |t: &Option<String>| txt(t.as_deref().unwrap_or(""));
    let linha = |id: &Id, nome: &str, celulas: Vec<CelCad>| Linha {
        id: id.as_str().to_owned(),
        nome: nome.to_owned(),
        celulas,
    };
    match c {
        Cad::Categorias => d
            .cats
            .iter()
            .map(|k| {
                let n = d.contas.iter().filter(|x| x.cat_id.as_ref() == Some(&k.id)).count();
                let (gasto, nivel) = categorias::gasto(d, k, e);
                let pai = k.pai_id.as_ref().and_then(|p| grupos(d).enumerate().find(|g| g.1.id == *p));
                let (grupo, nome_grupo) =
                    (Some(pai.map_or(0, |g| g.0 + 1)), pai.map_or("—".into(), |g| g.1.nome.clone()));
                linha(
                    &k.id,
                    &k.nome,
                    vec![
                        txt(&k.nome),
                        opcao(grupo, &nome_grupo),
                        valor(k.limite),
                        banco_cel(d, categorias::banco_padrao(d, &k.id).as_ref()),
                        txt(n.to_string()),
                        CelCad { alerta: nivel, ..txt(gasto) },
                        cor_cel(k.cor.as_deref()),
                        o(&k.icone),
                    ],
                )
            })
            .collect(),
        Cad::Bancos => d
            .bancos
            .iter()
            .map(|b| {
                let encerrada = b.encerrado == Some(true);
                linha(
                    &b.id,
                    &b.nome,
                    vec![
                        txt(&b.nome),
                        entre(&bancos::TIPOS, b.tipo.as_deref()),
                        o(&b.agencia),
                        o(&b.conta),
                        valor(Some(b.saldo_inicial)),
                        txt(b.data_saldo.map_or_default(data_br)),
                        opcao(Some(usize::from(encerrada)), if encerrada { "Sim" } else { "Não" }),
                        valor(Some(saldo_real(d, b, e.hoje, e.hoje))),
                        selo_cel(selo_banco(b), b.cor.as_deref().unwrap_or("")),
                        simbolo_cel(&b.extras, selo_banco(b).2),
                    ],
                )
            })
            .collect(),
        Cad::Cartoes => d
            .cartoes
            .iter()
            .map(|k| {
                let b = cartoes::bandeira(k);
                linha(
                    &k.id,
                    &k.nome,
                    vec![
                        txt(&k.nome),
                        txt(cartoes::campo(k, "apelido")),
                        txt(cartoes::campo(k, "final4")),
                        opcao(Some(b.map_or(0, |i| i + 1)), b.map_or("—", |i| BANDEIRAS[i].1)),
                        banco_cel(d, k.banco_id.as_ref()),
                        valor(k.limite),
                        txt(k.fecha.to_string()),
                        txt(k.vence.to_string()),
                        valor(Some(limite_usado(d, k))),
                        selo_cel(cartoes::selo_cartao(d, k), k.cor.as_deref().unwrap_or("")),
                        simbolo_cel(&k.extras, cartoes::selo_cartao(d, k).2),
                    ],
                )
            })
            .collect(),
        Cad::Pix => d
            .pix
            .iter()
            .map(|p| {
                let minha = p.dono.as_deref() == Some("minha");
                linha(
                    &p.id,
                    p.nome.as_deref().unwrap_or(""),
                    vec![
                        o(&p.nome),
                        opcao(Some(usize::from(minha)), if minha { "Minha" } else { "De terceiros" }),
                        txt(pix::na_tela(p)),
                        entre(&pix::TIPOS, p.tipo.as_deref()),
                        o(&p.banco),
                    ],
                )
            })
            .collect(),
        Cad::Fornecedores => d
            .favs
            .iter()
            .map(|f| {
                linha(
                    &f.id,
                    &f.nome,
                    vec![
                        txt(&f.nome),
                        txt(f.doc.as_deref().map_or_default(bancos::fmt_doc)),
                        o(&f.banco),
                        entre(&bancos::TIPOS, f.tipo.as_deref()),
                        o(&f.agencia),
                        o(&f.conta),
                    ],
                )
            })
            .collect(),
        Cad::Lojas => {
            let ids = lojas::cats(d);
            d.lojas
                .iter()
                .map(|l| {
                    let (n, total) =
                        lojas::contas_da_loja(d, l).fold((0, Centavos(0)), |(n, t), c| (n + 1, t + c.valor));
                    let cat = if l.cat_id.is_some() { rotulo_cat(d, l.cat_id.as_ref()).0 } else { "—".into() };
                    linha(
                        &l.id,
                        &l.nome,
                        vec![
                            txt(&l.nome),
                            txt(l.cnpj.as_deref().map_or_default(bancos::fmt_doc)),
                            opcao(ids.iter().position(|i| *i == l.cat_id), &cat),
                            txt(n.to_string()),
                            valor(Some(total)),
                        ],
                    )
                })
                .collect()
        }
        Cad::Aplicacoes => d
            .aplic
            .iter()
            .map(|a| {
                let l = vec![
                    txt(&a.nome),
                    entre(&aplic::TIPOS.map(aplic::rotulo), a.tipo.as_deref().map(aplic::rotulo)),
                    banco_cel(d, a.banco_id.as_ref()),
                    valor(Some(aplic::saldo(a))),
                    txt(a.abertura().map_or_default(data_br)),
                    valor(a.meta),
                    txt(a.prazo.map_or_default(|p| format!("{:02}/{}", p.mes, p.ano))),
                    txt(aplic::icone(a)),
                ];
                linha(&a.id, &a.nome, l)
            })
            .collect(),
        Cad::Fontes => d
            .plats
            .iter()
            .map(|p| {
                let n = d.receb.iter().filter(|r| r.origem.as_deref() == Some(p.nome.as_str())).count();
                linha(
                    &p.id,
                    &p.nome,
                    vec![
                        txt(&p.nome),
                        txt(p.lembrete.map_or_default(|x| x.to_string())),
                        txt(n.to_string()),
                        cor_cel(p.cor.as_deref()),
                        o(&p.icone),
                    ],
                )
            })
            .collect(),
        // os motivos são uma lista de nomes: a posição faz as vezes do id
        Cad::Motivos => fc_core::regras::relatorios::motivos(d)
            .into_iter()
            .enumerate()
            .map(|(i, (m, n))| Linha { id: i.to_string(), celulas: vec![txt(&m), txt(n.to_string())], nome: m })
            .collect(),
        Cad::Assinaturas => proximas(d)
            .into_iter()
            .map(|(a, quando)| {
                let celulas = vec![
                    txt(&a.nome),
                    txt(rotulo_cat(d, a.cat_id.as_ref()).0),
                    txt(assinaturas::onde(d, &a)),
                    txt(assinaturas::cada(a.meses)),
                    txt(data_br(quando)),
                    valor(Some(a.valor)),
                    valor(Some(a.por_ano())),
                ];
                Linha { id: a.id, nome: a.nome, celulas }
            })
            .collect(),
    }
}

/// Texto obrigatório: guarda e diz se mudou.
fn obrigatorio(alvo: &mut String, t: &str) -> Result<bool, String> {
    if t.is_empty() {
        return Err("O nome não pode ficar vazio.".into());
    }
    Ok(trocar(alvo, t.to_owned()))
}

fn trocar<T: PartialEq>(alvo: &mut T, novo: T) -> bool {
    let mudou = *alvo != novo;
    *alvo = novo;
    mudou
}

fn opcional(t: &str) -> Option<String> {
    Some(t.to_owned()).filter(|t| !t.is_empty())
}

/// CPF ou CNPJ só com os números; vazio = nenhum.
fn documento(t: &str, tamanhos: &[usize], erro: &str) -> Result<Option<String>, String> {
    let doc: String = t.chars().filter(char::is_ascii_digit).collect();
    if t.is_empty() || tamanhos.contains(&doc.len()) { Ok(opcional(&doc)) } else { Err(erro.into()) }
}

/// Valor maior que zero, ou nenhum.
fn dinheiro(t: &str) -> Result<Option<Centavos>, String> {
    if t.is_empty() {
        return Ok(None);
    }
    Centavos::ler(t).map(|v| Some(v).filter(|v| v.0 > 0)).ok_or_else(|| "Escreva um valor (ex.: 1.234,56).".into())
}

/// Guarda o símbolo escolhido.
fn trocar_simbolo(x: &mut Extras, t: &str) -> bool {
    let mudou = x.get("simbolo").and_then(|v| v.as_str()).unwrap_or("") != t;
    if mudou {
        x.insert("simbolo".into(), t.into());
    }
    mudou
}

/// Muda o `campo` (título da coluna) da linha `id` para o texto `t` ou a opção `i`. `Ok(false)`: já era assim.
///
/// # Errors
/// Texto para mostrar quando o que foi digitado não serve; nada muda.
#[allow(clippy::too_many_lines, clippy::many_single_char_names, reason = "um caso por campo de cada cadastro")]
fn mudar(c: Cad, d: &mut Dados, id: &Id, campo: &str, t: &str, i: usize, hoje: NaiveDate) -> Result<bool, String> {
    const SUMIU: &str = "Este cadastro não existe mais.";
    let t = t.trim();
    // conta e cartão sem cor escolhida usam a do banco
    let sem_cor = t.is_empty() && matches!(c, Cad::Bancos | Cad::Cartoes);
    if campo == "Cor" && !sem_cor && crate::tema::hex(t).is_none() {
        return Err("Escreva a cor como #RRGGBB (ex.: #15803D).".into());
    }
    let banco = banco_em(d, i);
    let tipo = |l: &[&str]| l.get(i).map(|t| (*t).to_owned());
    match c {
        Cad::Categorias => {
            if campo == "Nome" && d.cats.iter().any(|k| k.id != *id && sem_acento(&k.nome) == sem_acento(t)) {
                return Err("Já existe uma categoria com esse nome.".into());
            }
            if campo == "Fica dentro de" {
                let pai = i.checked_sub(1).and_then(|i| grupos(d).nth(i)).map(|g| g.id.clone());
                return categorias::mudar_grupo(d, id, pai);
            }
            if campo == "Banco padrão" {
                return Ok(categorias::mudar_banco(d, id, banco.as_ref()));
            }
            let k = d.cats.iter_mut().find(|k| k.id == *id).ok_or(SUMIU)?;
            Ok(match campo {
                "Cor" => trocar(&mut k.cor, Some(t.to_owned())),
                "Ícone" => trocar(&mut k.icone, Some(opcional(t).unwrap_or_else(|| "🏷️".into()))),
                "Nome" => obrigatorio(&mut k.nome, t)?,
                _ => trocar(&mut k.limite, dinheiro(t)?),
            })
        }
        Cad::Fontes => match campo {
            "Nome" if t.is_empty() => Err("O nome não pode ficar vazio.".into()),
            "Nome" => entradas::renomear(d, id, t),
            "Lembrar no dia" if !t.is_empty() && !t.parse().is_ok_and(|n: u32| (1..=31).contains(&n)) => {
                Err("O dia vai de 1 a 31 (ou deixe em branco).".into())
            }
            "Lembrar no dia" => Ok(entradas::lembrete(d, id, t)),
            _ => {
                let p = d.plats.iter_mut().find(|p| p.id == *id).ok_or(SUMIU)?;
                Ok(if campo == "Cor" {
                    trocar(&mut p.cor, Some(t.to_owned()))
                } else {
                    trocar(&mut p.icone, Some(opcional(t).unwrap_or_else(|| "🛍️".into())))
                })
            }
        },
        Cad::Motivos => {
            if t.is_empty() {
                return Err("O nome não pode ficar vazio.".into());
            }
            motivos::renomear(d, id.as_str().parse().map_err(|_| SUMIU)?, t).map_err(Into::into)
        }
        Cad::Bancos => match campo {
            "Saldo inicial" => bancos::mudar(d, id, "inicial", t, hoje),
            "No dia" => bancos::mudar(d, id, "dia", t, hoje),
            _ => {
                let b = d.bancos.iter_mut().find(|b| b.id == *id).ok_or(SUMIU)?;
                Ok(match campo {
                    "Cor" => trocar(&mut b.cor, opcional(t)),
                    "Nome" => obrigatorio(&mut b.nome, t)?,
                    "Tipo" => trocar(&mut b.tipo, tipo(&bancos::TIPOS)),
                    "Símbolo" => trocar_simbolo(&mut b.extras, t),
                    "Encerrada" if i == usize::from(b.encerrado == Some(true)) => false,
                    "Encerrada" => trocar(&mut b.encerrado, (i == 1).then_some(true)),
                    "Agência" => trocar(&mut b.agencia, opcional(t)),
                    _ => trocar(&mut b.conta, opcional(t)),
                })
            }
        },
        Cad::Cartoes => match campo {
            "Fecha no dia" | "Vence no dia" => cartoes::mudar_dia(d, id, campo == "Fecha no dia", t),
            "Paga pela conta" => Ok(cartoes::mudar_banco(d, id, banco.as_ref())),
            _ => {
                let k = d.cartoes.iter_mut().find(|k| k.id == *id).ok_or(SUMIU)?;
                Ok(match campo {
                    "Cor" => trocar(&mut k.cor, opcional(t)),
                    "Nome" => obrigatorio(&mut k.nome, t)?,
                    "Símbolo" => trocar_simbolo(&mut k.extras, t),
                    "Apelido" => cartoes::por_campo(k, "apelido", t)?,
                    "Final" => cartoes::por_campo(k, "final4", t)?,
                    "Bandeira" => {
                        let antes = cartoes::bandeira(k);
                        cartoes::por_bandeira(k, i.checked_sub(1));
                        antes != cartoes::bandeira(k)
                    }
                    _ => trocar(&mut k.limite, dinheiro(t)?),
                })
            }
        },
        Cad::Pix => {
            let p = d.pix.iter_mut().find(|p| p.id == *id).ok_or(SUMIU)?;
            match campo {
                "Nome" if t.is_empty() => Err("O nome não pode ficar vazio.".into()),
                "Nome" => Ok(trocar(&mut p.nome, Some(t.to_owned()))),
                "De quem" => Ok(trocar(&mut p.dono, Some(if i == 1 { "minha" } else { "favorecido" }.into()))),
                "Tipo" => pix::mudar_tipo(p, pix::TIPOS.get(i).copied().unwrap_or("")),
                "Chave" => pix::mudar_chave(p, t),
                _ => Ok(trocar(&mut p.banco, Some(t.to_owned()))),
            }
        }
        Cad::Fornecedores => {
            let f = d.favs.iter_mut().find(|f| f.id == *id).ok_or(SUMIU)?;
            Ok(match campo {
                "Nome" => obrigatorio(&mut f.nome, t)?,
                "CPF ou CNPJ" => trocar(&mut f.doc, documento(t, &[11, 14], "CPF tem 11 números e CNPJ tem 14.")?),
                "Banco" => trocar(&mut f.banco, opcional(t)),
                "Tipo" => trocar(&mut f.tipo, tipo(&bancos::TIPOS)),
                "Agência" => trocar(&mut f.agencia, opcional(t)),
                _ => trocar(&mut f.conta, opcional(t)),
            })
        }
        Cad::Lojas => match campo {
            "Nome" => lojas::renomear(d, id, t),
            "CNPJ" => {
                let doc = documento(t, &[14], "O CNPJ precisa ter 14 números (ou deixe em branco).")?;
                lojas::mudar_cnpj(d, id, doc.as_deref().unwrap_or(""))
            }
            _ => {
                let cat = lojas::cats(d).get(i).cloned().flatten();
                Ok(trocar(&mut d.lojas.iter_mut().find(|l| l.id == *id).ok_or(SUMIU)?.cat_id, cat))
            }
        },
        Cad::Aplicacoes => {
            let a = d.aplic.iter_mut().find(|a| a.id == *id).ok_or(SUMIU)?;
            Ok(match campo {
                "Ícone" if t == aplic::icone(a) => false,
                "Ícone" => {
                    a.extras.insert("icone".into(), t.into());
                    true
                }
                "Nome" => obrigatorio(&mut a.nome, t)?,
                "Tipo" => trocar(&mut a.tipo, tipo(&aplic::TIPOS)),
                "Conta de origem" => trocar(&mut a.banco_id, banco),
                "Meta" => trocar(&mut a.meta, dinheiro(t)?),
                "Abertura" => aplic::mudar_abertura(a, t, hoje)?,
                "Saldo" => aplic::mudar_saldo(a, t, hoje)?,
                _ => {
                    let prazo = if t.is_empty() {
                        None
                    } else {
                        Some(aplic::ler_mes(t).ok_or("Escreva o prazo como mm/aaaa.")?)
                    };
                    trocar(&mut a.prazo, prazo)
                }
            })
        }
        Cad::Assinaturas => Ok(false),
    }
}

/// Os campos que a pessoa mudou na janela: título, texto e opção.
type Mudanca = (&'static str, String, usize);

fn mudancas(cols: &[Col], antes: &[CelCad], depois: &[CelCad]) -> Vec<Mudanca> {
    let mut l: Vec<Mudanca> = cols
        .iter()
        .zip(antes.iter().zip(depois))
        .filter(|(k, (a, b))| match k.tipo {
            Tipo::Ler | Tipo::LerValor => false,
            Tipo::Lista => a.indice != b.indice,
            _ => a.texto != b.texto,
        })
        // colado de outro lugar pode vir com quebra de linha
        .map(|(k, (_, b))| (k.titulo, b.texto.replace(['\r', '\n'], " "), usize::try_from(b.indice).unwrap_or(0)))
        .collect();
    // a chave PIX antes do tipo, que acompanha a chave
    l.sort_by_key(|m| m.0 != "Chave");
    l
}

/// Guarda as mudanças todas ou, com erro em uma, nenhuma.
///
/// # Errors
/// "Campo: o que está errado", para aparecer embaixo do campo.
fn aplicar(c: Cad, d: &mut Dados, id: &Id, l: &[Mudanca], hoje: NaiveDate) -> Result<bool, String> {
    let mut novo = d.clone();
    let mut mudou = false;
    for (campo, t, i) in l {
        mudou |= mudar(c, &mut novo, id, campo, t, *i, hoje).map_err(|erro| format!("{campo}: {erro}"))?;
    }
    *d = novo;
    Ok(mudou)
}

/// O que a lista mostra: a linha embaixo do nome e o valor à direita.
fn principal(c: Cad, cols: &[Col], l: &Linha) -> (String, Option<Centavos>) {
    let cel = |t: &str| cols.iter().position(|k| k.titulo == t).map_or("", |i| l.celulas[i].texto.as_str());
    let juntar = |l: &[&str]| l.iter().filter(|t| !matches!(**t, "" | "—")).copied().collect::<Vec<_>>().join(" · ");
    let v = |t: &str| Centavos::ler(cel(t));
    match c {
        Cad::Categorias => (juntar(&[cel("Fica dentro de")]), v("Orçamento por mês")),
        Cad::Bancos => {
            let encerrada = if cel("Encerrada") == "Sim" { "Encerrada" } else { "" };
            (juntar(&[cel("Tipo"), encerrada]), v("Saldo hoje"))
        }
        Cad::Cartoes => {
            let fim = if cel("Final").is_empty() { String::new() } else { format!("Final {}", cel("Final")) };
            (juntar(&[cel("Apelido"), cel("Bandeira"), &fim]), v("Limite"))
        }
        Cad::Pix => (juntar(&[cel("Chave"), cel("Banco")]), None),
        Cad::Fornecedores => (juntar(&[cel("Banco")]), None),
        Cad::Lojas => (juntar(&[cel("Categoria das compras")]), v("Total gasto")),
        Cad::Aplicacoes => (juntar(&[cel("Conta de origem")]), v("Saldo")),
        Cad::Fontes if cel("Lembrar no dia").is_empty() => (String::new(), None),
        Cad::Fontes => (format!("Lembrar no dia {}", cel("Lembrar no dia")), None),
        Cad::Motivos => (format!("{} conta(s)", cel("Contas")), None),
        Cad::Assinaturas => (juntar(&[cel("Cobrada em"), cel("Quando")]), v("Valor")),
    }
}

/// O valor da linha de total: as contas encerradas não entram; as assinaturas valem a média do mês.
fn total(c: Cad, cols: &[Col], ls: &[Linha]) -> Centavos {
    let coluna = |t: &str| cols.iter().position(|k| k.titulo == t);
    let encerrada = |l: &Linha| coluna("Encerrada").is_some_and(|i| l.celulas[i].indice == 1);
    if c == Cad::Assinaturas {
        let ano = ls.iter().filter_map(|l| Centavos::ler(&l.celulas[coluna("Por ano")?].texto));
        return Centavos(ano.sum::<Centavos>().0 / 12);
    }
    ls.iter().filter(|l| !encerrada(l)).filter_map(|l| principal(c, cols, l).1).sum()
}

/// Nas outras listas o valor é saldo, limite ou orçamento.
fn e_gasto(c: Cad) -> bool {
    matches!(c, Cad::Lojas | Cad::Assinaturas)
}

fn item(c: Cad, cols: &[Col], l: &Linha) -> ItemCad {
    let cel = |tipo| cols.iter().position(|k| k.tipo == tipo).map(|i| &l.celulas[i]);
    let (cor, icone) = (cel(Tipo::Cor), cel(Tipo::Icone));
    let (info, valor) = principal(c, cols, l);
    let desenho = match (icone, cor) {
        (Some(i), _) if !i.texto.is_empty() => i.texto.clone(),
        (_, Some(k)) if !k.inicial.is_empty() => k.inicial.clone(),
        _ => match c {
            Cad::Pix => "⚡",
            Cad::Fornecedores => "👥",
            Cad::Lojas => "🏪",
            Cad::Assinaturas => "🔄",
            Cad::Motivos => "💸",
            _ => "🏷️",
        }
        .into(),
    };
    // a cor de uma categoria é só o fundo: o desenho vai em branco ou quase preto, o que se ler melhor
    let letra = |k: &CelCad| {
        if k.inicial.is_empty() { cor_num(tinta(crate::tema::hex(&k.texto).unwrap_or(0x64_748b))) } else { k.letra }
    };
    ItemCad {
        id: l.id.as_str().into(),
        nome: l.nome.as_str().into(),
        cor: cor.map_or_default(|k| k.cor),
        letra: cor.map_or_default(letra),
        desenho,
        info: info.into(),
        valor: valor.map_or_default(|v| v.to_string()).into(),
        gasto: e_gasto(c),
    }
}

/// Os campos do item em linhas de dois, para o painel.
fn campos(cols: &[Col], l: &Linha) -> Vec<ParCad> {
    let campo = |(k, cel): (&Col, &CelCad)| {
        let dinheiro = matches!(k.tipo, Tipo::Valor | Tipo::LerValor) && !cel.texto.is_empty();
        CampoCad {
            titulo: k.titulo.into(),
            texto: match cel.texto.as_str() {
                "" => "—".into(),
                t if dinheiro && !t.contains("R$") => format!("R$ {t}").into(),
                _ => cel.texto.clone(),
            },
            dinheiro,
            alerta: cel.alerta,
        }
    };
    let l: Vec<CampoCad> = cols
        .iter()
        .zip(&l.celulas)
        // o nome, a cor e o ícone já estão no alto do painel
        .filter(|(k, _)| k.titulo != "Nome" && !matches!(k.tipo, Tipo::Cor | Tipo::Icone | Tipo::Simbolo))
        .map(campo)
        .collect();
    l.chunks(2).map(|p| ParCad { a: p[0].clone(), b: p.get(1).cloned().unwrap_or_default() }).collect()
}

/// A partir de quantos itens a lista ganha o campo de busca.
const COM_BUSCA: usize = 10;

/// Um grupo da lista, já em ordem alfabética.
struct Secao {
    cad: Cad,
    titulo: &'static str,
    cols: Vec<Col>,
    linhas: Vec<Linha>,
}

fn secoes(c: Cad, e: &AppEstado) -> Vec<Secao> {
    let secao = |(i, (cad, titulo)): (usize, (Cad, &'static str))| {
        let (cols, mut linhas) = (colunas(cad, &e.dados), linhas(cad, e));
        if cad == Cad::Pix {
            // "De quem": 1 = minha
            linhas.retain(|l| (l.celulas[1].indice == 1) == (i == 0));
        }
        linhas.sort_by_cached_key(|l| sem_acento(&l.nome));
        Secao { cad, titulo, cols, linhas }
    };
    c.secoes().into_iter().enumerate().map(secao).collect()
}

#[derive(Default)]
struct Aberta {
    /// A aba.
    cad: Option<Cad>,
    /// O cadastro do item no painel: numa aba com dois, pode ser o outro.
    do_item: Option<Cad>,
    ids: Vec<String>,
    /// O item no painel.
    sel: String,
}

thread_local! {
    static ABERTA: RefCell<Aberta> = RefCell::default();
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (cd, cad) = (ui.global::<Cd>(), Cad::de(e.tela, &e.vis));
    cd.set_ativo(cad.is_some());
    let Some(c) = cad else {
        ABERTA.take();
        return;
    };
    let mut ss = secoes(c, e);
    let ids: Vec<String> = ss.iter().flat_map(|s| &s.linhas).map(|l| l.id.clone()).collect();
    let quantos = ids.len();
    let sel = ABERTA.with_borrow_mut(|t| {
        if t.cad != Some(c) {
            *t = Aberta::default();
            cd.set_busca(SharedString::new());
            preparar(&cd, e, c);
        } else if ids.len() == t.ids.len() + 1
            && let Some(nova) = ids.iter().find(|i| !t.ids.contains(i))
        {
            // acabou de ser cadastrado: já abre no painel
            t.sel.clone_from(nova);
            cd.set_busca(SharedString::new());
        }
        (t.cad, t.ids) = (Some(c), ids);
        t.sel.clone()
    });
    cd.set_tem_busca(quantos >= COM_BUSCA);
    cd.set_vazio(quantos == 0);
    cd.set_total_gasto(e_gasto(c));
    cd.set_total(if c.soma().is_empty() || quantos == 0 {
        SharedString::new()
    } else {
        ss.iter().map(|s| total(s.cad, &s.cols, &s.linhas)).sum::<Centavos>().to_string().into()
    });
    let busca = sem_acento(cd.get_busca().trim());
    if quantos == 0 {
        ss.clear();
    } else if !busca.is_empty() {
        for s in &mut ss {
            let (cad, cols) = (s.cad, &s.cols);
            s.linhas.retain(|l| sem_acento(&format!("{} {}", l.nome, principal(cad, cols, l).0)).contains(&busca));
        }
        ss.retain(|s| !s.linhas.is_empty());
    }
    let grupo = |s: &Secao| GrupoCad {
        titulo: s.titulo.into(),
        itens: modelo(s.linhas.iter().map(|l| item(s.cad, &s.cols, l)).collect()),
    };
    cd.set_grupos(modelo(ss.iter().map(grupo).collect()));
    let mut todas = ss.iter().flat_map(|s| s.linhas.iter().map(move |l| (s.cad, &s.cols, l)));
    let Some((c, cols, l)) = todas.clone().find(|x| x.2.id == sel).or_else(|| todas.next()) else {
        cd.set_aberto(ItemCad::default());
        return;
    };
    ABERTA.with_borrow_mut(|t| {
        t.sel.clone_from(&l.id);
        t.do_item = Some(c);
    });
    cd.set_aberto(item(c, cols, l));
    cd.set_copia(e.dados.pix.iter().find(|p| p.id.0 == l.id).map_or_default(|p| pix::para_copiar(p).into()));
    cd.set_campos(modelo(campos(cols, l)));
    let f = ficha::ficha(c, &e.dados, &Id(l.id.clone()), &l.nome, e.hoje);
    cd.set_numeros(modelo(f.numeros.chunks(2).map(|p| modelo(p.to_vec())).collect()));
    cd.set_ultimos(modelo(f.ultimos));
    let (parte, de, falta, nivel) = f.meta.unwrap_or((-1.0, String::new(), String::new(), 0));
    cd.set_meta(parte);
    cd.set_meta_txt(de.into());
    cd.set_plano(falta.into());
    cd.set_plano_nivel(nivel);
}

/// O que só muda quando se abre outro cadastro.
fn preparar(cd: &Cd, e: &AppEstado, c: Cad) {
    cd.set_icones(modelo(crate::icones::PARA_ESCOLHER.iter().map(|x| (*x).into()).collect()));
    cd.set_simbolos(modelo(SIMBOLOS.iter().map(|x| (*x).into()).collect()));
    cd.set_cores(modelo(
        entradas::cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect(),
    ));
    let (g, a) = crate::registro::lugar(e.tela, &e.vis);
    cd.set_titulo(crate::registro::MENU[g].2[a].rotulo.into());
    cd.set_novo_titulo(crate::registro::cadastro(e.tela, &e.vis).unwrap_or_default().0.into());
    cd.set_dica(c.dica().into());
    cd.set_total_rot(c.soma().into());
    cd.set_com_ultimos(ficha::tem_lancamentos(c));
    cd.set_ver_tudo_pode(!matches!(c, Cad::Pix | Cad::Motivos));
    cd.set_aplicacao(c == Cad::Aplicacoes);
    cd.set_padrao(c == Cad::Motivos);
}

/// "➕ Nova categoria", fonte ou motivo: só o nome; o resto se preenche na linha.
fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let cd = ui.global::<Cd>();
    let (nome, id) = (cd.get_novo(), crate::acesso::novo_id());
    let r = match Cad::de(e.tela, &e.vis) {
        Some(Cad::Categorias) => categorias::adicionar(&mut e.dados, &nome, id),
        Some(Cad::Fontes) => entradas::adicionar(&mut e.dados, &nome, id),
        Some(Cad::Motivos) => motivos::adicionar(&mut e.dados, &nome).map_err(Into::into),
        _ => return,
    };
    match r {
        Ok(()) => {
            cd.set_novo(SharedString::new());
            servicos::fechar_form(ui);
            servicos::avisar(ui, &format!("✅ {} adicionado aos cadastros", nome.trim()));
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// O cadastro e o item que estão no painel.
fn aberto() -> Option<(Cad, Id)> {
    ABERTA.with_borrow(|t| Some((t.do_item?, Id(t.sel.clone())))).filter(|x| !x.1.0.is_empty())
}

/// O lápis: a janela com os campos do item.
fn ao_editar(ui: &Principal, e: &mut AppEstado) {
    let Some((c, id)) = aberto() else { return };
    if c == Cad::Assinaturas {
        return assinaturas::editar(ui, e, &id);
    }
    let Some(l) = linhas(c, e).into_iter().find(|l| l.id == id.0) else { return };
    let cd = ui.global::<Cd>();
    cd.set_colunas(modelo(
        colunas(c, &e.dados)
            .iter()
            .map(|c| ColCad {
                titulo: c.titulo.into(),
                tipo: c.tipo as i32,
                opcoes: opcoes(c.opcoes.iter().map(SharedString::from).collect()),
            })
            .collect(),
    ));
    // dois campos por linha; a cor e os desenhos ficam embaixo, na largura toda
    let cols = colunas(c, &e.dados);
    let campos: Vec<i32> = (0..)
        .zip(&cols)
        .filter(|(_, k)| matches!(k.tipo, Tipo::Texto | Tipo::Data | Tipo::Mes | Tipo::Lista | Tipo::Valor))
        .map(|(i, _)| i)
        .collect();
    cd.set_pares(modelo(campos.chunks(2).map(|p| modelo(p.to_vec())).collect()));
    let lugar = |t| (0..).zip(&cols).find(|x| x.1.tipo == t).map_or(-1, |x| x.0);
    cd.set_n_cor(lugar(Tipo::Cor));
    cd.set_n_icone(lugar(Tipo::Icone));
    cd.set_n_simbolo(lugar(Tipo::Simbolo));
    cd.set_ed(modelo(l.celulas));
    ui.global::<Form>().set_aberto("cadastro".into());
}

/// Salvar da janela: tudo ou nada. `sim`: a pessoa já confirmou a mudança do fechamento do cartão.
fn salvar(ui: &Principal, est: &Estado, sim: bool) {
    let mut e = est.borrow_mut();
    let Some((c, id)) = aberto() else { return };
    let (cols, hoje) = (colunas(c, &e.dados), e.hoje);
    let Some(antes) = linhas(c, &e).into_iter().find(|l| l.id == id.0) else { return };
    let l = mudancas(&cols, &antes.celulas, &ui.global::<Cd>().get_ed().iter().collect::<Vec<_>>());
    let mexe = |m: &Mudanca| m.0 == "Fecha no dia" && cartoes::mexe_em_fatura_paga(&e.dados, &id, &m.1);
    if !sim && c == Cad::Cartoes && l.iter().any(mexe) {
        drop(e);
        let (fraca, est) = (ui.as_weak(), est.clone());
        let pergunta = "Este cartão já tem fatura paga, e o novo dia de fechamento passa compras de uma fatura para outra. Os valores das faturas em aberto vão mudar. Mudar mesmo assim?";
        return servicos::confirmar(ui, pergunta, move || {
            if let Some(ui) = fraca.upgrade() {
                salvar(&ui, &est, true);
            }
        });
    }
    match aplicar(c, &mut e.dados, &id, &l, hoje) {
        Ok(mudou) => {
            servicos::fechar_form(ui);
            if mudou {
                if c == Cad::Cartoes {
                    fc_core::regras::cartao::sincronizar_faturas(&mut e.dados, &mut crate::acesso::novo_id);
                }
                gravar(ui, &mut e);
                servicos::avisar(ui, "✅ Salvo");
            }
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

/// "Ver tudo": a tela dos lançamentos, já com o que é deste item.
fn ver_tudo(ui: &Principal) {
    let Some((c, id)) = aberto() else { return };
    let nome = ui.global::<Cd>().get_aberto().nome;
    let ir = |tela: &str| ui.invoke_ir_para(tela.into(), "con".into());
    match c {
        Cad::Bancos => super::extratos::abrir(ui, id.as_str()),
        Cad::Cartoes => ir("cartoes"),
        Cad::Aplicacoes => ir("aplic"),
        Cad::Categorias => {
            contas::filtrar(ui, "", contas::Escolha::Um(id));
            ir("contas");
        }
        _ => {
            contas::filtrar(ui, &nome, contas::Escolha::Todos);
            ir("contas");
        }
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cd = ui.global::<Cd>();
    cd.on_adicionar(com(ui, estado, ao_adicionar));
    cd.on_editar(com(ui, estado, ao_editar));
    cd.on_filtrar(com(ui, estado, |ui, e| mostrar(ui, e)));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_escolher(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        ABERTA.with_borrow_mut(|t| t.sel = id.into());
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_salvar(move || {
        if let Some(ui) = fraca.upgrade() {
            salvar(&ui, &est, false);
        }
    });
    let fraca = ui.as_weak();
    cd.on_ver_tudo(move || {
        if let Some(ui) = fraca.upgrade() {
            ver_tudo(&ui);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_mover(move |guardar| {
        let Some(ui) = fraca.upgrade() else { return };
        let e = est.borrow();
        let Some((Cad::Aplicacoes, id)) = aberto() else { return };
        let conta = e.dados.aplic.iter().find(|a| a.id == id).and_then(|a| a.banco_id.as_ref());
        let (de, para) = if guardar { (conta, Some(&id)) } else { (Some(&id), conta) };
        super::transferir::abrir(&ui, de, para, &e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_excluir(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let Some((c, id)) = aberto() else { return };
        let id: SharedString = id.0.into();
        match c {
            Cad::Categorias => categorias::ao_excluir(&ui, &est, &id),
            Cad::Fontes => entradas::ao_excluir(&ui, &est, &id),
            Cad::Motivos => motivos::ao_excluir(&ui, &est, &id),
            Cad::Bancos => ui.global::<Bc>().invoke_excluir(id),
            Cad::Fornecedores => ui.global::<Bc>().invoke_excluir_fav(id),
            Cad::Cartoes => ui.global::<Cc>().invoke_excluir_cartao(id),
            Cad::Pix => ui.global::<Px>().invoke_excluir(id),
            Cad::Lojas => ui.global::<Lj>().invoke_excluir(id),
            Cad::Aplicacoes => ui.global::<Ap>().invoke_excluir(id),
            Cad::Assinaturas => ui.global::<Cx>().invoke_excluir_assinatura(id),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_voltar_padrao(move || {
        if let Some(ui) = fraca.upgrade() {
            motivos::voltar_padrao(&ui, &est);
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    const TODOS: [Cad; 10] = [
        Cad::Categorias,
        Cad::Bancos,
        Cad::Cartoes,
        Cad::Pix,
        Cad::Fornecedores,
        Cad::Lojas,
        Cad::Aplicacoes,
        Cad::Fontes,
        Cad::Motivos,
        Cad::Assinaturas,
    ];

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 23).unwrap()
    }

    #[allow(clippy::many_single_char_names, reason = "um exemplo de cada cadastro")]
    fn dados() -> Dados {
        let mut d = crate::acesso::dados_novos();
        let id = |t: &str| Id(t.into());
        let b = bancos::NovoBanco {
            nome: "Nubank".into(),
            tipo: "Corrente".into(),
            dia: "01/12/2026".into(),
            ..Default::default()
        };
        bancos::adicionar(&mut d, &b, id("b")).unwrap();
        let f = bancos::NovoFav { nome: "Pintor".into(), tipo: "Corrente".into(), ..Default::default() };
        bancos::adicionar_fav(&mut d, &f, id("f")).unwrap();
        let k =
            cartoes::NovoCartao { nome: "Roxo".into(), fecha: "5".into(), vence: "12".into(), ..Default::default() };
        cartoes::adicionar_cartao(&mut d, &k, id("k")).unwrap();
        pix::adicionar(&mut d, "Eu", "CPF", "12345678909", "", true, id("p")).unwrap();
        lojas::adicionar(&mut d, "Mercado", "", None, id("l")).unwrap();
        for (i, tipo) in ["Caixinha", "CDB"].into_iter().enumerate() {
            let a = aplic::NovaAplic { nome: tipo.into(), tipo: tipo.into(), ..Default::default() };
            aplic::adicionar(&mut d, &a, hoje(), id(&format!("a{i}"))).unwrap();
        }
        let s = fc_core::regras::compras::Cadastrada {
            id: "s".into(),
            nome: "Música".into(),
            valor: Centavos(2_400),
            meses: 1,
            desde: hoje(),
            ..Default::default()
        };
        fc_core::regras::compras::guardar_cadastradas(&mut d, &[s]);
        d
    }

    #[test]
    fn todo_item_do_menu_cadastros_tem_tabela() {
        for i in crate::registro::MENU.iter().find(|g| g.0 == crate::registro::CADASTROS).unwrap().2 {
            assert!(Cad::de(i.tela, i.vis).is_some(), "{} {}", i.tela, i.vis);
        }
        assert_eq!(Cad::de("bancos", "con"), None);
    }

    #[test]
    fn linha_tem_uma_celula_por_coluna_e_campo_aceita_o_que_mostra() {
        let mut e = AppEstado::novo(dados(), hoje());
        for c in TODOS {
            let cols = colunas(c, &e.dados);
            let ls = linhas(c, &e);
            assert!(!ls.is_empty(), "{c:?} sem linha");
            for l in ls {
                assert_eq!(l.celulas.len(), cols.len(), "{c:?}");
                for (k, cel) in cols.iter().zip(&l.celulas) {
                    if matches!(k.tipo, Tipo::Ler | Tipo::LerValor) {
                        continue;
                    }
                    if k.tipo == Tipo::Lista {
                        let i = usize::try_from(cel.indice).unwrap_or_else(|_| panic!("{c:?} {} sem opção", k.titulo));
                        assert!(i < k.opcoes.len());
                    }
                    // gravar o que já está na tela não muda nada
                    let i = usize::try_from(cel.indice).unwrap_or(0);
                    let r = mudar(c, &mut e.dados, &Id(l.id.clone()), k.titulo, &cel.texto, i, hoje());
                    assert_eq!(r, Ok(false), "{c:?} {}", k.titulo);
                }
            }
        }
    }

    #[test]
    fn janela_guarda_tudo_ou_nada() {
        let mut d = dados();
        let e = AppEstado::novo(d.clone(), hoje());
        let editar = |c: Cad, id: &str, novos: &[(&str, &str, i32)]| {
            let cols = colunas(c, &e.dados);
            let antes = linhas(c, &e).into_iter().find(|l| l.id == id).unwrap().celulas;
            let mut depois = antes.clone();
            for (campo, t, i) in novos {
                let n = cols.iter().position(|k| k.titulo == *campo).unwrap();
                (depois[n].texto, depois[n].indice) = ((*t).into(), *i);
            }
            mudancas(&cols, &antes, &depois)
        };
        assert_eq!(editar(Cad::Pix, "p", &[]), []);
        // o e-mail não serve para o tipo antigo: a chave vai primeiro
        let l = editar(Cad::Pix, "p", &[("Tipo", "", 3), ("Chave", "eu@casa.com", -1)]);
        assert_eq!(aplicar(Cad::Pix, &mut d, &Id("p".into()), &l, hoje()), Ok(true));
        assert_eq!(d.pix[0].tipo.as_deref(), Some("E-mail"));

        let l = editar(Cad::Cartoes, "k", &[("Nome", "Azul", -1), ("Vence no dia", "32", -1)]);
        let erro = aplicar(Cad::Cartoes, &mut d, &Id("k".into()), &l, hoje()).unwrap_err();
        assert!(erro.starts_with("Vence no dia: "), "{erro}");
        assert_eq!(d.cartoes[0].nome, "Roxo", "com um erro, nada muda");
    }

    #[test]
    fn lista_soma_e_painel() {
        let mut d = dados();
        d.bancos[0].saldo_inicial = Centavos(10_000);
        let mut outro = d.bancos[0].clone();
        (outro.id, outro.encerrado) = (Id("b2".into()), Some(true));
        d.bancos.push(outro);
        let e = AppEstado::novo(d, hoje());
        let soma = |c| total(c, &colunas(c, &e.dados), &linhas(c, &e));
        assert_eq!(soma(Cad::Bancos), Centavos(10_000), "a encerrada não soma");
        assert_eq!(soma(Cad::Assinaturas), Centavos(2_400));
        let (cols, l) = (colunas(Cad::Bancos, &e.dados), linhas(Cad::Bancos, &e));
        assert_eq!(principal(Cad::Bancos, &cols, &l[1]).0, "Corrente · Encerrada");
        let pares = campos(&cols, &l[0]);
        assert_eq!((pares[0].a.titulo.as_str(), pares[0].b.texto.as_str()), ("Tipo", "—"));
    }

    #[test]
    fn aba_com_dois_grupos() {
        let mut d = dados();
        pix::adicionar(&mut d, "Diarista", "Telefone", "(51) 98765-4321", "Caixa", false, Id("t".into())).unwrap();
        let e = AppEstado::novo(d, hoje());
        let ver = |c| -> Vec<(&str, Cad, Vec<String>)> {
            secoes(c, &e)
                .iter()
                .map(|s| (s.titulo, s.cad, s.linhas.iter().map(|l| principal(s.cad, &s.cols, l).0).collect()))
                .collect()
        };
        let texto = |t: &str| vec![t.to_owned()];
        assert_eq!(
            ver(Cad::Pix),
            [
                ("Minhas chaves", Cad::Pix, texto("123.456.789-09")),
                ("Chaves de terceiros", Cad::Pix, texto("(51) 98765-4321 · Caixa"))
            ]
        );
        let l = ver(Cad::Lojas);
        assert_eq!((l[0].1, l[1].1, l[1].2.len()), (Cad::Lojas, Cad::Fornecedores, 1));
        assert_eq!(ver(Cad::Bancos).len(), 1);
    }

    #[test]
    fn cartao_com_fatura_paga_pede_confirmacao_e_faturas_acompanham() {
        let mut d = dados();
        let k = Id("k".into());
        let compra = cartoes::NovaCompra {
            cartao_id: Some(k.clone()),
            desc: "Tênis".into(),
            valor: "100,00".into(),
            data: "10/12/2026".into(),
            parcelas: "2".into(),
            ..Default::default()
        };
        let compra = cartoes::ler_compra(&d, &compra, None, crate::acesso::novo_id()).unwrap();
        cartoes::guardar_compra(&mut d, compra, crate::acesso::novo_id);
        assert!(!cartoes::mexe_em_fatura_paga(&d, &k, "20"), "nenhuma fatura paga");
        d.contas[0].paga = true;
        assert!(cartoes::mexe_em_fatura_paga(&d, &k, "20"), "a compra do dia 10 muda de fatura");
        assert!(!cartoes::mexe_em_fatura_paga(&d, &k, "6"), "continua na mesma fatura");
        assert_eq!(mudar(Cad::Cartoes, &mut d, &k, "Paga pela conta", "", 1, hoje()), Ok(true));
        let bancos: Vec<_> = d.contas.iter().map(|f| f.banco_id.as_ref().map(Id::as_str)).collect();
        assert_eq!(bancos, [None, Some("b")], "só a fatura em aberto acompanha");
    }

    #[test]
    fn edita_e_recusa() {
        let mut d = dados();
        let mut m = |c, id: &str, campo, t: &str, i| mudar(c, &mut d, &Id(id.into()), campo, t, i, hoje());
        assert_eq!(m(Cad::Bancos, "b", "Nome", "Inter", 0), Ok(true));
        assert_eq!(m(Cad::Bancos, "b", "Tipo", "", 2), Ok(true));
        assert!(m(Cad::Bancos, "b", "Nome", " ", 0).is_err());
        assert!(m(Cad::Bancos, "b", "No dia", "31/02/2026", 0).is_err());
        assert!(m(Cad::Fornecedores, "f", "CPF ou CNPJ", "123", 0).is_err());
        assert_eq!(m(Cad::Fornecedores, "f", "CPF ou CNPJ", "123.456.789-09", 0), Ok(true));
        assert_eq!(m(Cad::Cartoes, "k", "Bandeira", "", 1), Ok(true));
        assert!(m(Cad::Cartoes, "k", "Vence no dia", "32", 0).is_err());
        assert!(m(Cad::Cartoes, "k", "Limite", "abc", 0).is_err());
        assert_eq!(m(Cad::Aplicacoes, "a0", "Meta", "1.500,00", 0), Ok(true));
        assert_eq!(m(Cad::Aplicacoes, "a0", "Conta de origem", "", 1), Ok(true));
        assert_eq!(m(Cad::Aplicacoes, "a0", "Abertura", "01/10/2026", 0), Ok(true));
        assert_eq!(m(Cad::Aplicacoes, "a0", "Saldo", "50,00", 0), Ok(true));
        assert_eq!(m(Cad::Aplicacoes, "a1", "Ícone", "🚗", 0), Ok(true));
        assert_eq!(m(Cad::Aplicacoes, "a1", "Tipo", "", 1), Ok(true), "CDB vira cofrinho");
        assert_eq!(m(Cad::Pix, "p", "Chave", "eu@casa.com", 0), Ok(true), "o tipo acompanha a chave");
        assert_eq!(d.pix[0].tipo.as_deref(), Some("E-mail"));
        assert_eq!((d.bancos[0].nome.as_str(), d.bancos[0].tipo.as_deref()), ("Inter", Some("Poupança")));
        assert_eq!(d.favs[0].doc.as_deref(), Some("12345678909"));
        assert_eq!((aplic::saldo(&d.aplic[0]), d.aplic[1].tipo.as_deref()), (Centavos(5_000), Some("Caixinha")));
        assert_eq!((d.aplic[0].meta, d.aplic[0].banco_id.as_ref()), (Some(Centavos(150_000)), Some(&Id("b".into()))));
        assert_eq!(cartoes::bandeira(&d.cartoes[0]), Some(0));
        let (um, dois) = (d.cats[0].id.0.clone(), d.cats[1].id.0.clone());
        let mut m = |c, id: &str, campo, t: &str, i| mudar(c, &mut d, &Id(id.into()), campo, t, i, hoje());
        assert_eq!(m(Cad::Categorias, &dois, "Fica dentro de", "", 1), Ok(true));
        assert!(m(Cad::Categorias, &um, "Fica dentro de", "", 1).is_err(), "dentro dela mesma");
        assert_eq!(m(Cad::Categorias, &um, "Banco padrão", "", 1), Ok(true));
        assert_eq!(m(Cad::Bancos, "b", "Símbolo", "⭐", 0), Ok(true));
        assert_eq!(m(Cad::Bancos, "b", "Encerrada", "", 1), Ok(true));
        assert_eq!(d.cats[1].pai_id.as_ref().map(Id::as_str), Some(um.as_str()));
        assert_eq!(categorias::banco_padrao(&d, &Id(um)), Some(Id("b".into())));
        assert_eq!(d.bancos[0].encerrado, Some(true));
    }
}
