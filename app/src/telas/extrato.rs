//! Tela "Conciliação bancária" (`renderExtrato`): importa o extrato (OFX, CSV ou print da tela), compara o saldo do banco com o do
//! app e liga cada lançamento do extrato a uma conta paga ou entrada recebida.

use chrono::NaiveDate;
use fc_core::data::{AnoMes, data_br};
use fc_core::dinheiro::Centavos;
use fc_core::entidades::{Banco, Conciliacao, Conta, Dados, Extras, LinhaExtrato, Recebimento, SaldoEm};
use fc_core::id::Id;
use fc_core::regras::analises::bancos_ativos;
use fc_core::regras::aplicado::aplicacao_da_linha;
use fc_core::regras::categorizacao::{eh_aporte, sem_acento, sugerir_cat};
use fc_core::regras::conciliacao::{
    Lado, Procura, auto_conciliar, candidatos, conciliar, desligar, dia_da_partida, feita_a_mao, ligar as ligar_linha,
    nomes_combinam, saldo_real,
};
use fc_core::regras::transferencia::{completar, outra_conta};
use fc_import::ofx::{Extrato, LinhaLida};
use serde_json::{Value, from_value, json};
use slint::{ComponentHandle, SharedString};

use super::comum::{self, maior_palavra, modelo, nome_banco, opcoes};
use super::saldos::{guardar_fim, guardar_parcial, ultimo_dia};
use crate::estado::{AppEstado, Estado};
use crate::{Ex, LinhaDif, LinhaExt, LinhaPv, Principal, Pv, arquivos, servicos};

fn iso(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// O que a importação fez, para a prévia e a mensagem.
#[derive(Debug, Default, PartialEq)]
pub struct Importado {
    pub lidas: usize,
    pub novas: usize,
    /// Ligadas a uma conta ou entrada que já estava no app.
    pub auto: usize,
    /// Viraram conta paga ou entrada recebida.
    pub lancadas: usize,
    /// Podem ser uma conta que já existe: a pessoa confirma.
    pub confirmar: usize,
    /// Meses que ganharam o saldo do último dia em "Saldos do mês".
    pub saldos: usize,
    /// Por linha do arquivo: a linha do extrato que ela virou (`None` = já estava).
    pub linhas: Vec<Option<Id>>,
}

impl Importado {
    #[must_use]
    pub fn mensagem(&self) -> String {
        let mut t = vec![format!("{} lançamento(s) importado(s)", self.novas)];
        let mut diz = |n: usize, texto: &str| {
            if n > 0 {
                t.push(format!("{n} {texto}"));
            }
        };
        diz(self.lidas - self.novas, "já estava(m) aqui");
        diz(self.auto, "ligado(s) ao que você já tinha lançado");
        diz(self.lancadas, "lançado(s) em Meu Movimento");
        diz(self.confirmar, "para você confirmar");
        if self.saldos > 0 {
            t.push("saldo do último dia do mês preenchido".into());
        }
        t.join(" · ") + "."
    }
}

/// Preenche o saldo do último dia dos meses que o arquivo cobre (de `de` a `ate`, com `saldo` em `ate`), só onde ainda
/// não há um. Devolve cada mês preenchido: o saldo e como ele estava antes.
fn preencher_saldos(
    d: &mut Dados,
    banco: &Id,
    linhas: &[(NaiveDate, LinhaLida)],
    (de, ate): (NaiveDate, NaiveDate),
    saldo: Centavos,
    hoje: NaiveDate,
    novo_id: &mut dyn FnMut() -> Id,
) -> Vec<Value> {
    let mut feitos = Vec::new();
    let mut mes = AnoMes::de(de);
    while ultimo_dia(mes) <= ate {
        let fim = ultimo_dia(mes);
        let depois: Centavos = linhas.iter().filter(|l| l.0 > fim && l.0 <= ate).map(|l| l.1.valor).sum();
        let antes = d.saldos.iter().find(|s| s.referencia == *banco && s.mes == mes).cloned();
        let vazio = antes.as_ref().is_none_or(|s| s.fim.is_none());
        if vazio && guardar_fim(d, banco, mes, Some(saldo - depois), hoje, &mut *novo_id) {
            feitos.push(json!({ "mes": mes, "fim": saldo - depois, "antes": antes }));
        }
        mes = mes.somar(1);
    }
    feitos
}

/// Se a linha do app é a mesma do arquivo (com o dia dela).
type Regra<'a> = &'a dyn Fn(&LinhaExtrato, NaiveDate, &LinhaLida) -> bool;

/// Para cada linha do arquivo, a do app que é a mesma: pelo número do banco e o valor, por dia, valor e descrição e, por
/// último, pelo nome (o CSV e o OFX do mesmo banco escrevem diferente, e a transferência pode ter sido digitada). Cada
/// linha do app serve a uma só: duas compras iguais no mesmo dia são duas.
/// Do print, a mesma linha pode ser lida com uma letra diferente: valem o dia, o valor e o nome.
fn ja_no_app(d: &Dados, banco: &Id, linhas: &[(NaiveDate, LinhaLida)], print: bool) -> Vec<Option<usize>> {
    let mut livres: Vec<usize> =
        (0..d.extrato.len()).filter(|i| d.extrato[*i].banco_id.as_ref() == Some(banco)).collect();
    let mut achadas = vec![None; linhas.len()];
    let sem_numero = |f: Option<&str>| f.is_none_or(str::is_empty);
    let regras: [Regra; 3] = [
        &|a, _, l| !sem_numero(l.fitid.as_deref()) && a.fitid == l.fitid && a.valor == l.valor,
        &|a, dia, l| a.data == dia && a.valor == l.valor && a.desc == l.desc,
        &|a, dia, l| {
            a.valor == l.valor
                && if feita_a_mao(a) {
                    (a.data - dia).num_days().abs() <= 3
                } else {
                    a.data == dia
                        && (print || sem_numero(a.fitid.as_deref()) != sem_numero(l.fitid.as_deref()))
                        && nomes_combinam(&a.desc, &l.desc)
                }
        },
    ];
    for regra in regras {
        for (k, (dia, l)) in linhas.iter().enumerate().filter(|x| x.1.1.valor.0 != 0) {
            if achadas[k].is_none()
                && let Some(p) = livres.iter().position(|i| regra(&d.extrato[*i], *dia, l))
            {
                achadas[k] = Some(livres.swap_remove(p));
            }
        }
    }
    achadas
}

/// Importa o extrato: guarda o saldo dele (se for o mais novo), junta só as linhas que ainda não estão no app, liga as
/// que já têm conta ou entrada e, com `lancar`, transforma as outras em contas pagas e entradas recebidas.
pub fn importar(
    d: &mut Dados,
    banco: &Id,
    ex: Extrato,
    (hoje, agora): (NaiveDate, &str),
    lancar: bool,
    novo_id: &mut dyn FnMut() -> Id,
) -> Importado {
    // alguns bancos datam o saldo do fim do período, que ainda não chegou: é o de agora
    let lote = novo_id();
    let saldo_antes = d.bancos.iter().find(|b| b.id == *banco).and_then(|b| b.saldo_extrato.clone());
    let saldo = ex.saldo.as_ref().and_then(|s| iso(&s.data).map(|data| (data.min(hoje), s.valor)));
    if let Some(s) = saldo
        && let Some(b) = d.bancos.iter_mut().find(|b| b.id == *banco)
        && b.saldo_extrato.as_ref().is_none_or(|atual| atual.data <= s.0)
    {
        b.saldo_extrato = Some(SaldoEm { data: s.0, valor: s.1, extras: Extras::default() });
    }
    let mut linhas: Vec<(NaiveDate, LinhaLida)> =
        ex.linhas.into_iter().filter_map(|l| Some((iso(&l.data)?, l))).collect();
    // do mais antigo para o mais novo, para os lançamentos do mesmo dia ficarem na ordem em que o saldo andou
    if linhas.first().zip(linhas.last()).is_some_and(|(a, b)| a.0 > b.0) {
        linhas.reverse();
    }
    let primeiro = linhas.iter().map(|l| l.0).min();
    let cobre = saldo.zip(primeiro).map(|((ate, valor), de)| (de, ate, valor));
    let saldos =
        cobre.map(|(de, ate, valor)| preencher_saldos(d, banco, &linhas, (de, ate), valor, hoje, &mut *novo_id));
    let saldos = saldos.unwrap_or_default();
    let achadas = ja_no_app(d, banco, &linhas, ex.print);
    let mut r = Importado { lidas: linhas.len(), saldos: saldos.len(), ..Importado::default() };
    for ((data, l), achada) in linhas.into_iter().zip(achadas) {
        if let Some(i) = achada {
            let a = &mut d.extrato[i];
            if feita_a_mao(a) {
                // a transferência digitada agora tem o lançamento do banco
                a.extras.remove("manual");
                a.extras.insert("era".into(), json!({ "lote": lote, "data": a.data, "desc": a.desc }));
                (a.data, a.desc, a.fitid) = (data, l.desc, l.fitid);
            }
            r.linhas.push(None);
            continue;
        }
        let id = novo_id();
        r.linhas.push(Some(id.clone()));
        d.extrato.push(LinhaExtrato {
            id,
            banco_id: Some(banco.clone()),
            data,
            desc: l.desc,
            valor: l.valor,
            fitid: l.fitid.filter(|f| !f.is_empty()),
            conc: None,
            extras: Extras::from_iter([("lote".into(), json!(lote))]),
        });
        r.novas += 1;
    }
    // na primeira linha nova fica o que mais mudou, para `desfazer_importacao`
    if let Some(l) = d.extrato.iter_mut().find(|l| do_lote(l, &lote)) {
        let depois = d.bancos.iter().find(|b| b.id == *banco).and_then(|b| b.saldo_extrato.clone());
        let mudou = json!({ "quando": agora, "saldos": saldos, "extratoAntes": saldo_antes, "extratoDepois": depois });
        l.extras.insert("importacao".into(), mudou);
    }
    // o saldo que veio no arquivo fica no último lançamento dele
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
    r.auto = auto_conciliar(d);
    let minhas: Vec<Id> = r.linhas.iter().flatten().cloned().collect();
    if lancar {
        r.lancadas = lancar_novas(d, &minhas, hoje, novo_id);
    }
    r.confirmar = d.extrato.iter().filter(|l| l.conc.is_none() && minhas.contains(&l.id)).count();
    r
}

fn do_lote(l: &LinhaExtrato, lote: &Id) -> bool {
    l.extras.get("lote").and_then(Value::as_str) == Some(lote.as_str())
}

/// A última importação desta conta que ainda tem linhas no extrato.
#[must_use]
pub fn ultima_importacao(d: &Dados, banco: &Id) -> Option<Id> {
    let mut l = d.extrato.iter().rev().filter(|l| l.banco_id.as_ref() == Some(banco));
    l.find_map(|l| l.extras.get("lote")?.as_str()).map(|t| Id(t.to_owned()))
}

/// Tira do app tudo o que uma importação trouxe: as linhas, o que foi criado a partir delas, as ligações com o que já
/// existia e os saldos que ela preencheu. Um saldo que a pessoa trocou depois fica. Devolve quantas linhas saíram.
pub fn desfazer_importacao(d: &mut Dados, banco: &Id, lote: &Id, hoje: NaiveDate) -> usize {
    let minhas: Vec<Id> = d.extrato.iter().filter(|l| do_lote(l, lote)).map(|l| l.id.clone()).collect();
    let mudou = d.extrato.iter().filter(|l| do_lote(l, lote)).find_map(|l| l.extras.get("importacao")).cloned();
    for id in &minhas {
        excluir_linha(d, id);
    }
    let ler = |v: &Value, k: &str| v.get(k).cloned().unwrap_or_default();
    for l in d.extrato.iter_mut().filter(|l| l.extras.get("era").is_some_and(|e| ler(e, "lote") == json!(lote))) {
        // a transferência digitada volta a ser só a digitada
        let era = l.extras.remove("era").unwrap_or_default();
        if let (Ok(data), Ok(desc)) = (from_value(ler(&era, "data")), from_value(ler(&era, "desc"))) {
            (l.data, l.desc, l.fitid) = (data, desc, None);
        }
        l.extras.insert("manual".into(), true.into());
    }
    let Some(mudou) = mudou else { return minhas.len() };
    for s in ler(&mudou, "saldos").as_array().into_iter().flatten() {
        let (Ok(mes), Ok(fim)) = (from_value::<AnoMes>(ler(s, "mes")), from_value::<Centavos>(ler(s, "fim"))) else {
            continue;
        };
        let Some(p) = d.saldos.iter().position(|x| x.referencia == *banco && x.mes == mes && x.fim == Some(fim)) else {
            continue;
        };
        match from_value(ler(s, "antes")) {
            Ok(Some(antes)) => d.saldos[p] = antes,
            _ => drop(guardar_fim(d, banco, mes, None, hoje, crate::acesso::novo_id)),
        }
    }
    if let Some(b) = d.bancos.iter_mut().find(|b| b.id == *banco)
        && json!(b.saldo_extrato) == ler(&mudou, "extratoDepois")
    {
        b.saldo_extrato = from_value(ler(&mudou, "extratoAntes")).unwrap_or_default();
    }
    minhas.len()
}

/// Pergunta e desfaz a última importação da conta.
pub fn perguntar_desfazer(ui: &Principal, estado: &Estado, banco: Id) {
    let (lote, pergunta) = {
        let e = estado.borrow();
        let d = &e.dados;
        let Some(lote) = ultima_importacao(d, &banco) else { return };
        let minhas: Vec<&LinhaExtrato> = d.extrato.iter().filter(|l| do_lote(l, &lote)).collect();
        let quando = minhas
            .iter()
            .find_map(|l| l.extras.get("importacao")?.get("quando")?.as_str())
            .and_then(|q| chrono::DateTime::parse_from_rfc3339(q).ok())
            .map_or_default(|q| format!(", feita em {}", comum::dia_e_hora(&q.with_timezone(&chrono::Local))));
        let criados = minhas.iter().filter(|l| l.conc.as_ref().is_some_and(criado)).count();
        let pergunta = format!(
            "Desfazer a última importação de “{}”{quando}?\n\nSaem {} linha(s) do extrato e {criados} lançamento(s) criado(s) a partir delas, mesmo os que você corrigiu depois. O que já existia no app volta como estava.",
            nome_banco(d, Some(&banco)),
            minhas.len()
        );
        (lote, pergunta)
    };
    let (fraca, est) = (ui.as_weak(), estado.clone());
    servicos::confirmar(ui, &pergunta, move || {
        let Some(ui) = fraca.upgrade() else { return };
        let hoje = est.borrow().hoje;
        com_desfazer(&ui, &est, |d| {
            let n = desfazer_importacao(d, &banco, &lote, hoje);
            Some(format!("↩️ Importação desfeita: {n} linha(s) saíram do extrato"))
        });
    });
    servicos::rotulo_sim(ui, "Desfazer a importação");
}

/// Transforma em conta paga ou entrada recebida cada uma destas linhas que não tem nenhum par possível no app. As que
/// têm ficam para a pessoa confirmar: lançar repetiria a conta. Devolve quantas lançou.
pub fn lancar_novas(d: &mut Dados, linhas: &[Id], hoje: NaiveDate, novo_id: &mut dyn FnMut() -> Id) -> usize {
    let sem_par: Vec<Id> = {
        let p = Procura::nova(d);
        (0..d.extrato.len())
            .filter(|i| d.extrato[*i].conc.is_none() && linhas.contains(&d.extrato[*i].id))
            .filter(|i| p.candidatos(*i).is_empty())
            .map(|i| d.extrato[i].id.clone())
            .collect()
    };
    for id in &sem_par {
        let l = d.extrato.iter().find(|l| l.id == *id);
        match l.and_then(|l| outra_conta(d, l)) {
            // igual a uma transferência que a pessoa já confirmou: não é gasto nem entrada
            Some(conta) => completar(d, id, &conta, &novo_id()),
            None => criar_lancamento(d, id, hoje, novo_id()),
        }
    }
    sem_par.len()
}

/// `difSaldo`: saldo do app e pendentes na data do saldo do extrato, e a diferença; `None` sem saldo de extrato.
#[must_use]
pub fn dif_saldo(d: &Dados, b: &Banco, hoje: NaiveDate) -> Option<(Centavos, Centavos, Centavos)> {
    let s = b.saldo_extrato.as_ref()?;
    let app = saldo_real(d, b, s.data, hoje);
    // o que é de antes do último saldo digitado já está dentro dele
    let partida = dia_da_partida(d, b, s.data);
    let falta = |l: &&LinhaExtrato| l.data <= s.data && partida.is_none_or(|x| l.data > x);
    let pend: Centavos = d
        .extrato
        .iter()
        .filter(|l| l.conc.is_none() && l.banco_id.as_ref() == Some(&b.id))
        .filter(falta)
        .map(|l| l.valor)
        .sum();
    Some((app, pend, s.valor - app - pend))
}

/// `igualarSaldo`: o saldo do extrato passa a ser o da conta nesse dia, como se digitado em "Saldos do mês". O de antes
/// desse dia não muda.
///
/// # Errors
/// Já há um saldo digitado mais novo que o extrato: trocar perderia ele.
pub fn igualar(d: &mut Dados, banco: &Id, hoje: NaiveDate, novo_id: impl FnOnce() -> Id) -> Result<bool, String> {
    let Some(b) = d.bancos.iter().find(|b| b.id == *banco) else { return Ok(false) };
    let Some(s) = b.saldo_extrato.clone() else { return Ok(false) };
    if let Some(x) = dia_da_partida(d, b, hoje).filter(|x| *x > s.data) {
        let (novo, do_extrato) = (comum::dia(x), comum::dia(s.data));
        return Err(format!(
            "O saldo digitado em {novo} é mais novo que o do extrato ({do_extrato}): vale o digitado."
        ));
    }
    let mes = AnoMes::de(s.data);
    Ok(if s.data == ultimo_dia(mes) {
        guardar_fim(d, banco, mes, Some(s.valor), hoje, novo_id)
    } else {
        guardar_parcial(d, banco, Some(s.valor), s.data, hoje, novo_id)
    })
}

fn criado(c: &Conciliacao) -> bool {
    c.extras.get("criado").and_then(Value::as_bool) == Some(true)
}

/// A fonte da entrada pelo que o banco escreveu: a da última com esse nome ou, sem ela, salário.
fn fonte_pelo_extrato(d: &Dados, desc: &str) -> (Option<String>, Option<Id>) {
    let igual = d
        .receb
        .iter()
        .filter(|r| r.comissao != Some(true))
        .filter(|r| {
            nomes_combinam(desc, &format!("{} {}", r.desc.as_deref().unwrap_or(""), r.origem.as_deref().unwrap_or("")))
        })
        .max_by_key(|r| r.data);
    if let Some(r) = igual {
        return (r.origem.clone(), r.cat_id.clone());
    }
    let t = sem_acento(desc);
    let salario = ["salario", "folha", "provento"].iter().any(|p| t.contains(p));
    (Some(if salario { "Salário" } else { "Outra" }.into()), None)
}

/// O movimento da linha vai para a aplicação `id` e fica ligado a ela. `None`, sem mudar nada, se não dá (o resgate é
/// maior que o saldo).
fn mover_pela_linha(d: &mut Dados, linha: &LinhaExtrato, id: Id, hoje: NaiveDate) -> Option<Id> {
    let antes = d.aplic.iter().find(|a| a.id == id)?.movs.clone();
    let sinal = if eh_aporte(&linha.desc) { 1 } else { -1 };
    let data = data_br(linha.data);
    super::aplic::mover(d, &id, &linha.valor.abs().numero(), &data, sinal, hoje).ok()?;
    // o que entrou agora: é ele que fica ligado à linha
    let a = d.aplic.iter_mut().find(|a| a.id == id)?;
    let novo = a.movs.iter().position(|m| {
        m.data == linha.data && m.valor == -linha.valor && !m.rendimento() && {
            let n = |l: &[fc_core::entidades::Movimento]| l.iter().filter(|x| *x == m).count();
            n(&a.movs) > n(&antes)
        }
    })?;
    a.movs[novo].extras.insert("linha".into(), linha.id.as_str().into());
    // a que ainda não tinha conta passa a ser desta
    if a.banco_id.is_none() {
        a.banco_id.clone_from(&linha.banco_id);
    }
    Some(id)
}

/// A linha escolhida pela pessoa vira um movimento da aplicação `id`. `false` = não coube.
fn lancar_na_escolhida(d: &mut Dados, linha: &Id, id: &Id, hoje: NaiveDate) -> bool {
    let Some(l) = d.extrato.iter().find(|l| l.id == *linha).cloned() else { return false };
    let feito = mover_pela_linha(d, &l, id.clone(), hoje).is_some();
    if feito {
        marcar_criado(d, linha, "aplic", id.clone());
    }
    feito
}

fn marcar_criado(d: &mut Dados, linha: &Id, tipo: &str, id: Id) {
    let extras = std::iter::once(("criado".to_owned(), Value::Bool(true))).collect();
    if let Some(l) = d.extrato.iter_mut().find(|l| l.id == *linha) {
        l.conc = Some(Conciliacao { tipo: tipo.into(), id, antes: None, extras });
    }
}

/// `criarLanc`: a linha sem par vira uma conta paga (saída), uma entrada recebida ou um movimento da aplicação, já
/// ligada.
pub fn criar_lancamento(d: &mut Dados, linha: &Id, hoje: NaiveDate, novo: Id) {
    let Some(l) = d.extrato.iter().find(|l| l.id == *linha).cloned() else { return };
    let (valor, data, banco, desc) = (l.valor.abs(), l.data, l.banco_id.clone(), l.desc.clone());
    let (tipo, id) = if let Some(a) = aplicacao_da_linha(d, &l).ok().and_then(|a| mover_pela_linha(d, &l, a, hoje)) {
        ("aplic", a)
    } else if l.valor.0 < 0 {
        let nome = if desc.is_empty() { "Débito do extrato".to_owned() } else { desc.clone() };
        let mut c = Conta::nova(novo.clone(), nome, valor, data);
        c.paga = true;
        c.paga_em = Some(data);
        c.banco_id = banco;
        c.cat_id = sugerir_cat(d, &desc);
        d.contas.push(c);
        ("conta", novo)
    } else {
        let (origem, cat_id) = fonte_pelo_extrato(d, &desc);
        let mut r = Recebimento {
            id: novo.clone(),
            desc: Some(desc),
            valor,
            data,
            recebido: true,
            origem,
            banco_id: banco,
            cat_id,
            obs: None,
            comissao: None,
            produto: None,
            venda: None,
            pct: None,
            extras: Extras::default(),
        };
        r.marcar(Some(data));
        d.receb.push(r);
        ("receb", novo)
    };
    marcar_criado(d, linha, tipo, id);
}

/// Com o que a linha está ligada: ("Conta", "Aluguel").
pub fn alvo(d: &Dados, c: &Conciliacao) -> (&'static str, String) {
    let (qual, nome) = match c.tipo.as_str() {
        "conta" => ("Conta", d.contas.iter().find(|x| x.id == c.id).map(|x| x.desc.clone())),
        "aplic" => ("Aplicação", d.aplic.iter().find(|x| x.id == c.id).map(|x| x.nome.clone())),
        "saque" => ("Saque de comissões", Some("não conta de novo no mês".into())),
        "transf" => {
            ("Entre minhas contas", d.extrato.iter().find(|x| x.id == c.id).map(|x| nome_banco(d, x.banco_id.as_ref())))
        }
        _ => (
            "Entrada",
            d.receb
                .iter()
                .find(|x| x.id == c.id)
                .map(|x| x.desc.clone().filter(|s| !s.is_empty()).or_else(|| x.origem.clone()).unwrap_or_default()),
        ),
    };
    (qual, nome.unwrap_or_else(|| "?".into()))
}

fn linha_dif(d: &Dados, b: &Banco, hoje: NaiveDate) -> LinhaDif {
    let mut l = LinhaDif { id: b.id.as_str().into(), nome: b.nome.as_str().into(), ..LinhaDif::default() };
    if let (Some(s), Some((app, pend, dif))) = (b.saldo_extrato.as_ref(), dif_saldo(d, b, hoje)) {
        l.tem = true;
        l.extrato = s.valor.to_string().into();
        l.em = format!("em {}", comum::dia(s.data)).into();
        l.app = app.to_string().into();
        l.pend = pend.to_string().into();
        l.bate = dif.0 == 0;
        l.dif = if l.bate { "✅ Bate".into() } else { dif.to_string().into() };
    }
    l
}

fn linha_ext(d: &Dados, p: &Procura, i: usize) -> LinhaExt {
    let l = &d.extrato[i];
    let (sit, cands) = match &l.conc {
        Some(c) => {
            let (qual, nome) = alvo(d, c);
            (format!("✅ conciliado · {qual}: {nome}"), Vec::new())
        }
        None => ("⏳ pendente".to_owned(), p.candidatos(i).into_iter().map(|c| SharedString::from(c.rot)).collect()),
    };
    LinhaExt {
        id: l.id.as_str().into(),
        data: comum::dia(l.data).into(),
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

/// As linhas do extrato desta conta (`None` = todas) no mês, da mais nova para a mais antiga. As pendentes de outros
/// meses são contadas à parte, para nenhuma ficar esquecida.
fn do_mes(d: &Dados, banco: Option<&Id>, mes: AnoMes, so_pend: bool) -> (Vec<usize>, usize) {
    let da_conta = |i: &usize| banco.is_none_or(|b| d.extrato[*i].banco_id.as_ref() == Some(b));
    let todas = || (0..d.extrato.len()).filter(da_conta).filter(|i| !so_pend || d.extrato[*i].conc.is_none());
    let mut v: Vec<usize> = todas().filter(|i| AnoMes::de(d.extrato[*i].data) == mes).collect();
    v.sort_by_key(|i| std::cmp::Reverse(d.extrato[*i].data));
    let fora = todas().filter(|i| d.extrato[*i].conc.is_none() && AnoMes::de(d.extrato[*i].data) != mes).count();
    (v, fora)
}

/// A conta escolhida no alto da tela; `None` = todas.
fn banco_da_tela(ui: &Principal, d: &Dados) -> Option<Id> {
    let i = usize::try_from(ui.global::<Ex>().get_banco() - 1).ok()?;
    bancos_ativos(d).nth(i).map(|b| b.id.clone())
}

pub fn mostrar(ui: &Principal, e: &AppEstado) {
    let d = &e.dados;
    let ex = ui.global::<Ex>();
    let nomes: Vec<SharedString> = bancos_ativos(d).map(|b| b.nome.as_str().into()).collect();
    ex.set_bancos(opcoes(std::iter::once("Todas as contas".into()).chain(nomes).collect()));
    let banco = banco_da_tela(ui, d);
    let na_tela = |b: &&Banco| banco.as_ref().is_none_or(|x| b.id == *x) && b.encerrado != Some(true);
    ex.set_saldos(modelo(d.bancos.iter().filter(na_tela).map(|b| linha_dif(d, b, e.hoje)).collect()));
    let (idx, fora) = do_mes(d, banco.as_ref(), e.mes, ex.get_so_pend());
    ex.set_largo(maior_palavra(idx.iter().map(|i| d.extrato[*i].desc.as_str())));
    let vazio = if d.extrato.is_empty() {
        "Importe um extrato em “Extratos das contas” para começar.".to_owned()
    } else if ex.get_so_pend() {
        format!("Nada para confirmar em {} 🎉", e.rotulo_mes())
    } else {
        format!("Nenhuma linha de extrato em {}.", e.rotulo_mes())
    };
    ex.set_vazio(vazio.into());
    let fora = if fora > 0 { format!("⏳ Há {fora} pendente(s) em outros meses.") } else { String::new() };
    ex.set_fora(fora.into());
    let p = Procura::nova(d);
    ex.set_linhas(modelo(idx.into_iter().map(|i| linha_ext(d, &p, i)).collect()));
}

/// Uma ação do extrato com "Desfazer" no aviso. `false` = não mudou nada.
pub fn com_desfazer(ui: &Principal, estado: &Estado, acao: impl FnOnce(&mut Dados) -> Option<String>) -> bool {
    comum::com_desfazer(ui, estado, |d, _| {
        let aviso = acao(d)?;
        super::categorias::categorizar_aportes(d);
        Some(aviso)
    })
}

/// O que acontece com o lançamento ligado a uma linha do extrato quando ela é excluída.
fn efeito_de_excluir(d: &Dados, l: &LinhaExtrato) -> Option<String> {
    let c = l.conc.as_ref()?;
    let (_, nome) = alvo(d, c);
    let aberto = if c.tipo == "conta" { "volta a ficar em aberto" } else { "volta a ser a receber" };
    Some(if c.tipo == "transf" {
        format!("A transferência com “{nome}” também é desfeita.")
    } else if criado(c) {
        format!("“{nome}”, que foi criado a partir dela, também é excluído.")
    } else if c.antes.as_ref().is_some_and(|a| !a.ok) {
        format!("“{nome}” {aberto}.")
    } else {
        format!("“{nome}” continua como está.")
    })
}

/// Tira a linha do extrato, soltando o que estava ligado a ela.
pub fn excluir_linha(d: &mut Dados, id: &Id) {
    desligar(d, id);
    let Some(i) = d.extrato.iter().position(|l| l.id == *id) else { return };
    let mut l = d.extrato.remove(i);
    // o que a importação mudou passa para outra linha dela, para ainda dar para desfazer
    if let Some(mudou) = l.extras.remove("importacao")
        && let Some(outra) = d.extrato.iter_mut().find(|o| o.extras.get("lote") == l.extras.get("lote"))
    {
        outra.extras.insert("importacao".into(), mudou);
    }
}

/// Exclui com a pergunta, quando mexe em outro lançamento.
pub fn perguntar_excluir(ui: &Principal, estado: &Estado, id: Id) {
    let efeito = {
        let d = &estado.borrow().dados;
        d.extrato.iter().find(|l| l.id == id).and_then(|l| efeito_de_excluir(d, l))
    };
    let (f, est) = (ui.as_weak(), estado.clone());
    let excluir = move || {
        let Some(ui) = f.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            excluir_linha(d, &id);
            Some("🗑️ Excluído".into())
        });
    };
    match efeito {
        Some(e) => super::comum::confirmar_exclusao(ui, &format!("Excluir esta linha do extrato? {e}"), excluir),
        None => excluir(),
    }
}

/// Liga a linha ao par escolhido na lista dela.
pub fn confirmar_par(ui: &Principal, estado: &Estado, id: &str, cand: i32) {
    let hoje = estado.borrow().hoje;
    com_desfazer(ui, estado, |d| {
        let i = d.extrato.iter().position(|l| l.id.as_str() == id)?;
        let c = candidatos(d, i).into_iter().nth(usize::try_from(cand).ok()?)?;
        ligar_linha(d, i, c.tipo, &c.id);
        // a aplicação ainda não tinha este movimento
        if c.tipo == Lado::Aplic && d.extrato[i].conc.is_none() {
            return Some(if lancar_na_escolhida(d, &Id(id.to_owned()), &c.id, hoje) {
                "📈 Lançado na aplicação".into()
            } else {
                "⚠️ Não coube: o resgate é maior que o saldo da aplicação nesse dia.".into()
            });
        }
        Some("🔗 Conferido com o extrato".into())
    });
}

/// "Lançar": a linha vira uma conta paga ou uma entrada.
pub fn lancar_linha(ui: &Principal, estado: &Estado, id: &str) {
    let hoje = estado.borrow().hoje;
    com_desfazer(ui, estado, |d| {
        criar_lancamento(d, &Id(id.to_owned()), hoje, crate::acesso::novo_id());
        Some("➕ Lançado".into())
    });
}

thread_local! {
    /// O arquivo lido, esperando a pessoa conferir a prévia, e o que avisar sobre a leitura.
    static PREVIA: std::cell::RefCell<Option<(Extrato, String)>> = const { std::cell::RefCell::new(None) };
    /// Lendo os prints em segundo plano; sair do perfil desiste deles.
    static LENDO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// As linhas que dá para importar (com dia e valor), da mais antiga para a mais nova.
fn em_ordem(linhas: &[LinhaLida]) -> Vec<usize> {
    let mut v: Vec<(NaiveDate, usize)> = linhas
        .iter()
        .enumerate()
        .filter(|(_, l)| l.valor.0 != 0)
        .filter_map(|(i, l)| Some((iso(&l.data)?, i)))
        .collect();
    if v.first().zip(v.last()).is_some_and(|(a, b)| a.0 > b.0) {
        v.reverse();
    }
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn ordenado(ex: Extrato) -> Extrato {
    let linhas = em_ordem(&ex.linhas).into_iter().map(|i| ex.linhas[i].clone()).collect();
    Extrato { linhas, ..ex }
}

/// A importação feita numa cópia: o que a prévia mostra é o que vai acontecer.
fn mostrar_previa(ui: &Principal, e: &AppEstado) {
    let pv = ui.global::<Pv>();
    let Some((ex, nota)) = PREVIA.with_borrow(Clone::clone) else { return };
    let d = &e.dados;
    let banco = usize::try_from(pv.get_banco() - 1).ok().and_then(|i| bancos_ativos(d).nth(i)).map(|b| b.id.clone());
    let soma = |sinal: i64| ex.linhas.iter().map(|l| l.valor).filter(|v| v.0 * sinal > 0).sum::<Centavos>();
    pv.set_entrou(soma(1).to_string().into());
    pv.set_saiu(soma(-1).to_string().into());
    let dias: Vec<NaiveDate> = ex.linhas.iter().filter_map(|l| iso(&l.data)).collect();
    let br = |x: Option<&NaiveDate>| x.map_or_else(String::new, |x| comum::dia(*x));
    pv.set_periodo(format!("de {} a {}", br(dias.iter().min()), br(dias.iter().max())).into());
    let saldo = ex.saldo.as_ref().map(|s| format!("{} em {}", s.valor, br(iso(&s.data).as_ref())));
    pv.set_saldo(saldo.unwrap_or_else(|| "o arquivo não traz".into()).into());
    let mut avisos: Vec<String> = Some(nota).filter(|n| !n.is_empty()).into_iter().collect();
    let ordem = em_ordem(&ex.linhas);
    let faltam = ex.linhas.len() - ordem.len();
    if faltam > 0 {
        avisos.push(format!("⚠️ {faltam} linha(s) sem a data ou o valor: preencha ou tire da lista para importar."));
    }
    if ex.ignoradas > 0 {
        avisos.push(format!("⚠️ {} linha(s) do arquivo não deu para ler e ficam de fora.", ex.ignoradas));
    }
    if ex.linhas.len() > 2 && (soma(1).0 == 0 || soma(-1).0 == 0) {
        avisos.push("⚠️ Só há um tipo de lançamento. Se os gastos vieram como entrada, use “Trocar os sinais”.".into());
    }
    pv.set_aviso(avisos.join("\n").into());
    let lidas = ex.linhas.clone();
    let ex = ordenado(ex);
    let (mut copia, mut n) = (d.clone(), 0);
    let r = banco.as_ref().map(|b| {
        importar(&mut copia, b, ex, (e.hoje, ""), pv.get_lancar(), &mut || {
            n += 1;
            Id(format!("previa-{n}"))
        })
    });
    pv.set_resumo(r.as_ref().map_or_else(|| "Escolha a conta deste extrato.".into(), |r| r.mensagem().into()));
    pv.set_pode(faltam == 0 && r.as_ref().is_some_and(|r| r.novas > 0 || r.saldos > 0));
    let na_ordem = |i: usize| ordem.iter().position(|x| *x == i);
    let destino = |i: usize| match r.as_ref().and_then(|r| r.linhas.get(na_ordem(i)?)) {
        None => String::new(),
        Some(None) => "já estava aqui".into(),
        Some(Some(id)) => match copia.extrato.iter().find(|l| l.id == *id).and_then(|l| l.conc.as_ref()) {
            Some(c) if criado(c) => {
                format!("➕ novo em {}", if c.tipo == "aplic" { "Aplicações" } else { "Meu Movimento" })
            }
            Some(c) if c.tipo == "transf" => format!("🔁 entre minhas contas ({})", alvo(&copia, c).1),
            Some(c) if c.tipo == "saque" => "🤝 saque de comissões: não conta de novo no mês".into(),
            Some(c) => format!("🔗 {}", alvo(&copia, c).1),
            None => "⏳ você confirma depois".into(),
        },
    };
    let editar = pv.get_editar();
    let linhas = lidas.iter().enumerate().map(|(i, l)| LinhaPv {
        id: i.to_string().into(),
        data: iso(&l.data).map_or_else(String::new, |x| if editar { data_br(x) } else { comum::dia(x) }).into(),
        desc: l.desc.as_str().into(),
        valor: match (editar, l.valor.0) {
            (false, _) => l.valor.to_string(),
            (true, 0) => String::new(),
            (true, v) => Centavos(v.abs()).numero(),
        }
        .into(),
        neg: l.valor.0 < 0,
        destino: match () {
            () if iso(&l.data).is_none() => "⚠️ falta a data".into(),
            () if l.valor.0 == 0 => "⚠️ falta o valor".into(),
            () => destino(i).into(),
        },
    });
    pv.set_linhas(comum::atualizar(&pv.get_linhas(), linhas.collect(), |l| &l.id));
}

/// Troca um campo de uma linha lida do print. O que ainda não é uma data ou um valor fica faltando.
fn corrigir(l: &mut LinhaLida, campo: &str, texto: &str) {
    match campo {
        "data" => l.data = super::contas::ler_data(texto).map_or_else(String::new, |d| d.to_string()),
        "desc" => texto.trim().clone_into(&mut l.desc),
        "valor" => {
            let v = Centavos::ler(texto).map_or(0, |v| v.0.abs());
            l.valor = Centavos(if l.valor.0 < 0 { -v } else { v });
        }
        _ => l.valor = -l.valor,
    }
}

/// Os tipos de imagem do print da tela.
const IMAGENS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

/// Escolhe o arquivo do banco (ou os prints da tela) e abre a prévia, já na conta `banco`.
pub fn escolher_e_importar(ui: &Principal, estado: &Estado, banco: Option<Id>) {
    // só em testes (build de depuração): FC_ARQUIVOS pula o diálogo, como em Enviar documentos
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_ARQUIVOS").ok()).flatten();
    if let Some(t) = teste {
        return abrir_arquivos(ui, estado, t.split(';').map(std::path::PathBuf::from).collect(), banco);
    }
    let janela = arquivos::janela(ui, "IMPORTAR EXTRATO")
        .add_filter("Extrato (OFX, CSV ou print da tela)", &[&["csv", "ofx", "txt"], &IMAGENS[..]].concat())
        .add_filter("Todos os arquivos", &["*"]);
    let est = estado.clone();
    arquivos::escolher(ui, janela.pick_files(), move |ui, l| {
        abrir_arquivos(ui, &est, l.iter().map(arquivos::caminho).collect(), banco);
    });
}

fn abrir_arquivos(ui: &Principal, estado: &Estado, arqs: Vec<std::path::PathBuf>, banco: Option<Id>) {
    let imagem = |p: &std::path::PathBuf| {
        p.extension().is_some_and(|x| IMAGENS.contains(&x.to_string_lossy().to_lowercase().as_str()))
    };
    let caminho = match arqs.as_slice() {
        [] => return,
        v if v.iter().all(imagem) => return ler_prints(ui, arqs, banco),
        [um] => um.clone(),
        _ => {
            return servicos::alertar(
                ui,
                "Escolha um arquivo do banco por vez. Só os prints da tela podem vir juntos.",
            );
        }
    };
    // um extrato de anos tem menos de 5 MB
    if std::fs::metadata(&caminho).is_ok_and(|m| m.len() > 25 * 1024 * 1024) {
        return servicos::alertar(ui, "Este arquivo é grande demais para ser um extrato.");
    }
    let lido = std::fs::read(&caminho)
        .map_err(|e| format!("Não consegui abrir o arquivo: {e}"))
        .and_then(|b| fc_import::csv::ler_extrato(&b));
    match lido {
        Ok(ex) => abrir_previa(ui, &estado.borrow(), &nome_do_arquivo(&caminho), (ordenado(ex), String::new()), banco),
        Err(erro) => servicos::alertar(ui, &erro),
    }
}

fn nome_do_arquivo(p: &std::path::Path) -> String {
    p.file_name().map_or_default(|n| n.to_string_lossy().into_owned())
}

/// Lê os prints em segundo plano (só no computador; a imagem não fica guardada) e abre a prévia para corrigir.
pub fn ler_prints(ui: &Principal, mut arqs: Vec<std::path::PathBuf>, banco: Option<Id>) {
    if LENDO.replace(true) {
        return;
    }
    arqs.sort();
    let estado = crate::acesso::tela::estado();
    let hoje = estado.borrow().hoje;
    servicos::avisar(ui, "⏳ Lendo os prints…");
    let fraca = ui.as_weak();
    let nome = if let [um] = arqs.as_slice() { nome_do_arquivo(um) } else { format!("{} prints", arqs.len()) };
    let tarefa = move || -> Result<(Extrato, String), String> {
        let mut prints = Vec::new();
        for p in &arqs {
            let nao = || format!("Não consegui abrir a imagem “{}”.", nome_do_arquivo(p));
            if std::fs::metadata(p).is_ok_and(|m| m.len() > 25 * 1024 * 1024) {
                return Err(nao());
            }
            let bytes = std::fs::read(p).map_err(|_| nao())?;
            let palavras = std::panic::catch_unwind(|| crate::leitura::palavras(&bytes)).ok().flatten();
            prints.push(fc_import::print::ler_print(&palavras.ok_or_else(nao)?, hoje));
        }
        let sem_sinal: usize = prints.iter().map(|p| p.sem_sinal).sum();
        let (ex, repetidas) = fc_import::print::juntar(prints);
        if ex.linhas.is_empty() {
            return Err("Não achei lançamentos neste print. Ele precisa mostrar a descrição e o valor de cada um, sem cortar os lados da tela.".into());
        }
        let mut nota = vec!["Lido do print: confira cada linha antes de importar.".to_owned()];
        if sem_sinal > 0 {
            nota.push(format!(
                "⚠️ {sem_sinal} linha(s) sem o sinal de entrada ou saída: confira o botão Entrou / Saiu."
            ));
        }
        if repetidas > 0 {
            nota.push(format!("{repetidas} linha(s) repetida(s) entre os prints ficaram de fora."));
        }
        Ok((ex, nota.join("\n")))
    };
    crate::trabalho::em_segundo_plano(tarefa, move |lido| {
        let Some(ui) = fraca.upgrade().filter(|_| LENDO.replace(false)) else { return };
        match lido {
            Ok(previa) => {
                abrir_previa(&ui, &crate::acesso::tela::estado().borrow(), &nome, previa, banco);
            }
            Err(erro) => servicos::alertar(&ui, &erro),
        }
    });
}

fn abrir_previa(ui: &Principal, e: &AppEstado, nome: &str, previa: (Extrato, String), banco: Option<Id>) {
    let pv = ui.global::<Pv>();
    pv.set_arquivo(nome.into());
    pv.set_editar(previa.0.print);
    pv.set_linhas(modelo(Vec::new()));
    // sem conta escolhida, a que tem o nome no arquivo ou a única que há
    let ativos: Vec<&Banco> = bancos_ativos(&e.dados).collect();
    let i = banco
        .and_then(|b| ativos.iter().position(|x| x.id == b))
        .or_else(|| ativos.iter().position(|x| nomes_combinam(&x.nome, nome)))
        .or_else(|| (ativos.len() == 1).then_some(0));
    let nomes = ativos.iter().map(|b| b.nome.as_str().into());
    pv.set_bancos(opcoes(std::iter::once("— escolha a conta —".into()).chain(nomes).collect()));
    pv.set_banco(i.and_then(|i| i32::try_from(i + 1).ok()).unwrap_or(0));
    pv.set_lancar(true);
    PREVIA.set(Some(previa));
    mostrar_previa(ui, e);
    pv.set_visivel(true);
}

pub fn fechar_previa(ui: &Principal) {
    PREVIA.set(None);
    LENDO.set(false);
    ui.global::<Pv>().set_visivel(false);
}

fn ligar_previa(ui: &Principal, estado: &Estado) {
    let pv = ui.global::<Pv>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pv.on_mudou(move || {
        if let Some(ui) = fraca.upgrade() {
            mostrar_previa(&ui, &est.borrow());
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pv.on_trocar_sinais(move || {
        let Some(ui) = fraca.upgrade() else { return };
        PREVIA.with_borrow_mut(|p| p.iter_mut().flat_map(|x| &mut x.0.linhas).for_each(|l| l.valor = -l.valor));
        mostrar_previa(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pv.on_corrigir(move |i, campo, texto| {
        let Some(ui) = fraca.upgrade() else { return };
        PREVIA.with_borrow_mut(|p| {
            let linha = usize::try_from(i).ok().zip(p.as_mut()).and_then(|(i, p)| p.0.linhas.get_mut(i));
            if let Some(l) = linha {
                corrigir(l, &campo, &texto);
            }
        });
        mostrar_previa(&ui, &est.borrow());
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pv.on_tirar(move |i| {
        let Some(ui) = fraca.upgrade() else { return };
        PREVIA.with_borrow_mut(|p| {
            if let Some((i, p)) = usize::try_from(i).ok().zip(p.as_mut())
                && i < p.0.linhas.len()
            {
                p.0.linhas.remove(i);
            }
        });
        // as linhas mudam de número: os campos são refeitos
        ui.global::<Pv>().set_linhas(modelo(Vec::new()));
        mostrar_previa(&ui, &est.borrow());
    });
    let fraca = ui.as_weak();
    pv.on_cancelar(move || {
        if let Some(ui) = fraca.upgrade() {
            fechar_previa(&ui);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    pv.on_ok(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let pv = ui.global::<Pv>();
        let (banco, hoje) = {
            let e = est.borrow();
            let i = usize::try_from(pv.get_banco() - 1).ok();
            (i.and_then(|i| bancos_ativos(&e.dados).nth(i)).map(|b| b.id.clone()), e.hoje)
        };
        let (Some(banco), true) = (banco, pv.get_pode()) else { return };
        let Some((ex, _)) = PREVIA.take() else { return };
        let ex = ordenado(ex);
        pv.set_visivel(false);
        // a lista vai para o mês e a conta do arquivo
        if let Some(ultimo) = ex.linhas.iter().filter_map(|l| iso(&l.data)).max() {
            est.borrow_mut().mes = AnoMes::de(ultimo);
        }
        super::extratos::escolher(&ui, &est.borrow(), &banco);
        let agora = chrono::Local::now().to_rfc3339();
        com_desfazer(&ui, &est, |d| {
            let r = importar(d, &banco, ex, (hoje, &agora), pv.get_lancar(), &mut crate::acesso::novo_id);
            Some(format!("📥 {}", r.mensagem()))
        });
        crate::mostrar(&ui, &est.borrow());
        super::aplic::conferir(&ui, &est);
    });
}

fn ligar_linhas(ui: &Principal, estado: &Estado) {
    let ex = ui.global::<Ex>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_conciliar(move |id, cand| {
        if let Some(ui) = fraca.upgrade() {
            confirmar_par(&ui, &est, &id, cand);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_desfazer(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        com_desfazer(&ui, &est, |d| {
            desligar(d, &Id(id.to_string()));
            Some("✅ Conciliação desfeita".into())
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_criar(move |id| {
        if let Some(ui) = fraca.upgrade() {
            lancar_linha(&ui, &est, &id);
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_excluir(move |id| {
        if let Some(ui) = fraca.upgrade() {
            perguntar_excluir(&ui, &est, Id(id.to_string()));
        }
    });
}

fn ligar_topo(ui: &Principal, estado: &Estado) {
    let ex = ui.global::<Ex>();
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_ver_extrato(move || {
        let Some(ui) = fraca.upgrade() else { return };
        let banco = banco_da_tela(&ui, &est.borrow().dados);
        super::extratos::abrir(&ui, banco.as_ref().map_or("", Id::as_str));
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
        let hoje = est.borrow().hoje;
        let feito = com_desfazer(&ui, &est, |d| {
            let ligadas = conciliar(d, true);
            let todas: Vec<Id> = d.extrato.iter().filter(|l| l.conc.is_none()).map(|l| l.id.clone()).collect();
            let novas = lancar_novas(d, &todas, hoje, &mut crate::acesso::novo_id);
            (ligadas + novas > 0).then(|| format!("⚡ {ligadas} ligado(s) · {novas} lançado(s) no app"))
        });
        if !feito {
            servicos::avisar(&ui, "Os que faltam têm mais de um par possível: escolha na lista.");
        }
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_apagar_pendentes(move || {
        let Some(ui) = fraca.upgrade() else { return };
        // só as que estão na tela: as de outro mês ou de outra conta a pessoa não está vendo
        let ids: Vec<Id> = {
            let e = est.borrow();
            let banco = banco_da_tela(&ui, &e.dados);
            do_mes(&e.dados, banco.as_ref(), e.mes, true).0.into_iter().map(|i| e.dados.extrato[i].id.clone()).collect()
        };
        let n = ids.len();
        if n == 0 {
            return;
        }
        let (fraca, est) = (fraca.clone(), est.clone());
        let pergunta = format!("Apagar {n} lançamento(s) pendente(s) deste mês? Os conciliados ficam. Depois é só importar o arquivo de novo.");
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            com_desfazer(&ui, &est, |d| {
                d.extrato.retain(|l| !ids.contains(&l.id));
                Some(format!("🗑️ {n} pendente(s) apagado(s)"))
            });
        });
    });
    let (fraca, est) = (ui.as_weak(), estado.clone());
    ex.on_igualar(move |id| {
        let Some(ui) = fraca.upgrade() else { return };
        let id = Id(id.to_string());
        let hoje = est.borrow().hoje;
        // numa cópia: diz antes se não dá, sem fazer a pergunta à toa
        let pergunta = {
            let d = &est.borrow().dados;
            let Some(b) = d.bancos.iter().find(|b| b.id == id) else { return };
            let (Some(s), Some((app, ..))) = (&b.saldo_extrato, dif_saldo(d, b, hoje)) else { return };
            igualar(&mut d.clone(), &id, hoje, crate::acesso::novo_id).map(|_| {
                let (nome, quando, saldo) = (&b.nome, comum::dia(s.data), s.valor);
                format!(
                    "Usar o saldo do extrato ({saldo}) como o saldo de “{nome}” em {quando}? No app ele está em {app}."
                )
            })
        };
        let pergunta = match pergunta {
            Ok(p) => p,
            Err(erro) => return servicos::avisar(&ui, &format!("⚠️ {erro}")),
        };
        let (fraca, est) = (fraca.clone(), est.clone());
        servicos::confirmar(&ui, &pergunta, move || {
            let Some(ui) = fraca.upgrade() else { return };
            com_desfazer(&ui, &est, |d| {
                igualar(d, &id, hoje, crate::acesso::novo_id).ok()?.then(|| "🏦 Saldo ajustado".to_owned())
            });
        });
    });
}

pub fn ligar(ui: &Principal, estado: &Estado) {
    ligar_topo(ui, estado);
    ligar_linhas(ui, estado);
    ligar_previa(ui, estado);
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

    fn vazio() -> Extrato {
        Extrato { linhas: Vec::new(), saldo: None, ignoradas: 0, cartao: false, print: false }
    }

    fn hoje() -> NaiveDate {
        "2027-01-05".parse().expect("data")
    }

    fn lida(data: &str, desc: &str, valor: i64, fitid: Option<&str>) -> LinhaLida {
        LinhaLida { data: data.into(), desc: desc.into(), valor: Centavos(valor), fitid: fitid.map(Into::into) }
    }

    #[test]
    fn print_corrigido_e_lido_de_novo_nao_repete() {
        let mut d = Dados::default();
        d.bancos.push(banco());
        let mut ex = Extrato {
            linhas: vec![
                lida("2026-12-20", "Pix recebido · MARIA EXEMPLO", 5_000, None),
                lida("", "Padana", -80, None),
            ],
            print: true,
            ..vazio()
        };
        assert_eq!(em_ordem(&ex.linhas), [0], "sem o dia, não entra");
        for (campo, texto) in [("data", "19/12/2026"), ("desc", "Padaria Azul"), ("valor", "8,00")] {
            corrigir(&mut ex.linhas[1], campo, texto);
        }
        assert_eq!(ex.linhas[1], lida("2026-12-19", "Padaria Azul", -800, None), "o valor corrigido continua saída");
        assert_eq!(em_ordem(&ex.linhas), [1, 0]);
        let mut seq = 0;
        let mut id = || {
            seq += 1;
            Id(format!("x{seq}"))
        };
        let b = Id("b".into());
        assert_eq!(importar(&mut d, &b, ordenado(ex.clone()), (hoje(), "agora"), false, &mut id).novas, 2);
        // outro print dos mesmos dias, com uma letra trocada pelo OCR
        ex.linhas[0].desc = "Pix recebido MARlA EXEMPLO".into();
        assert_eq!(importar(&mut d, &b, ordenado(ex.clone()), (hoje(), "agora"), false, &mut id).novas, 0);
        corrigir(&mut ex.linhas[1], "sinal", "");
        assert_eq!(ex.linhas[1].valor, Centavos(800));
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
            ..vazio()
        };
        let mut seq = 0;
        let mut id = || {
            seq += 1;
            Id(format!("x{seq}"))
        };
        let r = importar(&mut d, &Id("b".into()), ex(), (hoje(), "agora"), false, &mut id);
        assert_eq!((r.lidas, r.novas, r.auto, r.lancadas, r.confirmar, r.saldos), (2, 2, 1, 0, 1, 0));
        assert!(d.contas[0].paga || !d.cfg.pagar_ao_conciliar, "conciliar marca como paga");
        assert_eq!(d.bancos[0].saldo_extrato.as_ref().map(|s| s.valor), Some(Centavos(-30_000)));
        // de novo: nada novo
        let r = importar(&mut d, &Id("b".into()), ex(), (hoje(), "agora"), false, &mut id);
        assert_eq!((r.novas, r.mensagem().as_str()), (0, "0 lançamento(s) importado(s) · 2 já estava(m) aqui."));
        // saldo: extrato −300 = app (1.000 − 1.500 pago) + pendente (+200) − 0 → diferença −0
        let (app, pend, dif) = dif_saldo(&d, &d.bancos[0], hoje()).expect("tem saldo");
        assert_eq!((app, pend), (Centavos(-50_000), Centavos(20_000)));
        assert_eq!(dif, Centavos(0));
        // a linha sem par vira entrada recebida; desfazer apaga a entrada criada
        let pix = d.extrato.iter().find(|l| l.conc.is_none()).expect("pendente").id.clone();
        criar_lancamento(&mut d, &pix, hoje(), Id("r1".into()));
        assert_eq!((d.receb.len(), d.receb[0].recebido), (1, true));
        desligar(&mut d, &pix);
        assert_eq!(d.receb.len(), 0);
        // desconciliar a conta existente devolve o estado de antes
        let alug = d.extrato.iter().find(|l| l.conc.is_some()).expect("conciliada").id.clone();
        desligar(&mut d, &alug);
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
            ..vazio()
        };
        guardar_fim(&mut d, &b, AnoMes::new(2026, 11), Some(Centavos(1)), hoje(), crate::acesso::novo_id);
        let r = importar(&mut d, &b, ex(), (hoje(), "agora"), false, &mut id);
        assert_eq!((r.saldos, r.novas), (1, 3));
        let fins: Vec<_> = d.saldos.iter().map(|s| (s.mes, s.fim)).collect();
        // novembro já estava digitado; janeiro não acabou
        assert_eq!(
            fins,
            [(AnoMes::new(2026, 11), Some(Centavos(1))), (AnoMes::new(2026, 12), Some(Centavos(105_000)))]
        );
        assert_eq!(d.extrato[0].desc, "LUZ", "guarda do mais antigo para o mais novo");
        let mut volta = d.clone();
        let lote = ultima_importacao(&volta, &b).expect("há uma importação");
        let primeira = volta.extrato[0].id.clone();
        excluir_linha(&mut volta, &primeira);
        desfazer_importacao(&mut volta, &b, &lote, hoje());
        assert_eq!(volta.saldos, d.saldos[..1], "o de novembro, digitado, fica");
        assert!(volta.extrato.is_empty() && volta.bancos[0].saldo_extrato.is_none());
        assert!(d.extrato[2].extras.contains_key("saldo"));
        assert_eq!(importar(&mut d, &b, ex(), (hoje(), "agora"), false, &mut id).saldos, 0);
    }

    #[test]
    fn igualar_usa_o_saldo_do_extrato_a_partir_desse_dia() {
        let (id, hoje) = (Id("b".into()), "2026-12-20".parse::<NaiveDate>().expect("data"));
        let dia = |x: u32| NaiveDate::from_ymd_opt(2026, 12, x).expect("data");
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        d.bancos[0].saldo_extrato = Some(SaldoEm { data: dia(15), valor: Centavos(98_000), extras: Extras::default() });
        assert_eq!(dif_saldo(&d, &d.bancos[0], hoje).map(|x| x.2), Some(Centavos(-2_000)));
        assert_eq!(igualar(&mut d, &id, hoje, crate::acesso::novo_id), Ok(true));
        assert_eq!(dif_saldo(&d, &d.bancos[0], hoje).map(|x| x.2), Some(Centavos(0)));
        let saldo = |d: &Dados, x: u32| saldo_real(d, &d.bancos[0], dia(x), hoje);
        assert_eq!((saldo(&d, 14), saldo(&d, 20)), (Centavos(100_000), Centavos(98_000)), "o de antes não muda");
        // um saldo digitado depois do extrato não se perde
        guardar_parcial(&mut d, &id, Some(Centavos(90_000)), dia(18), hoje, crate::acesso::novo_id);
        assert!(igualar(&mut d, &id, hoje, crate::acesso::novo_id).unwrap_err().contains("18/12/2026"));
        assert_eq!(saldo(&d, 20), Centavos(90_000));
    }

    #[test]
    fn entrada_conciliada_cai_no_dia_do_extrato() {
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        d.receb = serde_json::from_value(serde_json::json!([
            { "id": "r", "desc": "Salário", "valor": 300_000, "data": "2026-12-05" }
        ]))
        .expect("entrada");
        let ex = Extrato { linhas: vec![lida("2026-12-07", "SALARIO", 300_000, None)], ..vazio() };
        importar(&mut d, &Id("b".into()), ex, (hoje(), "agora"), false, &mut crate::acesso::novo_id);
        assert_eq!((d.receb[0].recebido, d.receb[0].recebido_em()), (true, "2026-12-07".parse().ok()));
        let linha = d.extrato[0].id.clone();
        desligar(&mut d, &linha);
        assert_eq!((d.receb[0].recebido, d.receb[0].recebido_em()), (false, None));
    }

    /// O dinheiro que passa de uma conta para outra não é gasto nem entrada, em qualquer ordem de importação.
    #[test]
    fn transferencia_entre_as_minhas_contas_nao_vira_entrada() {
        let mut nu = banco();
        (nu.id, nu.nome) = (Id("n".into()), "Nubank".into());
        let zero = Dados { bancos: vec![banco(), nu], ..Dados::default() };
        let (b, n) = (Id("b".into()), Id("n".into()));
        let mut id = crate::acesso::novo_id;
        let sai =
            |dia: &str| Extrato { linhas: vec![lida(dia, "PIX ENVIADO JOSE DA SILVA", -50_000, None)], ..vazio() };
        let entra = |dia: &str| Extrato {
            linhas: vec![lida(dia, "Transferência recebida pelo Pix - JOSE DA SILVA", 50_000, None)],
            ..vazio()
        };
        let mut d = zero.clone();
        importar(&mut d, &b, sai("2026-12-10"), (hoje(), "agora"), true, &mut id);
        assert_eq!(d.contas.len(), 1, "sem o outro lado, ainda parece um gasto");
        importar(&mut d, &n, entra("2026-12-10"), (hoje(), "agora"), true, &mut id);
        assert_eq!((d.contas.len(), d.receb.len()), (0, 0));
        // desfazer a segunda importação devolve o gasto
        let lote = ultima_importacao(&d, &n).expect("importação");
        let mut volta = d.clone();
        desfazer_importacao(&mut volta, &n, &lote, hoje());
        assert_eq!((volta.contas.len(), volta.extrato.len()), (1, 1));
        // a entrada primeiro
        let mut d = zero;
        importar(&mut d, &n, entra("2026-12-10"), (hoje(), "agora"), true, &mut id);
        importar(&mut d, &b, sai("2026-12-10"), (hoje(), "agora"), true, &mut id);
        assert_eq!((d.contas.len(), d.receb.len(), d.extrato.len()), (0, 0, 2));
        // depois de conhecida, basta um dos extratos; o outro, quando chega, não repete
        importar(&mut d, &n, entra("2026-12-15"), (hoje(), "agora"), true, &mut id);
        assert_eq!((d.contas.len(), d.receb.len(), d.extrato.len()), (0, 0, 4));
        importar(&mut d, &b, sai("2026-12-15"), (hoje(), "agora"), true, &mut id);
        assert_eq!((d.contas.len(), d.receb.len(), d.extrato.len()), (0, 0, 4));
    }

    /// Uma importação preenche o resto: gasto, entrada, comissão e aplicação, cada um no seu lugar, e o saldo bate.
    #[test]
    fn importar_lanca_em_todas_as_telas() {
        let mut d = Dados { bancos: vec![banco()], ..Dados::default() };
        let b = Id("b".into());
        d.aplic = serde_json::from_value(serde_json::json!([{ "id": "a", "nome": "Porquinho", "bancoId": "b" }]))
            .expect("aplicação");
        let venc = "2026-12-12".parse().expect("data");
        d.contas.push(Conta::nova(Id("diarista".into()), "Diarista".into(), Centavos(15_000), venc));
        let ex = || Extrato {
            linhas: vec![
                lida("2026-12-10", "PADARIA CENTRAL", -1_000, None),
                lida("2026-12-10", "PADARIA CENTRAL", -1_000, None),
                lida("2026-12-11", "PIX RECEBIDO SHOPEE", 5_000, None),
                lida("2026-12-12", "PIX ENVIADO MARIA", -15_000, None),
                lida("2026-12-13", "APLICACAO RDB", -20_000, None),
            ],
            saldo: Some(Saldo { valor: Centavos(68_000), data: "2026-12-13".into() }),
            ..vazio()
        };
        let mut id = crate::acesso::novo_id;
        let antes = d.clone();
        let r = importar(&mut d, &b, ex(), (hoje(), "agora"), true, &mut id);
        assert_eq!((r.novas, r.lancadas, r.confirmar), (5, 3, 1), "a de R$ 150 pode ser a diarista");
        assert_eq!((d.contas.len(), d.receb.len(), d.aplic[0].movs.len()), (3, 0, 1), "o PIX da Shopee é saque");
        assert_eq!(dif_saldo(&d, &d.bancos[0], hoje()).map(|x| x.2), Some(Centavos(0)));
        // o mesmo arquivo de novo, e o OFX do mesmo período com outras palavras: nada repete
        assert_eq!(importar(&mut d, &b, ex(), (hoje(), "agora"), true, &mut id).novas, 0);
        let mut ofx = ex();
        for (i, l) in ofx.linhas.iter_mut().enumerate() {
            l.fitid = Some(format!("f{i}"));
        }
        ofx.linhas[0].desc = "COMPRA PADARIA CENTRAL 10/12".into();
        assert_eq!(importar(&mut d, &b, ofx, (hoje(), "agora"), true, &mut id).novas, 0);
        // desfazer a importação inteira volta tudo como estava antes dela
        let mut volta = d.clone();
        let lote = ultima_importacao(&volta, &b).expect("há uma importação");
        assert_eq!(desfazer_importacao(&mut volta, &b, &lote, hoje()), 5);
        volta.cfg.extras.remove("ultimaImportacao");
        assert_eq!(volta, antes);
        assert_eq!(ultima_importacao(&volta, &b), None);
        // excluir a linha tira também o que ela criou
        let aplicada = d.extrato.iter().find(|l| l.desc.contains("RDB")).expect("linha").id.clone();
        excluir_linha(&mut d, &aplicada);
        assert_eq!((d.aplic[0].movs.len(), d.extrato.len()), (0, 4));
    }

    /// Duas aplicações no banco e o texto não diz qual: espera a escolha, e o dinheiro sai uma vez só.
    #[test]
    fn aplicacao_sem_nome_no_extrato_espera_a_escolha() {
        let id = |t: &str| Id(t.into());
        let mut d = Dados {
            bancos: serde_json::from_value(
                serde_json::json!([{ "id": "b", "nome": "Inter", "saldoInicial": 100_000 }]),
            )
            .unwrap(),
            aplic: serde_json::from_value(serde_json::json!([
                { "id": "a", "nome": "Viagem", "bancoId": "b" }, { "id": "z", "nome": "Casa", "bancoId": "b" }
            ]))
            .unwrap(),
            extrato: serde_json::from_value(serde_json::json!([
                { "id": "1", "bancoId": "b", "data": "2026-12-10", "desc": "APLICACAO RDB", "valor": -30_000 }
            ]))
            .unwrap(),
            ..Dados::default()
        };
        assert_eq!(lancar_novas(&mut d, &[id("1")], hoje(), &mut || id("n")), 0);
        assert!(d.contas.is_empty(), "não vira gasto sozinha");
        assert!(lancar_na_escolhida(&mut d, &id("1"), &id("z"), hoje()));
        assert_eq!((d.aplic[1].movs.len(), saldo_real(&d, &d.bancos[0], hoje(), hoje()).0), (1, 70_000));
        desligar(&mut d, &id("1"));
        assert!(d.aplic[1].movs.is_empty() && d.extrato[0].conc.is_none());
    }
}
