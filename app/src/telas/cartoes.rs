//! Tela "Faturas dos cartões" (`renderCartoes`, `cartoesDesenhados`): compras parceladas nas faturas do mês, o
//! cadastro dos cartões e as faturas como contas a pagar (`sincronizar_faturas`).

use chrono::NaiveDate;
use fc_core::data::{AnoMes, MESES, MESES_LONGOS, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Cartao, Compra, Dados, Extras};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::cartao::{fatura_de, limite_usado, parcelas, sincronizar_faturas, venc_fatura};
use fc_core::regras::categorizacao::aprender;
use slint::{Color, ComponentHandle, SharedString};

use super::comum::{
    self, BANDEIRAS, com, cor, cor_conhecida, gravar, imagem, logo_banco, modelo, nome_banco, opcoes, rotulo_cat,
};
use super::contas::{cats_em_ordem, ler_data};
use crate::estado::{AppEstado, Estado};
use crate::{BandeiraCc, CartaoDes, Cc, LinhaCartao, LinhaCompra, Principal, servicos};

fn nome_mes(m: AnoMes) -> String {
    format!("{} de {}", MESES_LONGOS[m.mes as usize - 1], m.ano)
}

/// `corCartao`: banco conhecido pelo nome do cartão usa a cor dele (ou a escolhida para o banco que paga);
/// senão a cor do banco que paga, ou cinza.
#[must_use]
pub fn cor_cartao(d: &Dados, c: &Cartao) -> u32 {
    let b = c.banco_id.as_ref().and_then(|id| d.bancos.iter().find(|b| b.id == *id));
    let escolhida = b.and_then(|b| b.cor.as_deref()).and_then(crate::tema::hex);
    escolhida.or_else(|| cor_conhecida(&c.nome)).or_else(|| b.and_then(|b| cor_conhecida(&b.nome))).unwrap_or(0x64_748b)
}

/// O logo do banco pelo nome do cartão; senão, pelo do banco que paga a fatura.
fn logo_cartao(d: &Dados, c: &Cartao) -> Option<&'static [u8]> {
    let b = c.banco_id.as_ref().and_then(|id| d.bancos.iter().find(|b| b.id == *id));
    logo_banco(&c.nome).or_else(|| b.and_then(|b| logo_banco(&b.nome)))
}

/// Posição em `BANDEIRAS` da bandeira escolhida para o cartão.
fn bandeira(c: &Cartao) -> Option<usize> {
    let chave = c.extras.get("bandeira")?.as_str()?;
    BANDEIRAS.iter().position(|b| b.0 == chave)
}

/// Guarda a bandeira (posição em `BANDEIRAS`; `None` tira).
fn por_bandeira(c: &mut Cartao, qual: Option<usize>) {
    match qual.and_then(|i| BANDEIRAS.get(i)) {
        Some(b) => c.extras.insert("bandeira".into(), b.0.into()),
        None => c.extras.remove("bandeira"),
    };
}

/// O fim do degradê do cartão: a cor com 55% dela e o resto de preto (`color-mix` do original).
fn escura(rgb: u32) -> Color {
    let c = |desloc: u32| u8::try_from((rgb >> desloc & 0xff) * 55 / 100).unwrap_or(0);
    Color::from_rgb_u8(c(16), c(8), c(0))
}

#[derive(Clone, Debug, Default)]
pub struct NovoCartao {
    pub nome: String,
    pub limite: String,
    pub fecha: String,
    pub vence: String,
    pub banco_id: Option<Id>,
    /// Posição em `BANDEIRAS`.
    pub bandeira: Option<usize>,
}

/// `aoEnviar("fCartao")`.
///
/// # Errors
/// Nome vazio, dia fora de 1 a 31 ou limite ilegível.
pub fn adicionar_cartao(d: &mut Dados, f: &NovoCartao, id: Id) -> Result<(), String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome do cartão.".into());
    }
    let dia = |t: &str| t.trim().parse::<u32>().ok().filter(|d| (1..=31).contains(d));
    let (Some(fecha), Some(vence)) = (dia(&f.fecha), dia(&f.vence)) else {
        return Err("Dias de fechamento e vencimento vão de 1 a 31.".into());
    };
    let limite = if f.limite.trim().is_empty() {
        None
    } else {
        Some(Centavos::ler(&f.limite).ok_or("Escreva o limite como valor (ex.: 1.234,56).")?).filter(|v| v.0 > 0)
    };
    let mut c = Cartao {
        id,
        nome: nome.to_owned(),
        fecha,
        vence,
        limite,
        banco_id: f.banco_id.clone(),
        cor: None,
        extras: Extras::default(),
    };
    por_bandeira(&mut c, f.bandeira);
    d.cartoes.push(c);
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct NovaCompra {
    pub cartao_id: Option<Id>,
    pub desc: String,
    pub cat_id: Option<Id>,
    pub valor: String,
    pub data: String,
    pub parcelas: String,
}

/// `aoEnviar("fCompra")`: lança, atualiza as faturas e devolve a fatura em que a compra caiu.
///
/// # Errors
/// Sem cartão, sem descrição, valor ou data ilegíveis.
pub fn adicionar_compra(d: &mut Dados, f: &NovaCompra, mut novo_id: impl FnMut() -> Id) -> Result<AnoMes, String> {
    let Some(c) = f.cartao_id.as_ref().and_then(|id| d.cartoes.iter().find(|c| c.id == *id)).cloned() else {
        return Err("Cadastre um cartão primeiro (em “💳 Meus cartões”).".into());
    };
    let desc = f.desc.trim();
    if desc.is_empty() {
        return Err("Escreva a descrição da compra.".into());
    }
    let valor = Centavos::ler(&f.valor).filter(|v| v.0 > 0).ok_or("Informe o valor da compra.")?;
    let data = ler_data(&f.data).ok_or("Escreva a data da compra no formato dd/mm/aaaa.")?;
    let parcelas = f.parcelas.trim().parse::<u32>().unwrap_or(1).clamp(1, 48);
    d.compras.push(Compra {
        id: novo_id(),
        cartao_id: c.id.clone(),
        desc: desc.to_owned(),
        cat_id: f.cat_id.clone(),
        valor,
        data,
        parcelas,
        extras: Extras::default(),
    });
    if let Some(cat) = &f.cat_id {
        aprender(d, desc, cat);
    }
    sincronizar_faturas(d, &mut novo_id);
    Ok(fatura_de(&c, data))
}

/// `excluirCartao` antes da confirmação.
#[must_use]
pub fn impedimento_cartao(d: &Dados, id: &Id) -> Option<String> {
    let n = d.compras.iter().filter(|cp| cp.cartao_id == *id).count();
    (n > 0).then(|| format!("Este cartão tem {n} compra(s). Exclua as compras antes."))
}

/// `excluirCompra` depois do "sim": as parcelas saem das faturas.
pub fn excluir_compra(d: &mut Dados, id: &Id, mut novo_id: impl FnMut() -> Id) {
    d.compras.retain(|cp| cp.id != *id);
    sincronizar_faturas(d, &mut novo_id);
}

fn cartoes_ids(d: &Dados) -> Vec<Id> {
    d.cartoes.iter().map(|c| c.id.clone()).collect()
}

/// `cartoesDesenhados`: um cartão por cartão, com a fatura do mês e o limite.
fn desenhos(d: &Dados, m: AnoMes, do_mes: &[(&Compra, u32, Centavos)]) -> Vec<CartaoDes> {
    let do_cartao = |id: &Id| do_mes.iter().filter(|(cp, ..)| cp.cartao_id == *id).map(|(.., v)| *v).sum::<Centavos>();
    d.cartoes
        .iter()
        .map(|c| {
            let rgb = cor_cartao(d, c);
            let usado = limite_usado(d, c);
            let pct = c.limite.map(|l| (usado.0.saturating_mul(100) / l.0.max(1)).clamp(0, 100));
            CartaoDes {
                id: c.id.as_str().into(),
                nome: c.nome.as_str().into(),
                cor: cor(rgb),
                escura: escura(rgb),
                logo: imagem(logo_cartao(d, c)),
                bandeira: imagem(bandeira(c).map(|i| BANDEIRAS[i].2)),
                rotulo: format!("Fatura de {}", MESES[m.mes as usize - 1]).into(),
                valor: do_cartao(&c.id).to_string().into(),
                venc: format!("vence {} · fecha dia {}", data_br(venc_fatura(c, m), "%d/%m/%Y"), c.fecha).into(),
                pct: pct.map_or(-1.0, |p| f32::from(u8::try_from(p).unwrap_or(100))),
                limite: match (c.limite, pct) {
                    (Some(lim), Some(pc)) => format!("{pc}% do limite · disponível {}", lim - usado),
                    _ => "sem limite cadastrado".into(),
                }
                .into(),
            }
        })
        .collect()
}

/// As linhas de "💳 Meus cartões": a fatura em aberto é a de hoje, não a do mês da tela.
fn meus(d: &Dados, hoje: NaiveDate) -> Vec<LinhaCartao> {
    d.cartoes
        .iter()
        .map(|c| {
            let aberta = fatura_de(c, hoje);
            let em_aberto: Centavos = d
                .compras
                .iter()
                .filter(|cp| cp.cartao_id == c.id)
                .flat_map(|cp| parcelas(cp, &d.cartoes))
                .filter(|p| p.ym == aberta)
                .map(|p| p.valor)
                .sum();
            let usado = limite_usado(d, c);
            LinhaCartao {
                id: c.id.as_str().into(),
                nome: c.nome.as_str().into(),
                cor: cor(cor_cartao(d, c)),
                logo: imagem(logo_cartao(d, c)),
                bandeira: imagem(bandeira(c).map(|i| BANDEIRAS[i].2)),
                bandeira_nome: bandeira(c).map_or("", |i| BANDEIRAS[i].1).into(),
                banco: format!("paga pela conta {}", nome_banco(d, c.banco_id.as_ref())).into(),
                dias: format!("dia {} / dia {}", c.fecha, c.vence).into(),
                aberta: em_aberto.to_string().into(),
                usado: c.limite.map_or_else(|| usado.to_string(), |l| format!("{usado} de {l}")).into(),
            }
        })
        .collect()
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, m) = (&e.dados, e.mes);
    let cc = ui.global::<Cc>();
    if !cc.get_filtro().is_empty() && !d.cartoes.iter().any(|c| c.id.as_str() == cc.get_filtro().as_str()) {
        cc.set_filtro(SharedString::new());
    }
    let filtro = cc.get_filtro();
    if cc.get_data().is_empty() {
        cc.set_data(data_br(e.hoje, "%d/%m/%Y").into());
    }
    // parcelas que caem na fatura do mês, pela data da compra
    let mut do_mes: Vec<(&Compra, u32, Centavos)> = d
        .compras
        .iter()
        .flat_map(|cp| parcelas(cp, &d.cartoes).into_iter().filter(|p| p.ym == m).map(move |p| (cp, p.n, p.valor)))
        .collect();
    do_mes.sort_by_key(|(cp, ..)| cp.data);
    cc.set_desenhos(modelo(desenhos(d, m, &do_mes)));
    let filtradas: Vec<&(&Compra, u32, Centavos)> =
        do_mes.iter().filter(|(cp, ..)| filtro.is_empty() || cp.cartao_id.as_str() == filtro.as_str()).collect();
    let nome_cartao = |id: &Id| d.cartoes.iter().find(|c| c.id == *id).map_or("", |c| c.nome.as_str());
    let filtro_nome = d.cartoes.iter().find(|c| c.id.as_str() == filtro.as_str()).map(|c| c.nome.as_str());
    cc.set_titulo(
        format!("Compras nas faturas de {}{}", nome_mes(m), filtro_nome.map_or_default(|n| format!(" · {n}"))).into(),
    );
    cc.set_vazio(
        if d.cartoes.is_empty() {
            "Cadastre seu cartão em “💳 Meus cartões”, abaixo."
        } else {
            "Nenhuma compra nas faturas deste mês. Use ◀ ▶ para ver outros meses."
        }
        .into(),
    );
    cc.set_compras(modelo(
        filtradas
            .iter()
            .map(|(cp, n, v)| {
                let (cat, cat_cor) = rotulo_cat(d, cp.cat_id.as_ref());
                LinhaCompra {
                    id: cp.id.as_str().into(),
                    data: data_br(cp.data, "%d/%m/%Y").into(),
                    cartao: nome_cartao(&cp.cartao_id).into(),
                    desc: cp.desc.as_str().into(),
                    cat: cat.into(),
                    cat_cor,
                    parcela: if cp.parcelas > 1 { format!("{n}/{}", cp.parcelas) } else { "à vista".into() }.into(),
                    valor: v.to_string().into(),
                }
            })
            .collect(),
    ));
    cc.set_total(filtradas.iter().map(|(.., v)| *v).sum::<Centavos>().to_string().into());
    cc.set_largo_cartao(comum::maior_palavra(
        filtradas.iter().map(|(cp, ..)| nome_cartao(&cp.cartao_id)).chain(["Cartão"]),
    ));
    cc.set_largo_desc(comum::maior_palavra(filtradas.iter().map(|(cp, ..)| cp.desc.as_str()).chain(["Descrição"])));
    let cats: Vec<String> = filtradas.iter().map(|(cp, ..)| rotulo_cat(d, cp.cat_id.as_ref()).0).collect();
    cc.set_largo_cat(comum::maior_palavra(cats.iter().map(String::as_str).chain(["Categoria"])));
    cc.set_meus(modelo(meus(d, e.hoje)));
    let nomes = |primeiro: Option<&str>, resto: Vec<String>| {
        opcoes(primeiro.into_iter().map(SharedString::from).chain(resto.into_iter().map(SharedString::from)).collect())
    };
    cc.set_cartoes_form(nomes(None, d.cartoes.iter().map(|c| c.nome.clone()).collect()));
    if cc.get_cartao() >= i32::try_from(d.cartoes.len()).unwrap_or(0) {
        cc.set_cartao(0);
    }
    cc.set_cats_form(nomes(Some("— sem categoria —"), cats_em_ordem(d).into_iter().map(|(_, n)| n).collect()));
    cc.set_bandeiras(modelo(
        BANDEIRAS.iter().map(|b| BandeiraCc { nome: b.1.into(), logo: imagem(Some(b.2)) }).collect(),
    ));
    cc.set_bandeiras_form(nomes(Some("— escolher —"), BANDEIRAS.iter().map(|b| b.1.to_owned()).collect()));
    cc.set_bancos_form(nomes(Some("— nenhuma —"), bancos_ativos(d).map(|b| b.nome.clone()).collect()));
}

fn ao_adicionar_compra(ui: &Principal, e: &mut AppEstado) {
    let cc = ui.global::<Cc>();
    let cat = usize::try_from(cc.get_cat()).unwrap_or(0);
    let f = NovaCompra {
        cartao_id: cartoes_ids(&e.dados).get(usize::try_from(cc.get_cartao()).unwrap_or(0)).cloned(),
        desc: cc.get_desc().into(),
        cat_id: cat.checked_sub(1).and_then(|i| cats_em_ordem(&e.dados).into_iter().nth(i)).map(|(id, _)| id),
        valor: cc.get_valor().into(),
        data: cc.get_data().into(),
        parcelas: cc.get_parcelas().into(),
    };
    match adicionar_compra(&mut e.dados, &f, crate::acesso::novo_id) {
        Ok(fatura) => {
            // continua no mesmo cartão e na mesma data; mostra o mês da fatura em que a compra caiu
            cc.set_desc(SharedString::new());
            cc.set_valor(SharedString::new());
            cc.set_parcelas("1".into());
            cc.set_cat(0);
            e.mes = fatura;
            servicos::fechar_form(ui);
            servicos::avisar(ui, &format!("💳 Compra lançada na fatura de {}", nome_mes(fatura)));
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

fn ao_adicionar_cartao(ui: &Principal, e: &mut AppEstado) {
    let cc = ui.global::<Cc>();
    let banco = usize::try_from(cc.get_banco()).unwrap_or(0);
    let f = NovoCartao {
        nome: cc.get_nome().into(),
        limite: cc.get_limite().into(),
        fecha: cc.get_fecha().into(),
        vence: cc.get_vence().into(),
        banco_id: banco.checked_sub(1).and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone()),
        bandeira: usize::try_from(cc.get_bandeira()).ok().and_then(|i| i.checked_sub(1)),
    };
    match adicionar_cartao(&mut e.dados, &f, crate::acesso::novo_id()) {
        Ok(()) => {
            for set in [Cc::set_nome, Cc::set_limite, Cc::set_fecha, Cc::set_vence] {
                set(&cc, SharedString::new());
            }
            cc.set_banco(0);
            cc.set_bandeira(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, "💳 Cartão adicionado");
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let cc = ui.global::<Cc>();
    cc.on_adicionar_compra(com(ui, estado, ao_adicionar_compra));
    cc.on_adicionar_cartao(com(ui, estado, ao_adicionar_cartao));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_mudar_bandeira(move |id, qual| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let Some(c) = e.dados.cartoes.iter_mut().find(|c| c.id.as_str() == id.as_str()) else { return };
        por_bandeira(c, usize::try_from(qual).ok());
        servicos::avisar(&ui, "💳 Bandeira atualizada");
        gravar(&ui, &mut e);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_filtrar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let cc = ui.global::<Cc>();
        cc.set_filtro(if cc.get_filtro() == id { SharedString::new() } else { id });
        mostrar(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_excluir_compra(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let pergunta = {
            let e = est.borrow();
            let Some(cp) = e.dados.compras.iter().find(|cp| cp.id == id) else { return };
            let vezes = if cp.parcelas > 1 { format!(" em {}x", cp.parcelas) } else { String::new() };
            format!("Excluir a compra “{}” ({}{vezes})? Todas as parcelas saem das faturas.", cp.desc, cp.valor)
        };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            excluir_compra(&mut e.dados, &id, crate::acesso::novo_id);
            gravar(&ui, &mut e);
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    cc.on_excluir_cartao(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        if let Some(motivo) = impedimento_cartao(&est.borrow().dados, &id) {
            servicos::avisar(&ui, &format!("⚠️ {motivo}"));
            return;
        }
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, "Excluir este cartão?", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.cartoes.retain(|c| c.id != id);
            gravar(&ui, &mut e);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn cartao_compra_parcelada_e_fatura() {
        let mut dados = Dados::default();
        let nc = NovoCartao {
            nome: "Nubank".into(),
            fecha: "5".into(),
            vence: "12".into(),
            limite: "1.000".into(),
            ..NovoCartao::default()
        };
        assert!(
            adicionar_cartao(&mut dados, &NovoCartao { vence: "32".into(), ..nc.clone() }, Id("x".into())).is_err()
        );
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        let mut n = 0;
        let mut ids = || {
            n += 1;
            Id(format!("n{n}"))
        };
        let sem = NovaCompra {
            desc: "TV".into(),
            valor: "300".into(),
            data: "10/12/2026".into(),
            parcelas: "3".into(),
            ..NovaCompra::default()
        };
        assert!(adicionar_compra(&mut dados, &sem, &mut ids).unwrap_err().starts_with("Cadastre um cartão"));
        let f = NovaCompra { cartao_id: Some(Id("c".into())), ..sem };
        // dia 10 é depois do fechamento (5): cai na fatura de janeiro
        assert_eq!(adicionar_compra(&mut dados, &f, &mut ids).unwrap(), AnoMes::new(2027, 1));
        let faturas: Vec<&str> = dados.contas.iter().map(|c| c.desc.as_str()).collect();
        assert_eq!(faturas, ["💳 Fatura Nubank (jan/27)", "💳 Fatura Nubank (fev/27)", "💳 Fatura Nubank (mar/27)"]);
        assert_eq!(dados.contas[0].venc, d("2027-01-12"));
        assert_eq!(limite_usado(&dados, &dados.cartoes[0]), Centavos(30_000));
        assert_eq!(
            impedimento_cartao(&dados, &Id("c".into())).unwrap(),
            "Este cartão tem 1 compra(s). Exclua as compras antes."
        );
        let compra = dados.compras[0].id.clone();
        excluir_compra(&mut dados, &compra, &mut ids);
        assert_eq!(dados.contas.len(), 0, "as faturas sem compras saem");
        assert_eq!(impedimento_cartao(&dados, &Id("c".into())), None);
    }

    #[test]
    fn bandeira_e_logo_do_cartao() {
        let mut dados = Dados::default();
        let nc = NovoCartao {
            nome: "Itaú Black".into(),
            fecha: "1".into(),
            vence: "8".into(),
            bandeira: Some(1),
            ..NovoCartao::default()
        };
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        // guardada pelo nome, e volta igual do arquivo
        let json = serde_json::to_value(&dados.cartoes[0]).unwrap();
        assert_eq!(json["bandeira"], "mastercard");
        dados.cartoes[0] = serde_json::from_value(json).unwrap();
        assert_eq!(bandeira(&dados.cartoes[0]), Some(1));
        por_bandeira(&mut dados.cartoes[0], None);
        assert_eq!(bandeira(&dados.cartoes[0]), None);
        assert_eq!(logo_cartao(&dados, &dados.cartoes[0]), logo_banco("Itaú"));
        dados.cartoes[0].nome = "Black".into();
        assert_eq!(logo_cartao(&dados, &dados.cartoes[0]), None);
    }

    #[test]
    fn cor_do_cartao() {
        let mut dados = Dados::default();
        let nc =
            NovoCartao { nome: "Nubank Roxinho".into(), fecha: "1".into(), vence: "8".into(), ..NovoCartao::default() };
        adicionar_cartao(&mut dados, &nc, Id("c".into())).unwrap();
        assert_eq!(cor_cartao(&dados, &dados.cartoes[0]), 0x82_0ad1, "o roxo do Nubank pelo nome");
        dados.cartoes[0].nome = "Black".into();
        assert_eq!(cor_cartao(&dados, &dados.cartoes[0]), 0x64_748b, "desconhecido e sem banco: cinza");
        assert_eq!(escura(0xff_ffff), Color::from_rgb_u8(140, 140, 140));
    }
}
