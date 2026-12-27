//! Uma struct por coleção do app original (`docs/legado/dados.md`). Dinheiro em `Centavos`, datas tipadas,
//! ids preservados e `extras` com qualquer campo desconhecido (ADR 0004). Campo opcional ausente fica ausente.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use serde_with::skip_serializing_none;

use crate::config::{self, Config};
use crate::data::AnoMes;
use crate::dinheiro::Centavos;
use crate::id::Id;

/// Campos que o Rust ainda não conhece; voltam intactos na exportação.
pub type Extras = Map<String, Value>;

/// Conta a pagar (coleção `contas`). Fatura de cartão = `cartao_id` + `fatura`.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conta {
    pub id: Id,
    pub desc: String,
    pub valor: Centavos,
    pub venc: NaiveDate,
    #[serde(default)]
    pub paga: bool,
    pub cat_id: Option<Id>,
    pub banco_id: Option<Id>,
    pub obs: Option<String>,
    pub fixa_id: Option<Id>,
    pub cartao_id: Option<Id>,
    pub fatura: Option<AnoMes>,
    pub paga_em: Option<NaiveDate>,
    /// Pagou com desconto: `valor` passa a ser o pago e aqui fica o original.
    pub valor_original: Option<Centavos>,
    pub motivo_desc: Option<String>,
    pub doc_fatura: Option<bool>,
    pub anexos: Option<Vec<Anexo>>,
    pub nota: Option<Nota>,
    #[serde(flatten)]
    pub extras: Extras,
}

impl Conta {
    /// Conta em aberto só com o essencial; o resto vazio.
    #[must_use]
    pub fn nova(id: Id, desc: String, valor: Centavos, venc: NaiveDate) -> Self {
        Self {
            id,
            desc,
            valor,
            venc,
            paga: false,
            cat_id: None,
            banco_id: None,
            obs: None,
            fixa_id: None,
            cartao_id: None,
            fatura: None,
            paga_em: None,
            valor_original: None,
            motivo_desc: None,
            doc_fatura: None,
            anexos: None,
            nota: None,
            extras: Extras::new(),
        }
    }
}

/// Arquivo guardado junto da conta (o conteúdo fica fora do JSON).
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anexo {
    pub id: Id,
    pub nome: Option<String>,
    /// Tipo MIME.
    pub tipo: Option<String>,
    /// produto, servico ou fatura.
    pub doc: Option<String>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Nota fiscal ou documento lido, preso à conta.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Nota {
    pub loja: Option<String>,
    pub cnpj: Option<String>,
    pub cidade: Option<String>,
    /// NF-e, NFC-e, NFS-e, CT-e, Fatura, Boleto, Guia, Recibo, Nota.
    pub modelo: Option<String>,
    pub chave: Option<String>,
    pub url: Option<String>,
    pub numero: Option<String>,
    pub emissao: Option<NaiveDate>,
    pub lida: Option<bool>,
    pub total: Option<Centavos>,
    pub itens: Option<Vec<ItemNota>>,
    #[serde(flatten)]
    pub extras: Extras,
}

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemNota {
    pub desc: String,
    pub qtd: Option<f64>,
    pub un: Option<String>,
    pub valor: Centavos,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Entrada / conta a receber (coleção `receb`). Comissão = `comissao: true` com `produto`, `venda` e `pct`.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recebimento {
    pub id: Id,
    pub desc: Option<String>,
    pub valor: Centavos,
    pub data: NaiveDate,
    #[serde(default)]
    pub recebido: bool,
    /// Nome da fonte (coleção `plats`).
    pub origem: Option<String>,
    pub banco_id: Option<Id>,
    pub cat_id: Option<Id>,
    pub obs: Option<String>,
    pub comissao: Option<bool>,
    pub produto: Option<String>,
    pub venda: Option<Centavos>,
    pub pct: Option<f64>,
    #[serde(flatten)]
    pub extras: Extras,
}

impl Recebimento {
    /// O dia em que o dinheiro caiu na conta (`extras.recebidoEm`, que o original não tem); `data` é a previsão.
    #[must_use]
    pub fn recebido_em(&self) -> Option<NaiveDate> {
        self.extras.get("recebidoEm")?.as_str()?.parse().ok()
    }

    /// Marca como recebida nesse dia; `None` volta a ser a receber.
    pub fn marcar(&mut self, em: Option<NaiveDate>) {
        self.recebido = em.is_some();
        match em {
            Some(x) => self.extras.insert("recebidoEm".into(), x.to_string().into()),
            None => self.extras.remove("recebidoEm"),
        };
    }
}

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Banco {
    pub id: Id,
    pub nome: String,
    pub tipo: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    #[serde(default)]
    pub saldo_inicial: Centavos,
    /// O que vem antes desta data já está dentro do saldo inicial.
    pub data_saldo: Option<NaiveDate>,
    pub encerrado: Option<bool>,
    pub cor: Option<String>,
    pub saldo_extrato: Option<SaldoEm>,
    pub saldo_real: Option<SaldoEm>,
    #[serde(flatten)]
    pub extras: Extras,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaldoEm {
    pub data: NaiveDate,
    pub valor: Centavos,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Cofrinho ou aplicação (coleção `aplic`); o saldo é a soma dos movimentos.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aplicacao {
    pub id: Id,
    pub nome: String,
    pub tipo: Option<String>,
    pub banco_id: Option<Id>,
    pub meta: Option<Centavos>,
    /// `<input type="month">` do original: "AAAA-MM".
    pub prazo: Option<AnoMes>,
    #[serde(default)]
    pub movs: Vec<Movimento>,
    #[serde(flatten)]
    pub extras: Extras,
}

impl Aplicacao {
    /// Dia da abertura (`extras.abertura`, que o original não tem); sem ele, ou se há movimento mais antigo, o do
    /// primeiro movimento.
    #[must_use]
    pub fn abertura(&self) -> Option<NaiveDate> {
        let informada = self.extras.get("abertura").and_then(|v| v.as_str()).and_then(|t| t.parse().ok());
        self.movs.iter().map(|m| m.data).chain(informada).min()
    }
}

/// Depósito (positivo) ou resgate (negativo).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Movimento {
    pub data: NaiveDate,
    pub valor: Centavos,
    #[serde(flatten)]
    pub extras: Extras,
}

impl Movimento {
    /// Rendimento (ou perda) lançado ao corrigir o saldo (`extras.rend`, que o original não tem): muda o saldo da
    /// aplicação, mas não saiu da conta do banco.
    #[must_use]
    pub fn rendimento(&self) -> bool {
        self.extras.get("rend").and_then(serde_json::Value::as_bool) == Some(true)
    }
}

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChavePix {
    pub id: Id,
    pub nome: Option<String>,
    /// E-mail, Telefone, CPF, CNPJ, Aleatória.
    pub tipo: Option<String>,
    pub chave: String,
    pub banco: Option<String>,
    /// minha ou favorecido.
    pub dono: Option<String>,
    pub fav_id: Option<Id>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Quem eu pago (coleção `favs`); as chaves PIX ficam em `pix` com `fav_id`.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Favorecido {
    pub id: Id,
    pub nome: String,
    pub doc: Option<String>,
    pub banco: Option<String>,
    pub tipo: Option<String>,
    pub agencia: Option<String>,
    pub conta: Option<String>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Linha de extrato importado (coleção `extrato`).
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinhaExtrato {
    pub id: Id,
    pub banco_id: Option<Id>,
    pub data: NaiveDate,
    pub desc: String,
    /// Positivo = entrada, negativo = saída.
    pub valor: Centavos,
    pub fitid: Option<String>,
    pub conc: Option<Conciliacao>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Ligação da linha do extrato com uma conta ou entrada; `antes` permite desfazer.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conciliacao {
    /// conta ou receb.
    pub tipo: String,
    pub id: Id,
    pub antes: Option<EstadoAnterior>,
    #[serde(flatten)]
    pub extras: Extras,
}

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EstadoAnterior {
    #[serde(default)]
    pub ok: bool,
    pub banco_id: Option<Id>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Categoria (coleção `cats`); `pai_id` = subcategoria; `limite` = orçamento do mês.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Categoria {
    pub id: Id,
    pub nome: String,
    pub cor: Option<String>,
    pub icone: Option<String>,
    pub limite: Option<Centavos>,
    pub pai_id: Option<Id>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Fonte de entrada (coleção `plats`); `lembrete` = dia do mês.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fonte {
    pub id: Id,
    pub nome: String,
    pub cor: Option<String>,
    pub icone: Option<String>,
    pub lembrete: Option<u32>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Conta fixa (coleção `fixas`); só gera contas no APK de celular.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContaFixa {
    pub id: Id,
    pub desc: String,
    pub valor: Centavos,
    pub dia: u32,
    pub cat_id: Option<Id>,
    pub banco_id: Option<Id>,
    pub gerado_ate: AnoMes,
    #[serde(default)]
    pub ativo: bool,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Categoria aprendida (coleção `regras`): `chave` = `chaveDesc(descrição)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegraCategoria {
    pub chave: String,
    pub cat_id: Id,
    #[serde(flatten)]
    pub extras: Extras,
}

#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cartao {
    pub id: Id,
    pub nome: String,
    /// Dia do fechamento.
    pub fecha: u32,
    /// Dia do vencimento.
    pub vence: u32,
    pub limite: Option<Centavos>,
    pub banco_id: Option<Id>,
    pub cor: Option<String>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Compra no cartão (coleção `compras`); as faturas viram contas.
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compra {
    pub id: Id,
    pub cartao_id: Id,
    pub desc: String,
    pub cat_id: Option<Id>,
    pub valor: Centavos,
    pub data: NaiveDate,
    pub parcelas: u32,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Estabelecimento (coleção `lojas`).
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loja {
    pub id: Id,
    pub nome: String,
    pub cnpj: Option<String>,
    pub cat_id: Option<Id>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Saldo digitado do começo/fim do mês de um banco ou aplicação (coleção `saldos`).
#[skip_serializing_none]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SaldoMes {
    pub id: Id,
    /// Id do banco ou da aplicação.
    #[serde(rename = "ref")]
    pub referencia: Id,
    pub mes: AnoMes,
    pub inicio: Option<Centavos>,
    pub fim: Option<Centavos>,
    #[serde(flatten)]
    pub extras: Extras,
}

impl SaldoMes {
    /// O saldo digitado com o mês ainda em andamento (`extras.parcial`) e o dia em que foi (`extras.em`).
    #[must_use]
    pub fn parcial(&self) -> Option<(Centavos, NaiveDate)> {
        let em = self.extras.get("em")?.as_str()?.parse().ok()?;
        Some((serde_json::from_value(self.extras.get("parcial")?.clone()).ok()?, em))
    }

    /// Quanto o app já tinha lançado na conta nesse dia (`extras.doDia`), quando o saldo foi digitado no próprio dia:
    /// o que for pago ou recebido depois, no mesmo dia, ainda muda o saldo.
    #[must_use]
    pub fn do_dia(&self) -> Option<Centavos> {
        serde_json::from_value(self.extras.get("doDia")?.clone()).ok()
    }
}

/// "Meu perfil" (coleção `eu`, com um item só): dados pessoais, endereços e contatos ficam em `extras`.
#[skip_serializing_none]
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Eu {
    /// Renda ou faturamento mensal.
    pub renda: Option<Centavos>,
    #[serde(flatten)]
    pub extras: Extras,
}

/// Tudo de um perfil: o equivalente ao objeto `db` do app original.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dados {
    pub contas: Vec<Conta>,
    pub receb: Vec<Recebimento>,
    pub bancos: Vec<Banco>,
    pub aplic: Vec<Aplicacao>,
    pub pix: Vec<ChavePix>,
    pub extrato: Vec<LinhaExtrato>,
    pub cats: Vec<Categoria>,
    pub plats: Vec<Fonte>,
    pub fixas: Vec<ContaFixa>,
    pub regras: Vec<RegraCategoria>,
    pub cartoes: Vec<Cartao>,
    pub compras: Vec<Compra>,
    pub lojas: Vec<Loja>,
    pub favs: Vec<Favorecido>,
    pub saldos: Vec<SaldoMes>,
    pub eu: Vec<Eu>,
    #[serde(deserialize_with = "config::com_padrao")]
    pub cfg: Config,
}

/// Nomes das 17 coleções, na ordem de `KEYS` do original.
pub const COLECOES: [&str; 17] = [
    "contas", "receb", "bancos", "aplic", "pix", "extrato", "cats", "plats", "fixas", "regras", "cartoes", "compras",
    "lojas", "favs", "saldos", "eu", "cfg",
];
