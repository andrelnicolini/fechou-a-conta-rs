//! Telas "Aplicações" e "Cofrinhos" (`renderAplic`): a mesma coleção `aplic`, separada pelo tipo "Caixinha".

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Aplicacao, Dados, Extras, Movimento};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use slint::{ComponentHandle, SharedString};

use super::comum::{com, gravar, modelo, nome_banco, opcoes};
use super::contas::ler_data;
use crate::estado::{AppEstado, Estado};
use crate::{Ap, LinhaAplic, LinhaMov, Principal, Resumo, servicos};

const CAIXINHA: &str = "Caixinha";
pub const TIPOS: [&str; 5] = ["CDB", "Tesouro Direto", "Poupança", "Fundo", "Outro"];

#[must_use]
pub fn saldo(a: &Aplicacao) -> Centavos {
    a.movs.iter().map(|m| m.valor).sum()
}

pub fn cofrinho(a: &Aplicacao) -> bool {
    a.tipo.as_deref() == Some(CAIXINHA)
}

/// "mm/aaaa" (ou "m/aa", ou "aaaa-mm").
#[must_use]
pub fn ler_mes(t: &str) -> Option<AnoMes> {
    let t = t.trim();
    let Some((m, a)) = t.split_once('/') else { return t.parse().ok() };
    let (mes, ano): (u32, i32) = (m.trim().parse().ok()?, a.trim().parse().ok()?);
    let ano = if a.trim().len() == 2 { 2000 + ano } else { ano };
    ((1..=12).contains(&mes) && (1000..10000).contains(&ano)).then(|| AnoMes::new(ano, mes))
}

/// "jun/27", como o original mostra o prazo.
fn mes_curto(m: AnoMes) -> String {
    format!("{}/{:02}", MESES[m.mes as usize - 1], m.ano.rem_euclid(100))
}

/// `planoMeta`: o texto e o nível (0 normal, 1 alcançada, 2 prazo vencido).
#[must_use]
pub fn plano(a: &Aplicacao, hoje: NaiveDate) -> (String, i32) {
    let Some(meta) = a.meta else { return (String::new(), 0) };
    let falta = meta - saldo(a);
    if falta.0 <= 0 {
        return ("🎉 Meta alcançada!".into(), 1);
    }
    let Some(prazo) = a.prazo else {
        return (format!("Faltam {falta}. Defina um prazo para saber quanto guardar por mês."), 0);
    };
    let meses = (prazo.ano - hoje.year()) * 12 + i32::try_from(prazo.mes).unwrap_or(0)
        - i32::try_from(hoje.month()).unwrap_or(0)
        + 1;
    if meses <= 0 {
        return (format!("O prazo ({}) passou: faltam {falta}.", mes_curto(prazo)), 2);
    }
    // arredonda os centavos como o round2 do original (meio para cima)
    let meses64 = i64::from(meses);
    let por_mes = Centavos((falta.0 * 2 + meses64) / (meses64 * 2));
    let n = if meses > 1 { format!("{meses} meses") } else { "1 mês".into() };
    (format!("Faltam {falta} · guarde {por_mes} por mês até {} ({n})", mes_curto(prazo)), 0)
}

/// O arco do anel até `p`% (de 0 a 100), começando no alto, em sentido horário, numa caixa de 64×64.
fn arco(p: f64) -> String {
    if p >= 100.0 {
        return "M 32 6 A 26 26 0 1 1 32 58 A 26 26 0 1 1 32 6".into();
    }
    if p <= 0.0 {
        return String::new();
    }
    let t = std::f64::consts::TAU * p / 100.0;
    format!("M 32 6 A 26 26 0 {} 1 {:.2} {:.2}", u8::from(p > 50.0), 32.0 + 26.0 * t.sin(), 32.0 - 26.0 * t.cos())
}

#[derive(Clone, Debug, Default)]
pub struct NovaAplic {
    pub nome: String,
    pub tipo: String,
    pub banco_id: Option<Id>,
    pub meta: String,
    pub prazo: String,
    pub inicial: String,
}

fn ler_opcional(t: &str, erro: &str) -> Result<Option<Centavos>, String> {
    if t.trim().is_empty() {
        return Ok(None);
    }
    Centavos::ler(t).map(|v| Some(v).filter(|v| v.0 > 0)).ok_or_else(|| erro.to_owned())
}

/// `aoEnviar("fAplic")`: devolve o aviso.
///
/// # Errors
/// Nome vazio, valor ou prazo que não dá para ler.
pub fn adicionar(d: &mut Dados, f: &NovaAplic, hoje: NaiveDate, id: Id) -> Result<&'static str, String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome.".into());
    }
    let meta = ler_opcional(&f.meta, "Escreva a meta como valor (ex.: 1.234,56).")?;
    let inicial = ler_opcional(&f.inicial, "Escreva o valor inicial como valor (ex.: 1.234,56).")?;
    let prazo =
        if f.prazo.trim().is_empty() { None } else { Some(ler_mes(&f.prazo).ok_or("Escreva o prazo como mm/aaaa.")?) };
    d.aplic.push(Aplicacao {
        id,
        nome: nome.to_owned(),
        tipo: Some(f.tipo.clone()),
        banco_id: f.banco_id.clone(),
        meta,
        prazo,
        movs: inicial.map(|v| Movimento { data: hoje, valor: v, extras: Extras::default() }).into_iter().collect(),
        extras: Extras::default(),
    });
    Ok(if f.tipo == CAIXINHA { "🐷 Cofrinho adicionado" } else { "📈 Aplicação adicionada" })
}

/// `mover`: aporte (`sinal` 1) ou resgate (-1) no dia `data` (dd/mm/aaaa).
///
/// # Errors
/// Valor zero ou ilegível, resgate maior que o saldo, ou data ilegível ou no futuro (o valor já entraria no saldo).
pub fn mover(
    d: &mut Dados,
    id: &Id,
    texto: &str,
    data: &str,
    sinal: i64,
    hoje: NaiveDate,
) -> Result<&'static str, String> {
    let Some(a) = d.aplic.iter_mut().find(|a| a.id == *id) else { return Err("Aplicação não encontrada.".into()) };
    let v = Centavos::ler(texto).filter(|v| v.0 > 0).ok_or("Informe um valor maior que zero.")?;
    if sinal < 0 && v > saldo(a) {
        return Err("O resgate é maior que o saldo da aplicação.".into());
    }
    let data = ler_data(data).ok_or("Escreva a data do movimento no formato dd/mm/aaaa.")?;
    if data > hoje {
        return Err("A data do movimento não pode ser depois de hoje.".into());
    }
    // na ordem das datas, para o histórico mostrar os mais novos em cima
    let pos = a.movs.iter().rposition(|m| m.data <= data).map_or(0, |p| p + 1);
    a.movs.insert(pos, Movimento { data, valor: Centavos(sinal * v.0), extras: Extras::default() });
    Ok(if sinal > 0 { "➕ Aporte registrado" } else { "➖ Resgate registrado" })
}

/// O `change` da meta e do prazo no cartão. Devolve o nome se mudou.
///
/// # Errors
/// Prazo que não dá para ler.
pub fn mudar(d: &mut Dados, id: &Id, campo: &str, texto: &str) -> Result<Option<String>, String> {
    let Some(a) = d.aplic.iter_mut().find(|a| a.id == *id) else { return Ok(None) };
    let antes = (a.meta, a.prazo);
    if campo == "meta" {
        // como o original: meta ilegível ou zero vira "sem meta"
        a.meta = Centavos::ler(texto).filter(|v| v.0 > 0);
    } else {
        a.prazo =
            if texto.trim().is_empty() { None } else { Some(ler_mes(texto).ok_or("Escreva o prazo como mm/aaaa.")?) };
    }
    Ok(((a.meta, a.prazo) != antes).then(|| a.nome.clone()))
}

fn linha(d: &Dados, a: &Aplicacao, hoje: NaiveDate) -> LinhaAplic {
    let s = saldo(a);
    // percentual inteiro, como o Math.floor do original
    let pct = a.meta.map(|m| i32::try_from((s.0.saturating_mul(100) / m.0.max(1)).clamp(0, 100)).unwrap_or(0));
    let alcancou = pct.is_some_and(|p| p >= 100);
    let (txt_plano, nivel) = if alcancou { (String::new(), 0) } else { plano(a, hoje) };
    let tipo = if cofrinho(a) { "Cofrinho" } else { a.tipo.as_deref().unwrap_or("") };
    LinhaAplic {
        id: a.id.as_str().into(),
        nome: a.nome.as_str().into(),
        sub: format!("{tipo} · {}", nome_banco(d, a.banco_id.as_ref())).into(),
        saldo: s.to_string().into(),
        meta_txt: match (a.meta, alcancou) {
            (None, _) => "sem meta".into(),
            (Some(m), true) => format!("🎯 meta de {m} alcançada"),
            (Some(m), false) => format!("de {m}{}", a.prazo.map_or_default(|p| format!(" até {}", mes_curto(p)))),
        }
        .into(),
        alcancou,
        arco: pct.map_or_default(|p| arco(f64::from(p))).into(),
        centro: pct.map_or_else(|| if cofrinho(a) { "🐷".into() } else { "📈".into() }, |p| format!("{p}%")).into(),
        plano: txt_plano.into(),
        plano_nivel: nivel,
        meta: a.meta.map_or_default(Centavos::numero).into(),
        prazo: a.prazo.map_or_default(|p| format!("{:02}/{}", p.mes, p.ano)).into(),
        movs: modelo(
            a.movs
                .iter()
                .rev()
                .map(|m| LinhaMov {
                    texto: format!("{} ·", data_br(m.data, "%d/%m/%Y")).into(),
                    valor: m.valor.to_string().into(),
                    neg: m.valor.0 < 0,
                })
                .collect(),
        ),
    }
}

fn eh_cofre(e: &AppEstado) -> bool {
    e.vis.starts_with("cofrinhos")
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let (d, cofre) = (&e.dados, eh_cofre(e));
    let ap = ui.global::<Ap>();
    let lista: Vec<&Aplicacao> = d.aplic.iter().filter(|a| cofrinho(a) == cofre).collect();
    let total: Centavos = lista.iter().map(|a| saldo(a)).sum();
    let com_meta: Vec<&&Aplicacao> = lista.iter().filter(|a| a.meta.is_some()).collect();
    let mut cards = vec![Resumo {
        rotulo: if cofre { "Total nos cofrinhos" } else { "Total em aplicações" }.into(),
        valor: total.to_string().into(),
        detalhe: format!("{} cadastrado(s)", lista.len()).into(),
        dinheiro: true,
        ..Resumo::default()
    }];
    if !com_meta.is_empty() {
        let feitas = com_meta.iter().filter(|a| a.meta.is_some_and(|m| saldo(a) >= m)).count();
        cards.push(Resumo {
            rotulo: "Metas".into(),
            valor: format!("{feitas} de {} alcançada(s)", com_meta.len()).into(),
            detalhe: SharedString::new(),
            dinheiro: false,
            ..Resumo::default()
        });
    }
    cards.push(Resumo {
        rotulo: "Total geral (cofrinhos + aplicações)".into(),
        valor: d.aplic.iter().map(saldo).sum::<Centavos>().to_string().into(),
        detalhe: SharedString::new(),
        dinheiro: true,
        ..Resumo::default()
    });
    ap.set_cards(modelo(cards));
    ap.set_cofre(cofre);
    ap.set_hoje(data_br(e.hoje, "%d/%m/%Y").into());
    ap.set_bancos(opcoes(
        std::iter::once("—".into()).chain(bancos_ativos(d).map(|b| b.nome.as_str().into())).collect(),
    ));
    ap.set_linhas(modelo(lista.into_iter().map(|a| linha(d, a, e.hoje)).collect()));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let ap = ui.global::<Ap>();
    let banco = usize::try_from(ap.get_banco()).unwrap_or(0);
    let f = NovaAplic {
        nome: ap.get_nome().into(),
        tipo: if eh_cofre(e) { CAIXINHA } else { TIPOS[usize::try_from(ap.get_tipo()).unwrap_or(0).min(4)] }.into(),
        banco_id: banco.checked_sub(1).and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone()),
        meta: ap.get_meta().into(),
        prazo: ap.get_prazo().into(),
        inicial: ap.get_inicial().into(),
    };
    match adicionar(&mut e.dados, &f, e.hoje, crate::acesso::novo_id()) {
        Ok(aviso) => {
            for set in [Ap::set_nome, Ap::set_meta, Ap::set_prazo, Ap::set_inicial] {
                set(&ap, SharedString::new());
            }
            ap.set_banco(0);
            servicos::fechar_form(ui);
            servicos::avisar(ui, aviso);
            gravar(ui, e);
        }
        Err(erro) => servicos::erro_form(ui, &erro),
    }
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    let ap = ui.global::<Ap>();
    ap.on_adicionar(com(ui, estado, ao_adicionar));
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_mover(move |id, texto, data, sinal| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let hoje = e.hoje;
        match mover(&mut e.dados, &Id(id.to_string()), &texto, &data, i64::from(sinal), hoje) {
            Ok(aviso) => {
                servicos::avisar(&ui, aviso);
                gravar(&ui, &mut e);
            }
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ {erro}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_mudar(move |id, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        match mudar(&mut e.dados, &Id(id.to_string()), &campo, &texto) {
            Ok(Some(nome)) => {
                servicos::avisar(&ui, &format!("🎯 Meta de {nome} atualizada"));
                gravar(&ui, &mut e);
            }
            Ok(None) => mostrar(&ui, &e),
            Err(erro) => {
                servicos::avisar(&ui, &format!("⚠️ {erro}"));
                mostrar(&ui, &e);
            }
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        servicos::confirmar(&ui, "Excluir esta aplicação e todo o seu histórico de movimentos?", move || {
            let Some(ui) = fraca.upgrade() else { return };
            let mut e = est.borrow_mut();
            e.dados.aplic.retain(|a| a.id.as_str() != id.as_str());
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
    fn le_o_mes_do_prazo() {
        assert_eq!(ler_mes("06/2027"), Some(AnoMes::new(2027, 6)));
        assert_eq!(ler_mes("6/27"), Some(AnoMes::new(2027, 6)));
        assert_eq!(ler_mes("2027-06"), Some(AnoMes::new(2027, 6)));
        assert_eq!(ler_mes("13/2027"), None);
        assert_eq!(ler_mes("junho"), None);
    }

    #[test]
    fn cofrinho_aportes_resgates_e_plano() {
        let hoje = d("2026-12-22");
        let mut dados = Dados::default();
        let f = NovaAplic {
            nome: "Viagem".into(),
            tipo: CAIXINHA.into(),
            meta: "1.200,00".into(),
            prazo: "05/2027".into(),
            inicial: "200".into(),
            ..NovaAplic::default()
        };
        assert_eq!(adicionar(&mut dados, &f, hoje, Id("a".into())).unwrap(), "🐷 Cofrinho adicionado");
        assert!(adicionar(&mut dados, &NovaAplic { prazo: "maio".into(), ..f.clone() }, hoje, Id("x".into())).is_err());
        let a = Id("a".into());
        assert_eq!(saldo(&dados.aplic[0]), Centavos(20_000));
        // dez a mai: 6 meses para os R$ 1.000,00 que faltam
        assert_eq!(
            plano(&dados.aplic[0], hoje).0,
            "Faltam R$\u{a0}1.000,00 · guarde R$\u{a0}166,67 por mês até mai/27 (6 meses)"
        );
        assert_eq!(
            mover(&mut dados, &a, "300", "22/12/2026", -1, hoje).unwrap_err(),
            "O resgate é maior que o saldo da aplicação."
        );
        assert_eq!(mover(&mut dados, &a, "0", "22/12/2026", 1, hoje).unwrap_err(), "Informe um valor maior que zero.");
        mover(&mut dados, &a, "1.000,00", "22/12/2026", 1, hoje).unwrap();
        assert_eq!(plano(&dados.aplic[0], hoje), ("🎉 Meta alcançada!".into(), 1));
        for ruim in ["", "10/12/26", "31/02/2026", "23/12/2026"] {
            assert!(mover(&mut dados, &a, "50", ruim, -1, hoje).is_err(), "{ruim}");
        }
        mover(&mut dados, &a, "50", "05/12/2026", -1, hoje).unwrap();
        assert_eq!(dados.aplic[0].movs[0].data, d("2026-12-05"), "o mais antigo vai para o começo do histórico");
        assert_eq!(saldo(&dados.aplic[0]), Centavos(115_000));
        assert_eq!(mudar(&mut dados, &a, "prazo", "11/2026").unwrap().as_deref(), Some("Viagem"));
        assert_eq!(plano(&dados.aplic[0], hoje), ("O prazo (nov/26) passou: faltam R$\u{a0}50,00.".into(), 2));
        assert_eq!(mudar(&mut dados, &a, "meta", "abc").unwrap().as_deref(), Some("Viagem"), "ilegível vira sem meta");
        assert_eq!(dados.aplic[0].meta, None);
        assert_eq!(mudar(&mut dados, &a, "meta", "").unwrap(), None, "já estava sem meta");
    }

    #[test]
    fn arco_do_anel() {
        assert_eq!(arco(0.0), "");
        assert_eq!(arco(25.0), "M 32 6 A 26 26 0 0 1 58.00 32.00");
        assert_eq!(arco(75.0), "M 32 6 A 26 26 0 1 1 6.00 32.00");
    }
}
