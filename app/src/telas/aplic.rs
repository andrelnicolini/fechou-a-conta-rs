//! Tela "Aplicações" (`renderAplic`): cofrinhos e investimentos juntos, diferentes só no tipo.

use chrono::{Datelike, NaiveDate};
use fc_core::data::{AnoMes, MESES, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Aplicacao, Dados, Extras, Movimento, SaldoMes};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::aplicado::{Outra, dobradas, juntar, recusar};
use fc_core::regras::conciliacao::saldo_real;
use slint::{ComponentHandle, SharedString};

use super::comum::{self, com, gravar, modelo, nome_banco, opcoes};
use super::contas::ler_data;
use crate::estado::{AppEstado, Estado};
use crate::{Ap, LinhaAplic, LinhaMov, Principal, Resumo, servicos};

/// O cofrinho, como o original (e o tablet) guarda o tipo.
const CAIXINHA: &str = "Caixinha";
pub const TIPOS: [&str; 6] = ["CDB", CAIXINHA, "Fundo", "Outro", "Poupança", "Tesouro Direto"];

/// O desenho escolhido no cadastro ou o do tipo.
pub fn icone(a: &Aplicacao) -> &str {
    let padrao = if cofrinho(a) { "🐷" } else { "📈" };
    a.extras.get("icone").and_then(serde_json::Value::as_str).filter(|x| !x.is_empty()).unwrap_or(padrao)
}

/// O tipo como aparece na tela.
pub fn rotulo(tipo: &str) -> &str {
    if tipo == CAIXINHA { "Cofrinho" } else { tipo }
}

#[must_use]
pub fn saldo(a: &Aplicacao) -> Centavos {
    a.movs.iter().map(|m| m.valor).sum()
}

/// Saldo no fim do dia `ate`.
#[must_use]
pub fn saldo_em(a: &Aplicacao, ate: NaiveDate) -> Centavos {
    a.movs.iter().filter(|m| m.data <= ate).map(|m| m.valor).sum()
}

fn cofrinho(a: &Aplicacao) -> bool {
    a.tipo.as_deref() == Some(CAIXINHA)
}

/// Põe o movimento na ordem das datas, para o histórico mostrar os mais novos em cima.
fn inserir(a: &mut Aplicacao, m: Movimento) {
    let pos = a.movs.iter().rposition(|x| x.data <= m.data).map_or(0, |p| p + 1);
    a.movs.insert(pos, m);
}

/// Lança `dif` como rendimento do dia `data`, sem mexer na conta do banco. O rendimento que já houver nesse dia é
/// corrigido, para errar e digitar de novo não deixar dois no histórico.
pub fn render(a: &mut Aplicacao, dif: Centavos, data: NaiveDate) {
    let Some(i) = a.movs.iter().position(|m| m.data == data && m.rendimento()) else {
        let mut extras = Extras::default();
        extras.insert("rend".into(), true.into());
        return inserir(a, Movimento { data, valor: dif, extras });
    };
    a.movs[i].valor += dif;
    if a.movs[i].valor.0 == 0 {
        a.movs.remove(i);
    }
}

/// O rendimento lançado nesse dia (zero se não há).
#[must_use]
pub fn rendeu_em(a: &Aplicacao, dia: NaiveDate) -> Centavos {
    a.movs.iter().filter(|m| m.data == dia && m.rendimento()).map(|m| m.valor).sum()
}

/// O saldo digitado: a diferença vira rendimento de hoje. `Ok(false)` = já era esse.
///
/// # Errors
/// Texto que não é valor, ou saldo negativo.
pub fn mudar_saldo(a: &mut Aplicacao, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
    let novo = Centavos::ler(texto).filter(|v| v.0 >= 0).ok_or("Escreva o saldo como valor (ex.: 1.234,56).")?;
    let dif = novo - saldo(a);
    if dif.0 != 0 {
        render(a, dif, hoje);
    }
    Ok(dif.0 != 0)
}

fn ler_abertura(texto: &str, hoje: NaiveDate) -> Result<NaiveDate, String> {
    let data = ler_data(texto).ok_or("A abertura deve ser uma data (dd/mm/aaaa).")?;
    if data > hoje { Err("A abertura não pode ser depois de hoje.".into()) } else { Ok(data) }
}

fn guardar_abertura(a: &mut Aplicacao, data: NaiveDate) {
    a.extras.insert("abertura".into(), data.to_string().into());
}

/// Muda a data de abertura; o valor inicial (lançado no dia da abertura) vai junto. `Ok(false)` = já era essa.
///
/// # Errors
/// Data ilegível, no futuro ou depois de outro movimento.
pub fn mudar_abertura(a: &mut Aplicacao, texto: &str, hoje: NaiveDate) -> Result<bool, String> {
    let antes = a.abertura();
    if antes.is_none() && texto.trim().is_empty() {
        return Ok(false);
    }
    let nova = ler_abertura(texto, hoje)?;
    if antes == Some(nova) {
        return Ok(false);
    }
    let inicial = a.movs.iter().position(|m| Some(m.data) == antes && !m.rendimento());
    let outros = a.movs.iter().enumerate().filter(|(i, _)| Some(*i) != inicial).map(|(_, m)| m.data).min();
    if let Some(x) = outros.filter(|x| *x < nova) {
        return Err(format!("A abertura não pode ser depois do movimento de {}.", comum::dia(x)));
    }
    if let Some(i) = inicial {
        let m = a.movs.remove(i);
        a.movs.insert(0, Movimento { data: nova, ..m });
    }
    guardar_abertura(a, nova);
    Ok(true)
}

/// O menor saldo da aplicação de `dia` em diante.
fn menor_saldo_desde(a: &Aplicacao, dia: NaiveDate) -> Centavos {
    let dias = a.movs.iter().map(|m| m.data).filter(|x| *x > dia);
    dias.chain([dia]).map(|x| saldo_em(a, x)).min().unwrap_or_default()
}

/// Um aporte ou resgate de `v` que faltava (ou, com o sinal trocado, sobrava) no dia `data`. O saldo digitado depois
/// desse dia já tinha esse dinheiro, que entrou como rendimento: sai dele. Sem um rendimento que o explique, vai para
/// os saldos de fim de mês já digitados; senão apareceria como rendimento, negativo num mês e positivo no outro.
/// Devolve o dia do rendimento corrigido.
fn acertar(d: &mut Dados, id: &Id, data: NaiveDate, v: Centavos, hoje: NaiveDate) -> Option<NaiveDate> {
    let a = d.aplic.iter_mut().find(|a| a.id == *id)?;
    let depois = |x: NaiveDate| x > data || (x == data && data < hoje);
    let explica = a
        .movs
        .iter()
        .find(|m| m.rendimento() && depois(m.data))
        .filter(|m| (m.valor.0 < 0) == (v.0 < 0) && m.valor.abs() >= v.abs())
        .map(|m| m.data);
    if let Some(dia) = explica {
        render(a, -v, dia);
    } else {
        somar_nos_fins(&mut d.saldos, id, data, v);
    }
    explica
}

/// Soma `v` aos saldos de fim de mês digitados de `data` em diante.
fn somar_nos_fins(saldos: &mut [SaldoMes], id: &Id, data: NaiveDate, v: Centavos) {
    for s in saldos.iter_mut().filter(|s| s.referencia == *id && s.mes >= AnoMes::de(data)) {
        s.fim = s.fim.map(|f| f + v);
    }
}

/// Apaga um movimento lançado errado.
///
/// # Errors
/// Sem ele o saldo ficaria negativo, hoje ou num dia que já passou (e nada muda).
pub fn excluir_mov(d: &mut Dados, id: &Id, i: usize, hoje: NaiveDate) -> Result<(), String> {
    let Some(p) = d.aplic.iter().position(|a| a.id == *id && i < a.movs.len()) else { return Ok(()) };
    let antes = (d.aplic[p].clone(), d.saldos.clone());
    let m = d.aplic[p].movs.remove(i);
    if m.rendimento() {
        somar_nos_fins(&mut d.saldos, id, m.data, -m.valor);
    } else {
        acertar(d, id, m.data, -m.valor, hoje);
    }
    if menor_saldo_desde(&d.aplic[p], m.data).0 < 0 {
        (d.aplic[p], d.saldos) = antes;
        return Err("Sem este movimento o saldo ficaria negativo: apague antes o resgate.".into());
    }
    Ok(())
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
    /// dd/mm/aaaa; vazio = hoje.
    pub abertura: String,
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
/// Nome vazio, valor, prazo ou abertura que não dá para ler, ou abertura no futuro.
pub fn adicionar(d: &mut Dados, f: &NovaAplic, hoje: NaiveDate, id: Id) -> Result<&'static str, String> {
    let nome = f.nome.trim();
    if nome.is_empty() {
        return Err("Escreva o nome.".into());
    }
    let meta = ler_opcional(&f.meta, "Escreva a meta como valor (ex.: 1.234,56).")?;
    let inicial = ler_opcional(&f.inicial, "Escreva o valor inicial como valor (ex.: 1.234,56).")?;
    let prazo =
        if f.prazo.trim().is_empty() { None } else { Some(ler_mes(&f.prazo).ok_or("Escreva o prazo como mm/aaaa.")?) };
    let abertura = if f.abertura.trim().is_empty() { hoje } else { ler_abertura(&f.abertura, hoje)? };
    let mut a = Aplicacao {
        id,
        nome: nome.to_owned(),
        tipo: Some(f.tipo.clone()),
        banco_id: f.banco_id.clone(),
        meta,
        prazo,
        movs: inicial.map(|v| Movimento { data: abertura, valor: v, extras: Extras::default() }).into_iter().collect(),
        extras: Extras::default(),
    };
    guardar_abertura(&mut a, abertura);
    d.aplic.push(a);
    Ok(if f.tipo == CAIXINHA { "🐷 Cofrinho adicionado" } else { "📈 Aplicação adicionada" })
}

/// `mover`: aporte (`sinal` 1) ou resgate (-1) no dia `data` (dd/mm/aaaa). Devolve o aviso.
///
/// # Errors
/// Valor zero ou ilegível, resgate maior que o saldo (nesse dia ou depois dele), ou data ilegível ou no futuro (o valor
/// já entraria no saldo).
pub fn mover(d: &mut Dados, id: &Id, texto: &str, data: &str, sinal: i64, hoje: NaiveDate) -> Result<String, String> {
    let Some(p) = d.aplic.iter().position(|a| a.id == *id) else { return Err("Aplicação não encontrada.".into()) };
    let v = Centavos::ler(texto).filter(|v| v.0 > 0).ok_or("Informe um valor maior que zero.")?;
    let data = ler_data(data).ok_or("Escreva a data do movimento no formato dd/mm/aaaa.")?;
    if data > hoje {
        return Err("A data do movimento não pode ser depois de hoje.".into());
    }
    let v = Centavos(sinal * v.0);
    let antes = (d.aplic[p].clone(), d.saldos.clone());
    inserir(&mut d.aplic[p], Movimento { data, valor: v, extras: Extras::default() });
    let explicado = acertar(d, id, data, v, hoje);
    if menor_saldo_desde(&d.aplic[p], data).0 < 0 {
        (d.aplic[p], d.saldos) = antes;
        return Err("O resgate é maior que o saldo da aplicação.".into());
    }
    let feito = if sinal > 0 { "➕ Aporte registrado" } else { "➖ Resgate registrado" };
    Ok(explicado.map_or_else(
        || feito.to_owned(),
        |x| {
            format!(
                "{feito}. O saldo digitado em {} já tinha esse dinheiro: ele saiu do rendimento.",
                x.format("%d/%m")
            )
        },
    ))
}

/// O `change` da meta e do prazo no cartão. Devolve o nome se mudou.
///
/// # Errors
/// Meta ou prazo que não dá para ler.
pub fn mudar(d: &mut Dados, id: &Id, campo: &str, texto: &str) -> Result<Option<String>, String> {
    let Some(a) = d.aplic.iter_mut().find(|a| a.id == *id) else { return Ok(None) };
    let antes = (a.meta, a.prazo);
    if campo == "meta" {
        a.meta = match texto.trim() {
            "" => None,
            t => Some(Centavos::ler(t).ok_or("Escreva a meta como valor (ex.: 1.234,56).")?).filter(|v| v.0 > 0),
        };
    } else {
        a.prazo =
            if texto.trim().is_empty() { None } else { Some(ler_mes(texto).ok_or("Escreva o prazo como mm/aaaa.")?) };
    }
    Ok(((a.meta, a.prazo) != antes).then(|| a.nome.clone()))
}

/// O que perguntar antes de excluir a aplicação: os aportes e resgates dela somem também da conta do banco.
fn pergunta_excluir(d: &Dados, id: &Id, hoje: NaiveDate) -> String {
    let base = "Excluir esta aplicação e todo o seu histórico de movimentos?";
    let banco = d.aplic.iter().find(|a| a.id == *id).and_then(|a| a.banco_id.as_ref());
    let Some(b) = d.bancos.iter().find(|b| Some(&b.id) == banco) else { return base.into() };
    let mut sem = d.clone();
    sem.aplic.retain(|a| a.id != *id);
    let (antes, depois) = (saldo_real(d, b, hoje, hoje), saldo_real(&sem, b, hoje, hoje));
    if antes == depois {
        return base.into();
    }
    format!("{base} Os aportes e resgates dela somem também de {}: o saldo passa de {antes} para {depois}.", b.nome)
}

/// `ate`: o dia do saldo à mostra (hoje ou o fim do mês do topo).
fn linha(d: &Dados, a: &Aplicacao, ate: NaiveDate, hoje: NaiveDate) -> LinhaAplic {
    let s = saldo_em(a, ate);
    // percentual inteiro, como o Math.floor do original
    let pct = a.meta.map(|m| i32::try_from((s.0.saturating_mul(100) / m.0.max(1)).clamp(0, 100)).unwrap_or(0));
    let alcancou = pct.is_some_and(|p| p >= 100);
    let (txt_plano, nivel) = if alcancou || ate < hoje { (String::new(), 0) } else { plano(a, hoje) };
    let tipo = rotulo(a.tipo.as_deref().unwrap_or(""));
    LinhaAplic {
        id: a.id.as_str().into(),
        nome: a.nome.as_str().into(),
        sub: format!("{tipo} · {}", nome_banco(d, a.banco_id.as_ref())).into(),
        saldo: s.to_string().into(),
        // o campo de corrigir é sempre o saldo de hoje
        saldo_num: saldo(a).numero().into(),
        abertura: a.abertura().map_or_default(|x| data_br(x, "%d/%m/%Y")).into(),
        meta_txt: match (a.meta, alcancou) {
            (None, _) => "sem meta".into(),
            (Some(m), true) => format!("🎯 meta de {m} alcançada"),
            (Some(m), false) => format!("de {m}{}", a.prazo.map_or_default(|p| format!(" até {}", mes_curto(p)))),
        }
        .into(),
        alcancou,
        arco: pct.map_or_default(|p| arco(f64::from(p))).into(),
        // com a meta no anel, o ícone vai para junto do nome
        icone: if pct.is_some() { icone(a).into() } else { SharedString::new() },
        centro: pct.map_or_else(|| icone(a).to_owned(), |p| format!("{p}%")).into(),
        plano: txt_plano.into(),
        plano_nivel: nivel,
        meta: a.meta.map_or_default(Centavos::numero).into(),
        prazo: a.prazo.map_or_default(|p| format!("{:02}/{}", p.mes, p.ano)).into(),
        movs: modelo(
            a.movs
                .iter()
                .enumerate()
                .rev()
                .map(|(i, m)| LinhaMov {
                    i: i32::try_from(i).unwrap_or(-1),
                    texto: format!(
                        "{} · {}",
                        comum::dia_curto(m.data),
                        match m.valor.0 {
                            _ if m.rendimento() => "rendimento",
                            ..0 => "resgate",
                            _ => "aporte",
                        }
                    )
                    .into(),
                    valor: m.valor.to_string().into(),
                    neg: m.valor.0 < 0,
                })
                .collect(),
        ),
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ap = ui.global::<Ap>();
    let ate = super::bancos::ate_quando(e.mes, e.hoje);
    let com_meta: Vec<&Aplicacao> = d.aplic.iter().filter(|a| a.meta.is_some()).collect();
    let mut cards = vec![Resumo {
        rotulo: "Total em aplicações".into(),
        valor: d.aplic.iter().map(|a| saldo_em(a, ate)).sum::<Centavos>().to_string().into(),
        detalhe: format!("{} cadastrada(s) · em {}", d.aplic.len(), comum::dia(ate)).into(),
        dinheiro: true,
        ..Resumo::default()
    }];
    let do_mes = |quais: fn(&Movimento) -> bool| -> Centavos {
        let movs = d.aplic.iter().flat_map(|a| &a.movs);
        movs.filter(|m| AnoMes::de(m.data) == e.mes && quais(m)).map(|m| m.valor).sum()
    };
    let movimento = |rotulo: &str, valor: Centavos| Resumo {
        rotulo: rotulo.into(),
        valor: valor.to_string().into(),
        detalhe: format!("em {}", e.rotulo_mes()).into(),
        dinheiro: true,
        ..Resumo::default()
    };
    cards.push(movimento("Guardei", do_mes(|m| m.valor.0 > 0 && !m.rendimento())));
    cards.push(movimento("Resgatei", do_mes(|m| m.valor.0 < 0 && !m.rendimento()).abs()));
    cards.push(movimento("Rendeu", do_mes(Movimento::rendimento)));
    if !com_meta.is_empty() {
        let feitas = com_meta.iter().filter(|a| a.meta.is_some_and(|m| saldo_em(a, ate) >= m)).count();
        cards.push(Resumo {
            rotulo: "Metas".into(),
            valor: format!("{feitas} de {} alcançada(s)", com_meta.len()).into(),
            detalhe: SharedString::new(),
            dinheiro: false,
            ..Resumo::default()
        });
    }
    ap.set_cards(modelo(cards));
    let hoje = SharedString::from(data_br(e.hoje, "%d/%m/%Y"));
    if ap.get_abertura().is_empty() {
        ap.set_abertura(hoje.clone());
    }
    ap.set_hoje(hoje);
    ap.set_dobradas(aviso_dobradas(d).into());
    ap.set_tipos(opcoes(TIPOS.iter().map(|t| rotulo(t).into()).collect()));
    ap.set_bancos(opcoes(
        std::iter::once("—".into()).chain(bancos_ativos(d).map(|b| b.nome.as_str().into())).collect(),
    ));
    ap.set_linhas(modelo(d.aplic.iter().map(|a| linha(d, a, ate, e.hoje)).collect()));
}

fn ao_adicionar(ui: &Principal, e: &mut AppEstado) {
    let ap = ui.global::<Ap>();
    let banco = usize::try_from(ap.get_banco()).unwrap_or(0);
    let f = NovaAplic {
        nome: ap.get_nome().into(),
        tipo: super::comum::pegar(&TIPOS, ap.get_tipo()).into(),
        banco_id: banco.checked_sub(1).and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone()),
        meta: ap.get_meta().into(),
        prazo: ap.get_prazo().into(),
        abertura: ap.get_abertura().into(),
        inicial: ap.get_inicial().into(),
    };
    match adicionar(&mut e.dados, &f, e.hoje, crate::acesso::novo_id()) {
        Ok(aviso) => {
            for set in [Ap::set_nome, Ap::set_meta, Ap::set_prazo, Ap::set_abertura, Ap::set_inicial] {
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

/// "2 movimentos parecem…", para a tela e o Dashboard; vazio se não há nenhum.
pub fn aviso_dobradas(d: &Dados) -> String {
    match dobradas(d).len() {
        0 => String::new(),
        1 => "1 aplicação ou resgate parece estar lançado duas vezes".into(),
        n => format!("{n} aplicações ou resgates parecem estar lançados duas vezes"),
    }
}

/// Fica uma vez só cada uma. Devolve quantas acertou.
fn juntar_todas(d: &mut Dados, hoje: NaiveDate) -> usize {
    let mut n = 0;
    // uma de cada vez: tirar um movimento muda a posição dos outros
    while let Some(x) = dobradas(d).into_iter().next() {
        if x.outra != Outra::Movimento {
            juntar(d, &x);
        } else if excluir_mov(d, &x.aplic, x.mov, hoje).is_err() {
            recusar(d, &x);
            continue;
        }
        n += 1;
    }
    n
}

/// Pergunta se são mesmo a mesma aplicação duas vezes.
pub fn conferir(ui: &Principal, estado: &Estado) {
    const CABEM: usize = 10;
    // outra pergunta já está na tela; o Dashboard continua avisando
    if ui.get_confirmar_visivel() {
        return;
    }
    let texto = {
        let e = estado.borrow();
        let l = dobradas(&e.dados);
        if l.is_empty() {
            return;
        }
        let mut linhas: Vec<String> = l
            .iter()
            .take(CABEM)
            .map(|x| {
                let nome = e.dados.aplic.iter().find(|a| a.id == x.aplic).map_or("", |a| a.nome.as_str());
                let valor = if e.discreto { String::new() } else { format!(" · {}", x.valor) };
                let onde = match x.outra {
                    Outra::Gasto(_) => "também como gasto",
                    Outra::Entrada(_) => "também como entrada",
                    Outra::Movimento => "já veio no extrato",
                };
                format!("• {}{valor} · {nome} ({onde}: “{}”)", comum::dia_curto(x.dia), x.texto)
            })
            .collect();
        if l.len() > CABEM {
            linhas.push(format!("• e mais {}", l.len() - CABEM));
        }
        format!(
            "É o mesmo dinheiro lançado duas vezes?\n\n{}\n\nSe for, fica só o da aplicação, e o saldo do banco deixa de contar em dobro.",
            linhas.join("\n")
        )
    };
    let (fraca, est) = (ui.as_weak(), estado.clone());
    let (fraca2, est2) = (ui.as_weak(), estado.clone());
    servicos::escolher(
        ui,
        &texto,
        ("Sim, é o mesmo", move || {
            let Some(ui) = fraca.upgrade() else { return };
            comum::com_desfazer(&ui, &est, |d, hoje| {
                let n = juntar_todas(d, hoje);
                Some(format!("📈 {n} acertado(s): agora conta(m) uma vez só"))
            });
        }),
        ("São diferentes", move || {
            let Some(ui) = fraca2.upgrade() else { return };
            comum::com_desfazer(&ui, &est2, |d, _| {
                for x in dobradas(d) {
                    recusar(d, &x);
                }
                Some("Ficou como estava. Não pergunto mais por essa(s).".into())
            });
        }),
    );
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
                servicos::avisar(&ui, &aviso);
                gravar(&ui, &mut e);
                drop(e);
                conferir(&ui, &est);
            }
            Err(erro) => servicos::avisar(&ui, &format!("⚠️ {erro}")),
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_conferir(move || {
        if let Some(ui) = fraca.upgrade() {
            conferir(&ui, &est);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_mudar(move |id, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let (id, hoje) = (Id(id.to_string()), e.hoje);
        let r = match campo.as_str() {
            "saldo" | "abertura" => {
                let Some(a) = e.dados.aplic.iter_mut().find(|a| a.id == id) else { return };
                if campo == "saldo" {
                    mudar_saldo(a, &texto, hoje)
                        .map(|m| m.then_some("📈 Saldo corrigido: a diferença entrou como rendimento"))
                } else {
                    mudar_abertura(a, &texto, hoje).map(|m| m.then_some("📅 Data de abertura atualizada"))
                }
            }
            _ => mudar(&mut e.dados, &id, &campo, &texto).map(|m| m.map(|_| "🎯 Meta atualizada")),
        };
        match r {
            Ok(Some(aviso)) => {
                servicos::avisar(&ui, aviso);
                gravar(&ui, &mut e);
            }
            // nada mudou: redesenhar tiraria o cursor do campo em que a pessoa acabou de clicar
            Ok(None) => {}
            Err(erro) => {
                servicos::avisar(&ui, &format!("⚠️ {erro}"));
                mostrar(&ui, &e);
            }
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_excluir_mov(move |id, i| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        super::comum::confirmar_exclusao(
            &ui,
            "Excluir este movimento? O saldo da aplicação muda junto.",
            move || {
                let Some(ui) = fraca.upgrade() else { return };
                let mut e = est.borrow_mut();
                let hoje = e.hoje;
                match excluir_mov(&mut e.dados, &Id(id.to_string()), usize::try_from(i).unwrap_or(usize::MAX), hoje) {
                    Ok(()) => gravar(&ui, &mut e),
                    Err(erro) => servicos::avisar(&ui, &format!("⚠️ {erro}")),
                }
            },
        );
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ap.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let (fraca, est) = (ui.as_weak(), est.clone());
        let pergunta = pergunta_excluir(&est.borrow().dados, &Id(id.to_string()), est.borrow().hoje);
        super::comum::confirmar_exclusao(&ui, &pergunta, move || {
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
        assert!(mover(&mut dados, &a, "50", "05/12/2026", -1, hoje).is_err(), "nesse dia ainda não havia dinheiro");
        mover(&mut dados, &a, "50", "05/12/2026", 1, hoje).unwrap();
        assert_eq!(dados.aplic[0].movs[0].data, d("2026-12-05"), "o mais antigo vai para o começo do histórico");
        mover(&mut dados, &a, "100", "22/12/2026", -1, hoje).unwrap();
        assert_eq!(saldo(&dados.aplic[0]), Centavos(115_000));
        assert_eq!(mudar(&mut dados, &a, "prazo", "11/2026").unwrap().as_deref(), Some("Viagem"));
        assert_eq!(plano(&dados.aplic[0], hoje), ("O prazo (nov/26) passou: faltam R$\u{a0}50,00.".into(), 2));
        let meta = dados.aplic[0].meta;
        assert!(meta.is_some() && mudar(&mut dados, &a, "meta", "abc").is_err(), "ilegível avisa");
        assert_eq!(dados.aplic[0].meta, meta, "e não apaga a meta");
        assert_eq!(mudar(&mut dados, &a, "meta", "").unwrap().as_deref(), Some("Viagem"));
        assert_eq!(mudar(&mut dados, &a, "meta", "").unwrap(), None, "já estava sem meta");
    }

    #[test]
    fn abertura_saldo_editado_e_movimento_apagado() {
        let hoje = d("2026-12-24");
        let mut dados = Dados::default();
        let f = NovaAplic {
            nome: "Reserva".into(),
            tipo: CAIXINHA.into(),
            abertura: "10/03/2026".into(),
            inicial: "1.000,00".into(),
            ..NovaAplic::default()
        };
        assert!(
            adicionar(&mut dados, &NovaAplic { abertura: "25/12/2026".into(), ..f.clone() }, hoje, Id("x".into()))
                .is_err()
        );
        let id = Id("a".into());
        adicionar(&mut dados, &f, hoje, id.clone()).unwrap();
        mover(&mut dados, &id, "200", "05/06/2026", 1, hoje).unwrap();
        let a = &mut dados.aplic[0];
        assert_eq!(
            (a.abertura(), a.movs[0].data),
            (Some(d("2026-03-10")), d("2026-03-10")),
            "o inicial entra na abertura"
        );
        // a abertura leva o valor inicial junto e não passa dos outros movimentos
        assert_eq!(mudar_abertura(a, "01/02/2026", hoje), Ok(true));
        assert_eq!((a.abertura(), a.movs[0].data), (Some(d("2026-02-01")), d("2026-02-01")));
        assert_eq!(mudar_abertura(a, "01/02/2026", hoje), Ok(false));
        assert!(mudar_abertura(a, "06/06/2026", hoje).is_err());
        // o saldo digitado vira rendimento de hoje; corrigir no mesmo dia não deixa dois
        assert_eq!(mudar_saldo(a, "1.250,00", hoje), Ok(true));
        assert_eq!(mudar_saldo(a, "1.230,00", hoje), Ok(true));
        assert_eq!((saldo(a), a.movs.len(), a.movs[2].valor), (Centavos(123_000), 3, Centavos(3_000)));
        assert!(a.movs[2].rendimento() && saldo_em(a, d("2026-12-23")) == Centavos(120_000));
        assert_eq!(mudar_saldo(a, "1.230,00", hoje), Ok(false));
        assert!(mudar_saldo(a, "", hoje).is_err() && mudar_saldo(a, "-5", hoje).is_err());
        assert_eq!(mudar_saldo(a, "1.200", hoje), Ok(true), "voltar ao saldo de antes tira o rendimento");
        assert_eq!(a.movs.len(), 2);
        mover(&mut dados, &id, "1.100", "01/12/2026", -1, hoje).unwrap();
        assert!(excluir_mov(&mut dados, &id, 0, hoje).is_err(), "sem o inicial, o resgate deixaria negativo");
        excluir_mov(&mut dados, &id, 2, hoje).unwrap();
        assert_eq!(saldo(&dados.aplic[0]), Centavos(120_000));
    }

    /// Aporte lembrado depois de o saldo já ter sido digitado.
    #[test]
    fn movimento_com_data_de_antes_do_saldo_digitado() {
        let (hoje, id) = (d("2026-12-24"), Id("a".into()));
        let nova = || {
            let f = NovaAplic {
                nome: "Reserva".into(),
                tipo: CAIXINHA.into(),
                abertura: "01/10/2026".into(),
                inicial: "1.000,00".into(),
                ..NovaAplic::default()
            };
            let mut dados = Dados::default();
            adicionar(&mut dados, &f, hoje, id.clone()).unwrap();
            dados
        };
        let nov = AnoMes::new(2026, 11);
        let fechar = |dados: &mut Dados, v: &str| {
            super::super::saldos::mudar(dados, &id, (nov, hoje), "saldo", v, crate::acesso::novo_id).unwrap();
        };
        let rendeu = |dados: &Dados| {
            let r = |m| {
                let i = &super::super::saldos::aplicacoes(dados, m, hoje)[0];
                (i.saldo.unwrap() - i.deveria()).0 / 100
            };
            (r(nov), r(AnoMes::new(2026, 12)))
        };

        // digitou 1.510 no fim de novembro ("rendeu 510") e lembrou do aporte de 500
        let mut dados = nova();
        fechar(&mut dados, "1.510,00");
        assert_eq!(rendeu(&dados), (510, 0));
        let aviso = mover(&mut dados, &id, "500", "15/11/2026", 1, hoje).unwrap();
        assert!(aviso.contains("30/11 já tinha esse dinheiro"), "{aviso}");
        assert_eq!((saldo(&dados.aplic[0]), rendeu(&dados)), (Centavos(151_000), (10, 0)));

        // o saldo digitado não tinha o aporte: ele entra no saldo, sem virar rendimento
        let mut dados = nova();
        fechar(&mut dados, "1.010,00");
        assert_eq!(mover(&mut dados, &id, "500", "15/11/2026", 1, hoje).unwrap(), "➕ Aporte registrado");
        assert_eq!((saldo(&dados.aplic[0]), rendeu(&dados)), (Centavos(151_000), (10, 0)));
        // e apagar o movimento volta ao que era
        let i = dados.aplic[0].movs.iter().position(|m| m.valor.0 == 50_000).unwrap();
        excluir_mov(&mut dados, &id, i, hoje).unwrap();
        assert_eq!((saldo(&dados.aplic[0]), rendeu(&dados)), (Centavos(101_000), (10, 0)));

        // apagar o saldo digitado errado tira o rendimento que ele criou
        fechar(&mut dados, "9.999,00");
        fechar(&mut dados, "");
        assert_eq!((saldo(&dados.aplic[0]), dados.aplic[0].movs.len()), (Centavos(100_000), 1));

        // o resgate não pode ser de antes de haver dinheiro
        mover(&mut dados, &id, "500", "20/12/2026", 1, hoje).unwrap();
        assert!(mover(&mut dados, &id, "1.200", "10/12/2026", -1, hoje).is_err());
        assert!(mover(&mut dados, &id, "1.200", "21/12/2026", -1, hoje).is_ok());
    }

    #[test]
    fn excluir_aplicacao_diz_o_que_muda_no_banco() {
        let hoje = d("2026-12-24");
        let mut dados = Dados {
            bancos: serde_json::from_value(serde_json::json!([
                { "id": "b", "nome": "Inter", "saldoInicial": 100_000, "dataSaldo": "2026-12-01" }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        let f = NovaAplic {
            nome: "Reserva".into(),
            tipo: CAIXINHA.into(),
            banco_id: Some(Id("b".into())),
            abertura: "10/12/2026".into(),
            inicial: "300".into(),
            ..NovaAplic::default()
        };
        let id = Id("a".into());
        adicionar(&mut dados, &f, hoje, id.clone()).unwrap();
        let p = pergunta_excluir(&dados, &id, hoje).replace('\u{a0}', " ");
        assert!(p.ends_with("somem também de Inter: o saldo passa de R$ 700,00 para R$ 1.000,00."), "{p}");
    }

    #[test]
    fn arco_do_anel() {
        assert_eq!(arco(0.0), "");
        assert_eq!(arco(25.0), "M 32 6 A 26 26 0 0 1 58.00 32.00");
        assert_eq!(arco(75.0), "M 32 6 A 26 26 0 1 1 6.00 32.00");
    }

    #[test]
    fn o_que_o_extrato_ja_trouxe_nao_fica_duas_vezes() {
        let hoje = d("2026-12-20");
        let mut dados = Dados {
            aplic: serde_json::from_value(serde_json::json!([{ "id": "a", "nome": "Viagem", "bancoId": "b",
                "movs": [{ "data": "2026-12-10", "valor": 30_000, "linha": "1" }] }]))
            .unwrap(),
            extrato: serde_json::from_value(serde_json::json!([{ "id": "1", "bancoId": "b", "data": "2026-12-10",
                "desc": "APLICACAO RDB", "valor": -30_000, "conc": { "tipo": "aplic", "id": "a", "criado": true } }]))
            .unwrap(),
            ..Dados::default()
        };
        mover(&mut dados, &Id("a".into()), "300", "11/12/2026", 1, hoje).unwrap();
        assert_eq!(aviso_dobradas(&dados), "1 aplicação ou resgate parece estar lançado duas vezes");
        assert_eq!(juntar_todas(&mut dados, hoje), 1);
        assert_eq!((dados.aplic[0].movs.len(), dados.aplic[0].movs[0].data), (1, d("2026-12-10")));
    }
}
