//! Patrimônio: o que tenho (contas, aplicações, bens e o que me devem) menos o que devo (dívidas e cartões), hoje e no
//! fim de cada um dos últimos meses. Os bens ficam em `eu.extras.bens`.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, MESES, add_dias, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Conta, Dados, Eu};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::cartao::{parcelas, venc_fatura};
use fc_core::regras::conciliacao::saldo_real;
use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, SharedString};

use super::dividas::da_divida;
use crate::acesso::novo_id;
use crate::estado::{AppEstado, Estado};
use crate::telas::comum::{com, com_id, confirmar_exclusao, gravar, modelo};
use crate::telas::contas::ler_data;
use crate::telas::painel::{caminho, teto_bonito};
use crate::{LinhaBem, Marca, Pl, Principal, Resumo, servicos};

pub const TIPOS: [&str; 5] = ["Imóvel", "Investimento fora do app", "Móveis e equipamentos", "Veículo", "Outro"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bem {
    pub id: String,
    pub nome: String,
    #[serde(default)]
    pub tipo: String,
    /// Quanto vale hoje.
    pub valor: Centavos,
    /// Quanto custou: é o que vai na declaração do imposto.
    pub custo: Option<Centavos>,
    pub desde: Option<NaiveDate>,
}

#[must_use]
pub fn bens(d: &Dados) -> Vec<Bem> {
    let guardados = d.eu.first().and_then(|e| e.extras.get("bens")).and_then(|v| v.as_array());
    guardados.into_iter().flatten().filter_map(|b| serde_json::from_value(b.clone()).ok()).collect()
}

fn guardar(d: &mut Dados, mut l: Vec<Bem>) {
    if d.eu.is_empty() {
        d.eu.push(Eu::default());
    }
    l.sort_by_key(|b| b.nome.to_lowercase());
    d.eu[0].extras.insert("bens".into(), serde_json::to_value(l).unwrap_or_default());
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Partes {
    pub contas: Centavos,
    pub aplic: Centavos,
    pub bens: Centavos,
    pub a_receber: Centavos,
    pub dividas: Centavos,
    pub cartoes: Centavos,
}

impl Partes {
    #[must_use]
    pub fn total(&self) -> Centavos {
        self.contas + self.aplic + self.bens + self.a_receber - self.dividas - self.cartoes
    }
}

/// O patrimônio no fim do dia `x` (hoje ou antes).
#[must_use]
pub fn partes(d: &Dados, x: NaiveDate, hoje: NaiveDate) -> Partes {
    let aberta = |c: &Conta| !c.paga || c.paga_em.is_some_and(|p| p > x);
    let ja = |t: Option<NaiveDate>| t.is_none_or(|t| t <= x);
    // comissão validada conta desde a validação; dinheiro emprestado, desde o cadastro
    let me_devem = |r: &&fc_core::entidades::Recebimento| {
        let desde = match (r.comissao == Some(true), da_divida(&r.extras)) {
            (true, _) => crate::telas::comissoes::validada_em(r),
            (false, Some(v)) => Some(v.em),
            _ => None,
        };
        desde.is_some_and(|t| t <= x) && (!r.recebido || r.recebido_em().is_some_and(|p| p > x))
    };
    let fatura_aberta = |cartao: &Id, ym: AnoMes, venc: NaiveDate| {
        let conta = d.contas.iter().find(|c| c.cartao_id.as_ref() == Some(cartao) && c.fatura == Some(ym));
        conta.map_or(venc > x, aberta)
    };
    let cartoes = d
        .compras
        .iter()
        .filter(|c| c.data <= x)
        .filter_map(|c| Some((c, d.cartoes.iter().find(|k| k.id == c.cartao_id)?)))
        .flat_map(|(c, k)| parcelas(c, &d.cartoes).into_iter().map(move |p| (k, p)))
        .filter(|(k, p)| fatura_aberta(&k.id, p.ym, venc_fatura(k, p.ym)))
        .map(|(_, p)| p.valor)
        .sum();
    Partes {
        contas: bancos_ativos(d).map(|b| saldo_real(d, b, x, hoje)).sum(),
        aplic: d.aplic.iter().map(|a| crate::telas::aplic::saldo_em(a, x)).sum(),
        bens: bens(d).iter().filter(|b| ja(b.desde)).map(|b| b.valor).sum(),
        a_receber: d.receb.iter().filter(me_devem).map(|r| r.valor).sum(),
        dividas: d
            .contas
            .iter()
            .filter(|c| da_divida(&c.extras).is_some_and(|v| v.em <= x) && aberta(c))
            .map(|c| c.valor)
            .sum(),
        cartoes,
    }
}

/// O fim de cada um dos últimos 12 meses e hoje, desde que há saldo de banco.
fn evolucao(d: &Dados, hoje: NaiveDate) -> Vec<(NaiveDate, Centavos)> {
    let m = AnoMes::de(hoje);
    let comeco = bancos_ativos(d).filter_map(|b| b.data_saldo).min();
    let fins = (0..12).rev().map(|i| add_dias(m.somar(-i).primeiro_dia(), -1));
    fins.filter(|x| comeco.is_none_or(|c| *x >= c)).chain([hoje]).map(|x| (x, partes(d, x, hoje).total())).collect()
}

/// # Errors
/// O campo que falta, para mostrar embaixo dele.
pub fn salvar(d: &mut Dados, mut b: Bem, valor: &str, custo: &str, desde: &str) -> Result<(), String> {
    let nome = b.nome.trim().to_owned();
    b.nome = nome;
    if b.nome.is_empty() {
        return Err("Escreva o nome do bem.".into());
    }
    b.valor = Centavos::ler(valor).filter(|v| v.0 > 0).ok_or("Informe quanto vale hoje.")?;
    b.custo = match custo.trim() {
        "" => None,
        t => Some(Centavos::ler(t).filter(|v| v.0 >= 0).ok_or("O valor de compra não dá para ler (ex.: 1.234,56).")?),
    };
    b.desde = match desde.trim() {
        "" => None,
        t => Some(ler_data(t).ok_or("A data da compra precisa ser dd/mm/aaaa.")?),
    };
    let mut l = bens(d);
    l.retain(|x| x.id != b.id);
    l.push(b);
    guardar(d, l);
    Ok(())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "frações para a tela")]
pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, hoje) = (&e.dados, e.hoje);
    let pl = ui.global::<Pl>();
    let p = partes(d, hoje, hoje);
    let card = |rot: &str, v: Centavos, det: &str, tom| Resumo {
        rotulo: rot.into(),
        valor: v.to_string().into(),
        detalhe: det.into(),
        dinheiro: true,
        tom: if v.0 < 0 { 2 } else { tom },
        ..Resumo::default()
    };
    pl.set_cards(modelo(vec![
        card("💎 Patrimônio", p.total(), "o que tenho menos o que devo", 1),
        card("🏦 Contas", p.contas, "", 0),
        card("📈 Aplicações", p.aplic, "", 0),
        card("🏠 Bens", p.bens, "", 0),
        card("🤝 Me devem", p.a_receber, "empréstimos e comissões validadas", 0),
        card("🧾 Dívidas", -p.dividas, "", 0),
        card("💳 Cartões", -p.cartoes, "faturas e parcelas a vencer", 0),
    ]));
    let l = evolucao(d, hoje);
    let v = || l.iter().map(|x| x.1.reais());
    let (alto, menor) = (teto_bonito(v().fold(0.0, f64::max)), v().fold(0.0, f64::min));
    let baixo = if menor < 0.0 { -teto_bonito(-menor) } else { 0.0 };
    let x = |i: usize| (i as f64 + 0.5) / l.len() as f64;
    let y = |v: f64| (alto - v) / (alto - baixo);
    pl.set_linha(caminho(l.iter().enumerate().map(|(i, p)| (x(i) * 1000.0, y(p.1.reais()) * 1000.0))).into());
    pl.set_linha2(SharedString::new());
    pl.set_piso(-1.0);
    pl.set_zero(-1.0);
    pl.set_area(SharedString::new());
    pl.set_menor(Marca::default());
    pl.set_eixo(super::agenda::eixo(alto, baixo));
    let rotulo = |t: NaiveDate| {
        let m = AnoMes::de(t);
        if t == hoje { "hoje".to_owned() } else { format!("{}/{:02}", MESES[m.mes as usize - 1], m.ano % 100) }
    };
    pl.set_marcas(modelo(
        l.iter().enumerate().map(|(i, p)| Marca { pos: x(i) as f32, texto: rotulo(p.0).into() }).collect(),
    ));
    pl.set_bens(modelo(
        bens(d)
            .into_iter()
            .map(|b| LinhaBem {
                id: b.id.into(),
                nome: b.nome.into(),
                tipo: b.tipo.into(),
                valor: b.valor.to_string().into(),
                custo: b.custo.map_or_else(|| "—".into(), |v| v.to_string().into()),
                desde: b.desde.map_or_else(|| "—".into(), |t| data_br(t).into()),
            })
            .collect(),
    ));
    pl.set_bem_tipos(modelo(TIPOS.iter().map(|t| SharedString::from(*t)).collect()));
}

pub fn limpar(pl: &Pl) {
    for f in [Pl::set_bem_id, Pl::set_bem_nome, Pl::set_bem_valor, Pl::set_bem_custo, Pl::set_bem_desde] {
        f(pl, SharedString::new());
    }
    pl.set_bem_tipo(0);
}

fn ao_salvar(ui: &Principal, e: &mut AppEstado) {
    let pl = ui.global::<Pl>();
    let id = pl.get_bem_id().to_string();
    let b = Bem {
        id: if id.is_empty() { novo_id().0 } else { id },
        nome: pl.get_bem_nome().into(),
        tipo: (*TIPOS.get(usize::try_from(pl.get_bem_tipo()).unwrap_or(0)).unwrap_or(&TIPOS[0])).into(),
        ..Bem::default()
    };
    match salvar(&mut e.dados, b, &pl.get_bem_valor(), &pl.get_bem_custo(), &pl.get_bem_desde()) {
        Ok(()) => {
            limpar(&pl);
            servicos::fechar_form(ui);
            gravar(ui, e);
            servicos::avisar(ui, "🏠 Bem salvo");
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

#[allow(clippy::needless_pass_by_value, reason = "o formato que `com_id` pede")]
fn editar(ui: &Principal, e: &mut AppEstado, id: Id) {
    let Some(b) = bens(&e.dados).into_iter().find(|b| b.id == id.0) else { return };
    let pl = ui.global::<Pl>();
    pl.set_bem_id(b.id.into());
    pl.set_bem_nome(b.nome.into());
    pl.set_bem_valor(b.valor.numero().into());
    pl.set_bem_custo(b.custo.map_or_default(|v| v.numero().into()));
    pl.set_bem_desde(b.desde.map_or_default(|t| data_br(t).into()));
    pl.set_bem_tipo(TIPOS.iter().position(|t| *t == b.tipo).and_then(|i| i32::try_from(i).ok()).unwrap_or(0));
    ui.global::<crate::Form>().set_aberto("bem".into());
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let pl = ui.global::<Pl>();
    pl.on_salvar_bem(com(ui, estado, ao_salvar));
    pl.on_editar_bem(com_id(ui, estado, editar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pl.on_excluir_bem(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let Some(b) = bens(&est.borrow().dados).into_iter().find(|b| b.id == id.as_str()) else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        confirmar_exclusao(&ui, &format!("Excluir o bem “{}”?", b.nome), move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            let mut l = bens(&e.dados);
            l.retain(|x| x.id != b.id);
            guardar(&mut e.dados, l);
            gravar(&ui, &mut e);
            servicos::avisar(&ui, "🗑️ Bem excluído");
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soma_o_que_tenho_e_tira_o_que_devo() {
        let dia = |t: &str| t.parse::<NaiveDate>().unwrap();
        let mut d: Dados = serde_json::from_value(serde_json::json!({
            "bancos": [{ "id": "b", "nome": "Banco", "saldoInicial": 100_000, "dataSaldo": "2026-01-01" }],
            "contas": [
                { "id": "1", "desc": "Carro (01/02)", "valor": 30_000, "venc": "2026-12-05", "paga": true,
                  "pagaEm": "2026-12-05", "dinheiro": true, "divida": { "id": "x", "nome": "Carro", "em": "2026-11-01" } },
                { "id": "2", "desc": "Carro (02/02)", "valor": 30_000, "venc": "2027-01-05",
                  "divida": { "id": "x", "nome": "Carro", "em": "2026-11-01" } },
                { "id": "3", "desc": "Luz", "valor": 9_999, "venc": "2027-01-05" }
            ],
            "receb": [
                { "id": "4", "valor": 5_000, "data": "2027-01-12", "comissao": true, "validadaEm": "2026-12-20" },
                { "id": "5", "valor": 6_000, "data": "2027-01-12", "comissao": true }
            ],
            "cartoes": [{ "id": "c", "nome": "Cartão", "fecha": 5, "vence": 15 }],
            "compras": [{ "id": "6", "cartaoId": "c", "desc": "TV", "valor": 20_000, "data": "2026-12-20", "parcelas": 2 }]
        }))
        .unwrap();
        let hoje = dia("2026-12-27");
        let b = Bem { id: "m".into(), nome: " Moto ".into(), tipo: "Veículo".into(), ..Bem::default() };
        assert!(salvar(&mut d, b.clone(), "", "", "").is_err());
        salvar(&mut d, b, "8.000,00", "9.500,00", "10/12/2026").unwrap();
        let p = partes(&d, hoje, hoje);
        assert_eq!((p.contas.0, p.bens.0, p.a_receber.0), (100_000, 800_000, 5_000));
        assert_eq!((p.dividas.0, p.cartoes.0), (30_000, 20_000), "só a parcela que falta; a luz não é dívida");
        assert_eq!(p.total().0, 855_000);
        let antes = partes(&d, dia("2026-11-30"), hoje);
        assert_eq!((antes.bens.0, antes.dividas.0, antes.cartoes.0), (0, 60_000, 0), "no fim de novembro");
    }
}
