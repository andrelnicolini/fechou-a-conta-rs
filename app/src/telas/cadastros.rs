//! Cadastros: uma tabela só para categorias, bancos, cartões, chaves PIX, fornecedores, lojas, aplicações,
//! fontes de entrada e motivos. Cada campo se edita na própria linha. As regras de cada coleção (criar, excluir, o que
//! é válido) ficam no módulo da tela dela; aqui ficam as colunas, a leitura do que foi digitado e o desenho.

use std::cell::RefCell;
use std::rc::Rc;

use chrono::NaiveDate;
use fc_core::data::data_br;
use fc_core::dinheiro::Centavos;
use fc_core::entidades::Dados;
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::cartao::limite_usado;
use slint::{ComponentHandle, Model, SharedString, VecModel};

use super::comum::{BANDEIRAS, com, cor_hex, gravar, modelo, nome_banco, opcoes, rotulo_cat, selo_banco};
use super::{aplic, bancos, cartoes, categorias, entradas, lojas, motivos, pix};
use crate::estado::{AppEstado, Estado};
use crate::{Amostra, Ap, Bc, Cc, Cd, CelCad, ColCad, LinhaCad, Lj, Principal, Px, servicos};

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
}

impl Cad {
    /// O cadastro que esta tela e vista mostram, se for um.
    #[must_use]
    pub fn de(tela: &str, vis: &str) -> Option<Self> {
        Some(match (tela, vis) {
            ("categorias", _) => Self::Categorias,
            ("bancos", "cad") => Self::Bancos,
            ("bancos", "fornecedores-cad") => Self::Fornecedores,
            ("cartoes", "cad") => Self::Cartoes,
            ("pix", "cad") => Self::Pix,
            ("lojas", "cad") => Self::Lojas,
            ("aplic", "cad") => Self::Aplicacoes,
            ("entradas", _) => Self::Fontes,
            ("motivos", _) => Self::Motivos,
            _ => return None,
        })
    }

    fn dica(self) -> &'static str {
        match self {
            Self::Categorias => {
                "Clique no ícone para escolher outro. Com orçamento, o Dashboard mostra quanto já foi gasto e avisa a partir de 80%."
            }
            Self::Bancos => {
                "O saldo atual parte do último saldo digitado (o inicial ou o de Saldos do mês) e soma o que entrou e saiu depois. Os saldos ficam em Meus Bancos › Contas."
            }
            Self::Cartoes => {
                "Ao mudar os dias ou o nome, as faturas ainda não pagas acompanham. As compras ficam em Meus Bancos › Cartões."
            }
            Self::Pix => "Cadastro só para controle: o app não faz pagamentos.",
            Self::Fornecedores => "Quem você paga (pintor, diarista, aluguel…), com o banco à mão na hora de pagar.",
            Self::Lojas => {
                "As notas fiscais reconhecem a loja pelo CNPJ e já entram com esta categoria. Lojas novas das notas aparecem aqui sozinhas."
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
}

#[derive(Clone, Debug, PartialEq)]
struct Col {
    titulo: &'static str,
    tipo: Tipo,
    /// Quanto da sobra a coluna leva.
    peso: f32,
    /// Largura mínima, em tamanhos da letra.
    min: f32,
    opcoes: Vec<String>,
}

fn col(titulo: &'static str, tipo: Tipo, peso: f32, min: f32) -> Col {
    Col { titulo, tipo, peso, min, opcoes: Vec::new() }
}

fn lista(titulo: &'static str, peso: f32, min: f32, opcoes: Vec<String>) -> Col {
    Col { titulo, tipo: Tipo::Lista, peso, min, opcoes }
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

fn colunas(c: Cad, d: &Dados) -> Vec<Col> {
    use Tipo::{Cor, Data, Icone, Ler, LerValor, Mes, Texto, Valor};
    let nome = || col("Nome", Texto, 2.4, 10.0);
    let conta = |t| lista(t, 1.4, 9.0, contas_do_app(d));
    match c {
        Cad::Categorias => vec![
            col("Cor", Cor, 0.0, 3.2),
            col("Ícone", Icone, 0.0, 4.0),
            nome(),
            col("Orçamento por mês", Valor, 1.0, 8.0),
            col("Contas", Ler, 0.4, 4.5),
            col("Gasto no mês", LerValor, 2.0, 10.0),
        ],
        Cad::Bancos => vec![
            col("Cor", Cor, 0.0, 3.2),
            nome(),
            lista("Tipo", 1.0, 8.5, textos(&bancos::TIPOS)),
            col("Agência", Texto, 0.7, 6.0),
            col("Conta", Texto, 1.0, 7.0),
            col("Saldo inicial", Valor, 1.0, 8.0),
            col("No dia", Data, 0.8, 7.5),
        ],
        Cad::Cartoes => vec![
            col("Cor", Cor, 0.0, 3.2),
            nome(),
            col("Apelido", Texto, 1.2, 6.0),
            col("Final", Texto, 0.3, 4.0),
            lista("Bandeira", 1.2, 9.0, com_nenhum(BANDEIRAS.iter().map(|b| b.1.to_owned()))),
            conta("Paga pela conta"),
            col("Fecha no dia", Texto, 0.6, 4.2),
            col("Vence no dia", Texto, 0.6, 4.2),
            col("Limite", Valor, 1.0, 7.0),
            col("Usado agora", LerValor, 1.0, 7.0),
        ],
        Cad::Pix => vec![
            nome(),
            lista("De quem", 0.9, 8.5, textos(&["De terceiros", "Minha"])),
            lista("Tipo", 0.8, 7.5, textos(&pix::TIPOS)),
            col("Chave", Texto, 3.0, 12.0),
            col("Banco", Texto, 1.2, 7.0),
        ],
        Cad::Fornecedores => vec![
            nome(),
            col("CPF ou CNPJ", Texto, 1.4, 11.0),
            col("Banco", Texto, 1.2, 7.0),
            lista("Tipo", 1.0, 8.5, textos(&bancos::TIPOS)),
            col("Agência", Texto, 0.7, 6.0),
            col("Conta", Texto, 1.0, 7.0),
        ],
        Cad::Lojas => vec![
            nome(),
            col("CNPJ", Texto, 1.4, 11.0),
            lista(
                "Categoria das compras",
                1.6,
                10.0,
                com_nenhum(super::contas::cats_em_ordem(d).into_iter().map(|c| c.1)),
            ),
            col("Compras", Ler, 0.4, 5.5),
            col("Total gasto", LerValor, 1.0, 8.0),
        ],
        Cad::Aplicacoes => vec![
            col("Ícone", Icone, 0.0, 4.0),
            nome(),
            lista("Tipo", 1.2, 9.0, textos(&aplic::TIPOS.map(aplic::rotulo))),
            conta("Conta de origem"),
            col("Abertura", Data, 0.8, 7.0),
            col("Meta", Valor, 1.0, 6.8),
            col("Alcançar até", Mes, 0.8, 7.0),
            col("Saldo", Valor, 1.0, 6.8),
        ],
        Cad::Fontes => vec![
            col("Cor", Cor, 0.0, 3.2),
            col("Ícone", Icone, 0.0, 4.0),
            nome(),
            col("Lembrar no dia", Texto, 0.8, 5.5),
            col("Entradas", Ler, 0.5, 5.5),
        ],
        Cad::Motivos => vec![nome(), col("Contas", Ler, 0.4, 5.0)],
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
                linha(
                    &k.id,
                    &k.nome,
                    vec![
                        cor_cel(k.cor.as_deref()),
                        o(&k.icone),
                        txt(&k.nome),
                        valor(k.limite),
                        txt(n.to_string()),
                        CelCad { alerta: nivel, ..txt(gasto) },
                    ],
                )
            })
            .collect(),
        Cad::Bancos => d
            .bancos
            .iter()
            .map(|b| {
                linha(
                    &b.id,
                    &b.nome,
                    vec![
                        selo_cel(selo_banco(b), b.cor.as_deref().unwrap_or("")),
                        txt(&b.nome),
                        entre(&bancos::TIPOS, b.tipo.as_deref()),
                        o(&b.agencia),
                        o(&b.conta),
                        valor(Some(b.saldo_inicial)),
                        txt(b.data_saldo.map_or_default(data_br)),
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
                        selo_cel(cartoes::selo_cartao(d, k), k.cor.as_deref().unwrap_or("")),
                        txt(&k.nome),
                        txt(cartoes::campo(k, "apelido")),
                        txt(cartoes::campo(k, "final4")),
                        opcao(Some(b.map_or(0, |i| i + 1)), b.map_or("—", |i| BANDEIRAS[i].1)),
                        banco_cel(d, k.banco_id.as_ref()),
                        txt(k.fecha.to_string()),
                        txt(k.vence.to_string()),
                        valor(k.limite),
                        valor(Some(limite_usado(d, k))),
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
                        entre(&pix::TIPOS, p.tipo.as_deref()),
                        txt(&p.chave),
                        o(&p.banco),
                    ],
                )
            })
            .collect(),
        Cad::Fornecedores => {
            let mut l: Vec<_> = d.favs.iter().collect();
            l.sort_by_key(|f| f.nome.to_lowercase());
            l.into_iter()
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
                .collect()
        }
        Cad::Lojas => {
            let ids = lojas::cats(d);
            let mut l: Vec<_> = d.lojas.iter().collect();
            l.sort_by_key(|l| l.nome.to_lowercase());
            l.into_iter()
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
                            txt(total.to_string()),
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
                    txt(aplic::icone(a)),
                    txt(&a.nome),
                    entre(&aplic::TIPOS.map(aplic::rotulo), a.tipo.as_deref().map(aplic::rotulo)),
                    banco_cel(d, a.banco_id.as_ref()),
                    txt(a.abertura().map_or_default(data_br)),
                    valor(a.meta),
                    txt(a.prazo.map_or_default(|p| format!("{:02}/{}", p.mes, p.ano))),
                    valor(Some(aplic::saldo(a))),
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
                        cor_cel(p.cor.as_deref()),
                        o(&p.icone),
                        txt(&p.nome),
                        txt(p.lembrete.map_or_default(|x| x.to_string())),
                        txt(n.to_string()),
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
            if campo == "Nome"
                && d.cats.iter().any(|k| {
                    k.id != *id
                        && fc_core::regras::categorizacao::sem_acento(&k.nome)
                            == fc_core::regras::categorizacao::sem_acento(t)
                })
            {
                return Err("Já existe uma categoria com esse nome.".into());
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
    }
}

#[derive(Default)]
struct Tabela {
    cad: Option<Cad>,
    colunas: Vec<Col>,
    ids: Vec<String>,
    linhas: Rc<VecModel<LinhaCad>>,
}

thread_local! {
    /// A tabela na tela: enquanto as linhas são as mesmas, só as células mudam, e o cursor fica no campo em que está.
    static TABELA: RefCell<Tabela> = RefCell::default();
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (cd, cad) = (ui.global::<Cd>(), Cad::de(e.tela, &e.vis));
    cd.set_ativo(cad.is_some());
    let Some(c) = cad else {
        TABELA.with_borrow_mut(|t| t.cad = None);
        return;
    };
    let (cols, mut novas) = (colunas(c, &e.dados), linhas(c, e));
    // renomear não troca a linha de lugar enquanto a tela está aberta: a ordem se refaz ao voltar
    TABELA.with_borrow(|t| {
        let pos = |l: &Linha| t.ids.iter().position(|i| *i == l.id);
        if t.cad == Some(c) && t.ids.len() == novas.len() && novas.iter().all(|l| pos(l).is_some()) {
            novas.sort_by_key(pos);
        }
    });
    let ids: Vec<String> = novas.iter().map(|l| l.id.clone()).collect();
    TABELA.with_borrow_mut(|t| {
        if t.colunas != cols {
            cd.set_colunas(modelo(
                cols.iter()
                    .map(|c| ColCad {
                        titulo: c.titulo.into(),
                        tipo: c.tipo as i32,
                        peso: c.peso,
                        min: c.min,
                        opcoes: opcoes(c.opcoes.iter().map(SharedString::from).collect()),
                        largo: c.opcoes.join("\n").into(),
                    })
                    .collect(),
            ));
        }
        if t.cad == Some(c) && t.ids == ids {
            for (i, l) in novas.into_iter().enumerate() {
                let Some(mut velha) = t.linhas.row_data(i) else { continue };
                for (j, cel) in l.celulas.into_iter().enumerate() {
                    if velha.celulas.row_data(j).as_ref() != Some(&cel) {
                        velha.celulas.set_row_data(j, cel);
                    }
                }
                if velha.nome != l.nome.as_str() {
                    velha.nome = l.nome.into();
                    t.linhas.set_row_data(i, velha);
                }
            }
        } else {
            let l = |l: Linha| LinhaCad { id: l.id.into(), nome: l.nome.into(), celulas: modelo(l.celulas) };
            t.linhas = Rc::new(VecModel::from(novas.into_iter().map(l).collect::<Vec<_>>()));
            cd.set_linhas(t.linhas.clone().into());
        }
        if t.cad != Some(c) {
            cd.set_cor_aberta(SharedString::new());
            cd.set_icone_aberto(SharedString::new());
            cd.set_icones(modelo(crate::icones::PARA_ESCOLHER.iter().map(|x| (*x).into()).collect()));
            cd.set_cores(modelo(
                entradas::cores().into_iter().map(|h| Amostra { hex: h.into(), cor: cor_hex(Some(h)) }).collect(),
            ));
            cd.set_simbolos(modelo(if matches!(c, Cad::Bancos | Cad::Cartoes) {
                super::comum::SIMBOLOS.iter().map(|x| (*x).into()).collect()
            } else {
                Vec::new()
            }));
            cd.set_novo_titulo(crate::registro::cadastro(e.tela, &e.vis).unwrap_or_default().0.into());
            cd.set_dica(c.dica().into());
            cd.set_copiar(if c == Cad::Pix { 3 } else { -1 });
            cd.set_padrao(c == Cad::Motivos);
        }
        (t.cad, t.colunas, t.ids) = (Some(c), cols, ids);
    });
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

/// Antes de sair da tela: grava o que foi digitado e ainda está no campo.
pub fn terminar(ui: &Principal) {
    let cd = ui.global::<Cd>();
    let id = cd.get_pend_id();
    if !id.is_empty() {
        cd.set_pend_id(SharedString::new());
        cd.invoke_mudar(id, cd.get_pend_coluna(), cd.get_pend_texto(), 0);
    }
}

/// Guarda a mudança já feita nos dados e avisa.
fn salvo(ui: &Principal, e: &mut AppEstado, c: Cad, campo: &str) {
    if c == Cad::Cartoes {
        fc_core::regras::cartao::sincronizar_faturas(&mut e.dados, &mut crate::acesso::novo_id);
    }
    servicos::avisar(ui, &format!("✅ {campo}: salvo"));
    gravar(ui, e);
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cd = ui.global::<Cd>();
    cd.on_adicionar(com(ui, estado, ao_adicionar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_mudar(move |id, coluna, texto, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(c) = Cad::de(e.tela, &e.vis) else { return };
        let Some(campo) = usize::try_from(coluna).ok().and_then(|n| colunas(c, &e.dados).get(n).map(|c| c.titulo))
        else {
            return;
        };
        let (hoje, i, id) = (e.hoje, usize::try_from(i).unwrap_or(0), Id(id.to_string()));
        // colado de outro lugar pode vir com quebra de linha
        let texto = texto.replace(['\r', '\n'], " ");
        if c == Cad::Cartoes && campo == "Fecha no dia" && cartoes::mexe_em_fatura_paga(&e.dados, &id, &texto) {
            drop(e);
            let (fraca, est) = (ui.as_weak(), est.clone());
            let pergunta = "Este cartão já tem fatura paga, e o novo dia de fechamento passa compras de uma fatura para outra. Os valores das faturas em aberto vão mudar. Mudar mesmo assim?";
            servicos::confirmar(&ui, pergunta, move || {
                let Some(ui) = fraca.upgrade() else { return };
                let mut e = est.borrow_mut();
                if mudar(c, &mut e.dados, &id, campo, &texto, i, hoje) == Ok(true) {
                    salvo(&ui, &mut e, c, campo);
                }
            });
            return;
        }
        match mudar(c, &mut e.dados, &id, campo, &texto, i, hoje) {
            Ok(true) => salvo(&ui, &mut e, c, campo),
            Ok(false) => {}
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ {erro}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_simbolo(move |id, s| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let c = Cad::de(e.tela, &e.vis);
        let d = &mut e.dados;
        let extras = match c {
            Some(Cad::Bancos) => d.bancos.iter_mut().find(|b| b.id.as_str() == id.as_str()).map(|b| &mut b.extras),
            Some(Cad::Cartoes) => d.cartoes.iter_mut().find(|k| k.id.as_str() == id.as_str()).map(|k| &mut k.extras),
            _ => None,
        };
        if let (Some(c), Some(x)) = (c, extras) {
            x.insert("simbolo".into(), s.as_str().into());
            salvo(&ui, &mut e, c, "Símbolo");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cd.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let c = {
            let e = est.borrow();
            Cad::de(e.tela, &e.vis)
        };
        // o texto que esperava no campo era da linha excluída: nos motivos, a posição passa a ser de outro
        ui.global::<Cd>().set_pend_id(SharedString::new());
        match c {
            Some(Cad::Categorias) => categorias::ao_excluir(&ui, &est, &id),
            Some(Cad::Fontes) => entradas::ao_excluir(&ui, &est, &id),
            Some(Cad::Motivos) => motivos::ao_excluir(&ui, &est, &id),
            Some(Cad::Bancos) => ui.global::<Bc>().invoke_excluir(id),
            Some(Cad::Fornecedores) => ui.global::<Bc>().invoke_excluir_fav(id),
            Some(Cad::Cartoes) => ui.global::<Cc>().invoke_excluir_cartao(id),
            Some(Cad::Pix) => ui.global::<Px>().invoke_excluir(id),
            Some(Cad::Lojas) => ui.global::<Lj>().invoke_excluir(id),
            Some(Cad::Aplicacoes) => ui.global::<Ap>().invoke_excluir(id),
            None => {}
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

    const TODOS: [Cad; 9] = [
        Cad::Categorias,
        Cad::Bancos,
        Cad::Cartoes,
        Cad::Pix,
        Cad::Fornecedores,
        Cad::Lojas,
        Cad::Aplicacoes,
        Cad::Fontes,
        Cad::Motivos,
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
    }
}
