//! Tela "Conciliação bancária" (`renderExtrato`): importa o extrato (OFX ou CSV), compara o saldo do banco com o do
//! app e liga cada lançamento do extrato a uma conta paga ou entrada recebida.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Conciliacao, Conta, Dados, Extras, LinhaExtrato, Recebimento, SaldoEm};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::categorizacao::sugerir_cat;
use fc_core::regras::conciliacao::{auto_conciliar, candidatos, ligar as ligar_linha, saldo_banco};
use fc_import::ofx::{Extrato, LinhaLida};
use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use super::comum::{gravar, maior_palavra, modelo, nome_banco, opcoes};
use super::saldos::{guardar_fim, ultimo_dia};
use crate::estado::{AppEstado, Estado};
use crate::{Ex, LinhaDif, LinhaExt, Principal, servicos};

fn iso(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// O que a importação fez, para a mensagem abaixo do formulário.
#[derive(Debug, PartialEq)]
pub struct Importado {
    pub lidas: usize,
    pub novas: usize,
    pub auto: usize,
    /// Meses que ganharam o saldo do último dia em "Saldos do mês".
    pub saldos: usize,
}

impl Importado {
    #[must_use]
    pub fn mensagem(&self) -> String {
        if self.lidas == 0 {
            return "Nenhum lançamento reconhecido no arquivo. Confira o formato.".into();
        }
        let ja = self.lidas - self.novas;
        let ja = if ja > 0 { format!(", {ja} já existia(m)") } else { String::new() };
        let auto =
            if self.auto > 0 { format!(" · ⚡ {} conciliado(s) automaticamente", self.auto) } else { String::new() };
        let saldos = if self.saldos > 0 { " · 📒 saldo do último dia do mês preenchido" } else { "" };
        format!("{} lançamento(s) importado(s){ja}{auto}{saldos}.", self.novas)
    }
}

/// Preenche o saldo do último dia dos meses que o arquivo cobre (de `de` a `ate`, com `saldo` em `ate`), só onde ainda
/// não há um. Devolve quantos preencheu.
fn preencher_saldos(
    d: &mut Dados,
    banco: &Id,
    linhas: &[LinhaLida],
    (de, ate): (NaiveDate, NaiveDate),
    saldo: Centavos,
    novo_id: &mut dyn FnMut() -> Id,
) -> usize {
    let mut n = 0;
    let mut mes = AnoMes::de(de);
    while ultimo_dia(mes) <= ate {
        let fim = ultimo_dia(mes);
        let depois: Centavos =
            linhas.iter().filter(|l| iso(&l.data).is_some_and(|x| x > fim && x <= ate)).map(|l| l.valor).sum();
        let vazio = !d.saldos.iter().any(|s| s.referencia == *banco && s.mes == mes && s.fim.is_some());
        if vazio && guardar_fim(d, banco, mes, Some(saldo - depois), &mut *novo_id) {
            n += 1;
        }
        mes = mes.somar(1);
    }
    n
}

/// O `submit` de "Importar extrato": guarda o saldo do extrato (se for o mais novo), junta só as linhas que ainda não
/// estão no app (pelo FITID do OFX ou por data+valor+descrição) e concilia o que der sozinho.
pub fn importar(d: &mut Dados, banco: &Id, ex: Extrato, agora: &str, novo_id: &mut dyn FnMut() -> Id) -> Importado {
    let saldo = ex.saldo.as_ref().and_then(|s| iso(&s.data).map(|data| (data, s.valor)));
    if let Some(s) = saldo
        && let Some(b) = d.bancos.iter_mut().find(|b| b.id == *banco)
        && b.saldo_extrato.as_ref().is_none_or(|atual| atual.data <= s.0)
    {
        b.saldo_extrato = Some(SaldoEm { data: s.0, valor: s.1, extras: Extras::default() });
    }
    let chave = |b: Option<&Id>, data: NaiveDate, valor: Centavos, desc: &str, fitid: Option<&str>| {
        let b = b.map_or("", Id::as_str);
        fitid.map_or_else(|| format!("{b}|{data}|{}|{desc}", valor.0), |f| format!("{b}|{f}"))
    };
    let existentes: std::collections::HashSet<String> =
        d.extrato.iter().map(|l| chave(l.banco_id.as_ref(), l.data, l.valor, &l.desc, l.fitid.as_deref())).collect();
    let lidas = ex.linhas.len();
    let mut linhas = ex.linhas;
    // do mais antigo para o mais novo, para os lançamentos do mesmo dia ficarem na ordem em que o saldo andou
    if linhas.first().zip(linhas.last()).is_some_and(|(a, b)| a.data > b.data) {
        linhas.reverse();
    }
    let primeiro = linhas.iter().filter_map(|l| iso(&l.data)).min();
    let cobre = saldo.zip(primeiro).map(|((ate, valor), de)| (de, ate, valor));
    let saldos =
        cobre.map_or(0, |(de, ate, valor)| preencher_saldos(d, banco, &linhas, (de, ate), valor, &mut *novo_id));
    let mut novas = 0;
    for l in linhas {
        let Some(data) = iso(&l.data) else { continue };
        if existentes.contains(&chave(Some(banco), data, l.valor, &l.desc, l.fitid.as_deref())) {
            continue;
        }
        d.extrato.push(LinhaExtrato {
            id: novo_id(),
            banco_id: Some(banco.clone()),
            data,
            desc: l.desc,
            valor: l.valor,
            fitid: l.fitid,
            conc: None,
            extras: Extras::default(),
        });
        novas += 1;
    }
    // o saldo que veio no arquivo fica no último lançamento dele: é dele que "Extratos das contas" calcula os outros
    if let Some((de, ate, valor)) = cobre
        && let Some(l) = d
            .extrato
            .iter_mut()
            .filter(|l| l.banco_id.as_ref() == Some(banco) && l.data >= de && l.data <= ate)
            .max_by_key(|l| l.data)
    {
        l.extras.insert("saldo".into(), serde_json::to_value(valor).unwrap_or_default());
    }
    d.cfg.extras.insert("ultimaImportacao".into(), Value::String(agora.to_owned()));
    Importado { lidas, novas, auto: auto_conciliar(d), saldos }
}

/// `difSaldo`: saldo do app e pendentes na data do saldo do extrato; `None` sem saldo de extrato.
#[must_use]
pub fn dif_saldo(d: &Dados, b: &Banco) -> Option<(Centavos, Centavos, Centavos)> {
    let s = b.saldo_extrato.as_ref()?;
    let app = saldo_banco(d, b, Some(s.data));
    let pend: Centavos = d
        .extrato
        .iter()
        .filter(|l| l.conc.is_none() && l.banco_id.as_ref() == Some(&b.id) && l.data <= s.data)
        .map(|l| l.valor)
        .sum();
    Some((app, pend, s.valor - app - pend))
}

/// `igualarSaldo`: corrige o saldo inicial pela diferença. Devolve o nome do banco e o ajuste.
pub fn igualar(d: &mut Dados, banco: &Id) -> Option<(String, Centavos)> {
    let b = d.bancos.iter().find(|b| b.id == *banco)?;
    let (_, _, dif) = dif_saldo(d, b)?;
    let b = d.bancos.iter_mut().find(|b| b.id == *banco)?;
    b.saldo_inicial += dif;
    Some((b.nome.clone(), dif))
}

fn criado(c: &Conciliacao) -> bool {
    c.extras.get("criado").and_then(Value::as_bool) == Some(true)
}

/// `desconciliar`: solta a linha; o lançamento criado por ela é apagado, o que já existia volta como estava.
pub fn desconciliar(d: &mut Dados, linha: &Id) {
    let Some(l) = d.extrato.iter_mut().find(|l| l.id == *linha) else { return };
    let Some(c) = l.conc.take() else { return };
    let conta = c.tipo == "conta";
    if criado(&c) {
        if conta {
            d.contas.retain(|x| x.id != c.id);
        } else {
            d.receb.retain(|x| x.id != c.id);
        }
    } else if let Some(antes) = c.antes {
        if conta {
            if let Some(x) = d.contas.iter_mut().find(|x| x.id == c.id) {
                if !antes.ok {
                    x.paga_em = None;
                }
                (x.paga, x.banco_id) = (antes.ok, antes.banco_id);
            }
        } else if let Some(x) = d.receb.iter_mut().find(|x| x.id == c.id) {
            (x.recebido, x.banco_id) = (antes.ok, antes.banco_id);
        }
    }
}

/// `criarLanc`: a linha sem par vira uma conta paga (saída) ou uma entrada recebida, já conciliada.
pub fn criar_lancamento(d: &mut Dados, linha: &Id, novo: Id) {
    let Some(l) = d.extrato.iter().find(|l| l.id == *linha) else { return };
    let (valor, data, banco, desc) = (Centavos(l.valor.0.abs()), l.data, l.banco_id.clone(), l.desc.clone());
    let saida = l.valor.0 < 0;
    if saida {
        let nome = if desc.is_empty() { "Débito do extrato".to_owned() } else { desc.clone() };
        let mut c = Conta::nova(novo.clone(), nome, valor, data);
        c.paga = true;
        c.paga_em = Some(data);
        c.banco_id = banco;
        c.cat_id = sugerir_cat(d, &desc);
        d.contas.push(c);
    } else {
        d.receb.push(Recebimento {
            id: novo.clone(),
            desc: Some(desc),
            valor,
            data,
            recebido: true,
            origem: Some("Outra".into()),
            banco_id: banco,
            cat_id: None,
            obs: None,
            comissao: None,
            produto: None,
            venda: None,
            pct: None,
            extras: Extras::default(),
        });
    }
    let mut extras = Extras::default();
    extras.insert("criado".into(), Value::Bool(true));
    if let Some(l) = d.extrato.iter_mut().find(|l| l.id == *linha) {
        l.conc =
            Some(Conciliacao { tipo: if saida { "conta" } else { "receb" }.into(), id: novo, antes: None, extras });
    }
}

fn alvo_desc(d: &Dados, c: &Conciliacao) -> String {
    let desc = if c.tipo == "conta" {
        d.contas.iter().find(|x| x.id == c.id).map(|x| x.desc.clone())
    } else {
        d.receb
            .iter()
            .find(|x| x.id == c.id)
            .map(|x| x.desc.clone().filter(|s| !s.is_empty()).or_else(|| x.origem.clone()).unwrap_or_default())
    };
    desc.unwrap_or_else(|| "?".into())
}

fn linha_dif(d: &Dados, b: &Banco) -> LinhaDif {
    let mut l = LinhaDif { id: b.id.as_str().into(), nome: b.nome.as_str().into(), ..LinhaDif::default() };
    if let (Some(s), Some((app, pend, dif))) = (b.saldo_extrato.as_ref(), dif_saldo(d, b)) {
        l.tem = true;
        l.extrato = s.valor.to_string().into();
        l.em = format!("em {}", data_br(s.data, "%d/%m/%Y")).into();
        l.app = app.to_string().into();
        l.pend = pend.to_string().into();
        l.bate = dif.0 == 0;
        l.dif = if l.bate { "✅ Bate".into() } else { dif.to_string().into() };
    }
    l
}

fn linha_ext(d: &Dados, i: usize) -> LinhaExt {
    let l = &d.extrato[i];
    let (sit, cands) = match &l.conc {
        Some(c) => {
            let qual = if c.tipo == "conta" { "Conta" } else { "Entrada" };
            (format!("✅ conciliado · {qual}: {}", alvo_desc(d, c)), Vec::new())
        }
        None => ("⏳ pendente".to_owned(), candidatos(d, i).into_iter().map(|c| SharedString::from(c.rot)).collect()),
    };
    LinhaExt {
        id: l.id.as_str().into(),
        data: data_br(l.data, "%d/%m/%Y").into(),
        banco: nome_banco(d, l.banco_id.as_ref()).into(),
        desc: l.desc.as_str().into(),
        valor: l.valor.to_string().into(),
        neg: l.valor.0 < 0,
        conc: l.conc.is_some(),
        sit: sit.into(),
        cands: opcoes(cands),
        cand: 0,
    }
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ex = ui.global::<Ex>();
    let nomes: Vec<SharedString> = bancos_ativos(d).map(|b| b.nome.as_str().into()).collect();
    ex.set_bancos(opcoes(std::iter::once("— escolha a conta —".into()).chain(nomes).collect()));
    ex.set_saldos(modelo(d.bancos.iter().map(|b| linha_dif(d, b)).collect()));
    let so_pend = ex.get_so_pend();
    let mut idx: Vec<usize> = (0..d.extrato.len()).filter(|i| !so_pend || d.extrato[*i].conc.is_none()).collect();
    idx.sort_by_key(|i| std::cmp::Reverse(d.extrato[*i].data));
    ex.set_largo(maior_palavra(idx.iter().map(|i| d.extrato[*i].desc.as_str())));
    ex.set_vazio(if d.extrato.is_empty() { "Importe um extrato para começar." } else { "Tudo conciliado 🎉" }.into());
    ex.set_linhas(modelo(idx.into_iter().map(|i| linha_ext(d, i)).collect()));
}

/// Roda uma ação com "Desfazer" no aviso (volta contas, entradas, extrato, bancos e saldos como estavam).
/// `false` = a ação não mudou nada (devolveu `None`).
fn com_desfazer(ui: &Principal, estado: &Estado, acao: impl FnOnce(&mut Dados) -> Option<String>) -> bool {
    let mut e = estado.borrow_mut();
    let d = &e.dados;
    let copia = (d.contas.clone(), d.receb.clone(), d.extrato.clone(), d.bancos.clone(), d.saldos.clone());
    let Some(aviso) = acao(&mut e.dados) else {
        // auto_conciliar sem nada a fazer não mexe nos dados; as outras ações também não
        return false;
    };
    super::categorias::categorizar_aportes(&mut e.dados);
    gravar(ui, &mut e);
    let (fraca, est) = (ui.as_weak(), estado.clone());
    servicos::avisar_com(ui, &aviso, "Desfazer", move || {
        let Some(ui) = fraca.upgrade() else { return };
        let mut e = est.borrow_mut();
        let d = &mut e.dados;
        (d.contas, d.receb, d.extrato, d.bancos, d.saldos) = copia;
        gravar(&ui, &mut e);
        servicos::avisar(&ui, "↩️ Desfeito");
    });
    true
}

/// Escolhe o arquivo e importa para a conta `banco` (`None`: nenhuma escolhida). Usado também em "Extratos das contas".
pub fn escolher_e_importar(ui: &Principal, estado: &Estado, banco: Option<Id>) {
    let ex = ui.global::<Ex>();
    let Some(banco) = banco else {
        servicos::avisar(ui, "⚠️ Escolha a conta bancária do extrato.");
        return;
    };
    // só em testes (build de depuração): FC_ARQUIVOS pula o diálogo, como em Enviar documentos
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_ARQUIVOS").ok()).flatten();
    let Some(caminho) = teste.map(std::path::PathBuf::from).or_else(|| {
        rfd::FileDialog::new()
            .set_title("Importar extrato")
            .add_filter("Extrato (OFX ou CSV)", &["ofx", "csv", "txt"])
            .pick_file()
    }) else {
        return;
    };
    let txt = match std::fs::read(&caminho) {
        Ok(b) => fc_import::texto::ler_texto(&b),
        Err(erro) => {
            servicos::avisar(ui, &format!("⚠️ Não consegui abrir o arquivo: {erro}"));
            return;
        }
    };
    let lido = if txt.to_uppercase().contains("<OFX>") {
        fc_import::ofx::parse_ofx(&txt)
    } else {
        fc_import::csv::parse_csv(&txt)
    };
    let agora = chrono::Local::now().to_rfc3339();
    // em "Extratos das contas", a lista vai para o mês do arquivo
    if let Some(ultimo) = lido.linhas.iter().filter_map(|l| iso(&l.data)).max() {
        let mut e = estado.borrow_mut();
        if e.tela == "extratos" {
            e.mes = AnoMes::de(ultimo);
        }
    }
    com_desfazer(ui, estado, |d| {
        let r = importar(d, &banco, lido, &agora, &mut crate::acesso::novo_id);
        let msg = r.mensagem();
        ex.set_msg(msg.as_str().into());
        (r.novas > 0 || r.lidas > 0).then_some(format!("📥 {msg}"))
    });
}

fn ligar_linhas(ui: &Principal, estado: &Estado) {
    let ex = ui.global::<Ex>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_conciliar(move |id, cand| {
        let Some(ui) = fraca.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            let i = d.extrato.iter().position(|l| l.id.as_str() == id.as_str())?;
            let c = candidatos(d, i).into_iter().nth(usize::try_from(cand).ok()?)?;
            ligar_linha(d, i, c.tipo, &c.id);
            Some("🔗 Conciliado".into())
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_desfazer(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            desconciliar(d, &Id(id.to_string()));
            Some("✅ Conciliação desfeita".into())
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_criar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            criar_lancamento(d, &Id(id.to_string()), crate::acesso::novo_id());
            Some("🔗 Lançamento criado e conciliado".into())
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_excluir(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            d.extrato.retain(|l| l.id.as_str() != id.as_str());
            Some("🗑️ Excluído".into())
        });
    });
}

fn ligar_topo(ui: &Principal, estado: &Estado) {
    let ex = ui.global::<Ex>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_importar(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let banco = {
            let e = est.borrow();
            let i = usize::try_from(ui.global::<Ex>().get_banco() - 1).ok();
            i.and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone())
        };
        escolher_e_importar(&ui, &est, banco);
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_filtrar(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_auto(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let feito = com_desfazer(&ui, &est, |d| {
            let n = auto_conciliar(d);
            (n > 0).then(|| format!("⚡ {n} conciliado(s) automaticamente"))
        });
        if !feito {
            servicos::avisar(&ui, "Nenhum lançamento com um único par possível.");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_apagar_pendentes(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let n = est.borrow().dados.extrato.iter().filter(|l| l.conc.is_none()).count();
        if n == 0 {
            return;
        }
        let (fraca, est) = (fraca.clone(), est.clone());
        let pergunta = format!("Apagar {n} lançamento(s) pendente(s) do extrato? Os conciliados ficam. Depois é só importar o arquivo de novo.");
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            com_desfazer(&ui, &est, |d| {
                d.extrato.retain(|l| l.conc.is_some());
                Some(format!("🗑️ {n} pendente(s) apagado(s)"))
            });
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_igualar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let dif = {
            let e = est.borrow();
            e.dados.bancos.iter().find(|b| b.id == id).and_then(|b| Some((b.nome.clone(), dif_saldo(&e.dados, b)?.2)))
        };
        let Some((nome, dif)) = dif else { return };
        let (fraca, est) = (fraca.clone(), est.clone());
        let pergunta = format!("Ajustar o saldo inicial de “{nome}” em {dif} para o app bater com o extrato?");
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            com_desfazer(&ui, &est, |d| igualar(d, &id).map(|_| "🏦 Saldo ajustado".to_owned()));
        });
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    ligar_topo(ui, estado);
    ligar_linhas(ui, estado);
}

#[cfg(test)]
mod tests {
    use super::*;
    use fc_import::ofx::Saldo;

    fn banco() -> Banco {
        Banco {
            id: Id("b".into()),
            nome: "Itaú".into(),
            tipo: Some("Corrente".into()),
            agencia: None,
            conta: None,
            saldo_inicial: Centavos(100_000),
            data_saldo: None,
            encerrado: None,
            cor: None,
            saldo_extrato: None,
            saldo_real: None,
            extras: Extras::default(),
        }
    }

    fn lida(data: &str, desc: &str, valor: i64, fitid: Option<&str>) -> LinhaLida {
        LinhaLida { data: data.into(), desc: desc.into(), valor: Centavos(valor), fitid: fitid.map(Into::into) }
    }

    #[test]
    fn importar_sem_duplicar_e_conciliar_sozinho() {
        let mut d = Dados::default();
        d.bancos.push(banco());
        let venc = NaiveDate::from_ymd_opt(2026, 12, 10).expect("data");
        d.contas.push(Conta::nova(Id("aluguel".into()), "Aluguel".into(), Centavos(150_000), venc));
        let ex = || Extrato {
            linhas: vec![
                lida("2026-12-10", "ALUGUEL DEZ", -150_000, Some("f1")),
                lida("2026-12-11", "PIX RECEBIDO", 20_000, Some("f2")),
            ],
            saldo: Some(Saldo { valor: Centavos(-30_000), data: "2026-12-11".into() }),
        };
        let mut seq = 0;
        let mut id = || {
            seq += 1;
            Id(format!("x{seq}"))
        };
        let r = importar(&mut d, &Id("b".into()), ex(), "agora", &mut id);
        assert_eq!(r, Importado { lidas: 2, novas: 2, auto: 1, saldos: 0 });
        assert_eq!(r.mensagem(), "2 lançamento(s) importado(s) · ⚡ 1 conciliado(s) automaticamente.");
        assert!(d.contas[0].paga || !d.cfg.pagar_ao_conciliar, "conciliar marca como paga");
        assert_eq!(d.bancos[0].saldo_extrato.as_ref().map(|s| s.valor), Some(Centavos(-30_000)));
        // de novo: nada novo
        let r = importar(&mut d, &Id("b".into()), ex(), "agora", &mut id);
        assert_eq!((r.novas, r.mensagem().as_str()), (0, "0 lançamento(s) importado(s), 2 já existia(m)."));
        // saldo: extrato −300 = app (1.000 − 1.500 pago) + pendente (+200) − 0 → diferença −0
        let (app, pend, dif) = dif_saldo(&d, &d.bancos[0]).expect("tem saldo");
        assert_eq!((app, pend), (Centavos(-50_000), Centavos(20_000)));
        assert_eq!(dif, Centavos(0));
        // a linha sem par vira entrada recebida; desfazer apaga a entrada criada
        let pix = d.extrato.iter().find(|l| l.conc.is_none()).expect("pendente").id.clone();
        criar_lancamento(&mut d, &pix, Id("r1".into()));
        assert_eq!((d.receb.len(), d.receb[0].recebido), (1, true));
        desconciliar(&mut d, &pix);
        assert_eq!(d.receb.len(), 0);
        // desconciliar a conta existente devolve o estado de antes
        let alug = d.extrato.iter().find(|l| l.conc.is_some()).expect("conciliada").id.clone();
        desconciliar(&mut d, &alug);
        assert!(!d.contas[0].paga && d.contas[0].banco_id.is_none());
    }

    #[test]
    fn saldo_do_ultimo_dia_sai_do_arquivo_so_onde_esta_vazio() {
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        let b = Id("b".into());
        let mut id = crate::acesso::novo_id;
        // o banco manda do mais novo para o mais antigo
        let ex = || Extrato {
            linhas: vec![
                lida("2027-01-04", "MERCADO", -5_000, None),
                lida("2026-12-20", "PIX", 20_000, None),
                lida("2026-11-28", "LUZ", -10_000, None),
            ],
            saldo: Some(Saldo { valor: Centavos(100_000), data: "2027-01-04".into() }),
        };
        guardar_fim(&mut d, &b, AnoMes::new(2026, 11), Some(Centavos(1)), crate::acesso::novo_id);
        let r = importar(&mut d, &b, ex(), "agora", &mut id);
        assert_eq!((r.saldos, r.novas), (1, 3));
        let fins: Vec<_> = d.saldos.iter().map(|s| (s.mes, s.fim)).collect();
        // novembro já estava digitado; janeiro não acabou
        assert_eq!(
            fins,
            [(AnoMes::new(2026, 11), Some(Centavos(1))), (AnoMes::new(2026, 12), Some(Centavos(105_000)))]
        );
        assert_eq!(d.extrato[0].desc, "LUZ", "guarda do mais antigo para o mais novo");
        assert!(d.extrato[2].extras.contains_key("saldo"));
        assert_eq!(importar(&mut d, &b, ex(), "agora", &mut id).saldos, 0);
    }

    #[test]
    fn igualar_corrige_o_saldo_inicial() {
        let mut d = Dados::default();
        let mut b = banco();
        b.saldo_extrato = Some(SaldoEm {
            data: NaiveDate::from_ymd_opt(2026, 12, 15).expect("data"),
            valor: Centavos(98_000),
            extras: Extras::default(),
        });
        d.bancos.push(b);
        assert_eq!(igualar(&mut d, &Id("b".into())), Some(("Itaú".into(), Centavos(-2_000))));
        assert_eq!(d.bancos[0].saldo_inicial, Centavos(98_000));
        assert_eq!(dif_saldo(&d, &d.bancos[0]).map(|x| x.2), Some(Centavos(0)));
    }
}
