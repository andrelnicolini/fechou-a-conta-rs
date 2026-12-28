//! Modo demonstração (`semearDemo`): uma família fictícia com 12 meses de histórico relativos a `hoje`.
//! Relógio (`hoje`) e sorteio de ids (`novo_id`) entram de fora, para o teste ser reproduzível.
//! Só roda sobre um `Dados` de demonstração: nunca sobre os dados reais (quem chama garante).

use chrono::Datelike;
use chrono::NaiveDate;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::data::{AnoMes, add_dias, dia_no_mes};
use crate::dinheiro::Centavos;
use crate::entidades::{Dados, SaldoEm};
use crate::id::Id;
use crate::regras::cartao::sincronizar_faturas;
use crate::regras::categorizacao::aprender;
use crate::regras::conciliacao::{conciliar, saldo_real};

/// Monta uma entidade a partir do JSON (mesmos campos do original; dinheiro em centavos).
fn de<T: DeserializeOwned>(v: Value) -> T {
    serde_json::from_value(v).expect("entidade da demonstração")
}

fn c(reais: f64) -> i64 {
    Centavos::de_reais(reais).0
}

/// Preenche `d` (que já tem as categorias e fontes padrão) com os dados da demonstração.
#[allow(clippy::too_many_lines)] // espelho de semearDemo, bloco por bloco
pub fn semear_demo(d: &mut Dados, hoje: NaiveDate, novo_id: &mut dyn FnMut() -> Id) {
    let m0 = AnoMes::de(hoje);
    let mes = |n: i32| m0.somar(n);
    let cat = |d: &Dados, nome: &str| d.cats.iter().find(|c| c.nome == nome).map(|c| c.id.clone());
    let itau = novo_id();
    let nu = novo_id();
    d.bancos = vec![
        de(
            json!({ "id": itau, "nome": "Itaú", "tipo": "Corrente", "agencia": "0123", "conta": "45678-9", "saldoInicial": c(4200.0) }),
        ),
        de(
            json!({ "id": nu, "nome": "Nubank", "tipo": "Corrente", "agencia": "0001", "conta": "9876543-2", "saldoInicial": c(900.0) }),
        ),
    ];
    for (nome, lim) in [("Alimentação", 1600.0), ("Lazer", 450.0), ("Transporte", 700.0), ("Saúde", 1800.0)] {
        if let Some(k) = d.cats.iter_mut().find(|k| k.nome == nome) {
            k.limite = Some(Centavos::de_reais(lim));
        }
    }
    if let Some(p) = d.plats.iter_mut().find(|p| p.nome == "Salário") {
        p.lembrete = Some(5);
    }
    let pago = |venc: NaiveDate| venc < hoje;

    // contas fixas com 12 meses de histórico
    let fixas = [
        ("Aluguel", 1850.0, 10, "Moradia"),
        ("Condomínio", 620.0, 10, "Moradia"),
        ("Escola dos filhos", 1380.0, 5, "Educação"),
        ("Plano de saúde", 1040.0, 20, "Saúde"),
        ("Internet e celular", 189.9, 15, "Internet e telefone"),
    ];
    d.fixas = Vec::new();
    d.contas = Vec::new();
    for (desc, valor, dia, nome_cat) in fixas {
        let fx = novo_id();
        let cat_id = cat(d, nome_cat);
        d.fixas.push(de(json!({ "id": fx, "desc": desc, "valor": c(valor), "dia": dia, "catId": cat_id, "bancoId": itau, "geradoAte": m0, "ativo": true })));
        for i in -11..=0 {
            let venc = dia_no_mes(mes(i), dia);
            let atrasa = i == 0 && ["Aluguel", "Condomínio", "Escola dos filhos"].contains(&desc);
            d.contas.push(de(
                json!({ "id": novo_id(), "desc": desc, "valor": c(valor), "venc": venc, "paga": pago(venc) && !atrasa,
                "catId": cat_id, "bancoId": itau, "fixaId": fx }),
            ));
        }
    }
    // contas do dia a dia, variando um pouco de mês a mês
    let vari: [(&str, [f64; 6], u32, &str); 6] = [
        ("Conta de luz", [212.0, 238.0, 196.0, 251.0, 228.0, 243.0], 12, "Energia"),
        ("Conta de água", [98.0, 112.0, 104.0, 121.0, 95.0, 109.0], 18, "Água"),
        ("Supermercado Bom Preço", [742.0, 815.0, 688.0, 903.0, 776.0, 834.0], 8, "Alimentação"),
        ("Feira e padaria", [210.0, 186.0, 240.0, 225.0, 198.0, 231.0], 22, "Alimentação"),
        ("Posto Shell", [320.0, 290.0, 355.0, 310.0, 340.0, 365.0], 14, "Transporte"),
        ("Farmácia São João", [86.0, 142.0, 64.0, 118.0, 97.0, 156.0], 16, "Saúde"),
    ];
    for (desc, valores, dia, nome_cat) in vari {
        let cat_id = cat(d, nome_cat);
        for i in -11..=0_i32 {
            let venc = dia_no_mes(mes(i), dia);
            let mut v = json!({ "id": novo_id(), "desc": desc, "valor": c(valores[usize::try_from((i + 12) % 6).unwrap_or(0)]), "venc": venc,
                "paga": pago(venc), "catId": cat_id, "bancoId": nu });
            if desc.contains("Supermercado") || desc.contains("Farmácia") {
                v["nota"] = json!({ "loja": desc });
            }
            d.contas.push(de(v));
        }
    }
    // uma conta atrasada e uma vencendo nos próximos dias, para aparecerem os avisos
    let (impostos, transporte, saude) = (cat(d, "Impostos"), cat(d, "Transporte"), cat(d, "Saúde"));
    d.contas.push(de(json!({ "id": novo_id(), "desc": "IPVA — 3ª parcela", "valor": c(486.3), "venc": add_dias(hoje, -2), "paga": false, "catId": impostos, "bancoId": itau })));
    d.contas.push(de(json!({ "id": novo_id(), "desc": "Seguro do carro", "valor": c(312.5), "venc": add_dias(hoje, 2), "paga": false, "catId": transporte, "bancoId": itau,
        "obs": "Boleto chega por e-mail" })));
    d.contas.push(de(json!({ "id": novo_id(), "desc": "Dentista — Dra. Paula", "valor": c(350.0), "venc": add_dias(hoje, 9), "paga": false, "catId": saude, "bancoId": nu })));
    // compra com nota fiscal e itens (para "Onde gastei" e "Com o que gastei")
    if let Some(merc) = d.contas.iter_mut().find(|x| x.desc.starts_with("Supermercado") && AnoMes::de(x.venc) == m0) {
        merc.nota = Some(de(
            json!({ "loja": "Supermercado Bom Preço", "cnpj": "12345678000190", "cidade": "Campinas/SP", "modelo": "NFC-e", "itens": [
            { "desc": "Arroz 5 kg", "qtd": 2, "valor": c(55.8) }, { "desc": "Feijão carioca 1 kg", "qtd": 3, "valor": c(26.7) },
            { "desc": "Café 500 g", "qtd": 2, "valor": c(39.8) }, { "desc": "Carne (patinho) kg", "qtd": 2.4, "valor": c(105.6) },
            { "desc": "Leite integral 1 L", "qtd": 12, "valor": c(64.8) }, { "desc": "Frutas e verduras", "qtd": 1, "valor": c(87.4) }] }),
        ));
    }
    // entradas
    d.receb = Vec::new();
    for i in -11..=0 {
        let data = dia_no_mes(mes(i), 5);
        d.receb.push(de(json!({ "id": novo_id(), "desc": "Salário", "valor": c(9200.0), "data": data, "recebido": data <= hoje && i < 0, "origem": "Salário", "bancoId": itau })));
        if i % 2 == 0 {
            let d2 = dia_no_mes(mes(i), 20);
            d.receb.push(de(json!({ "id": novo_id(), "desc": "Consultoria — projeto", "valor": c(1800.0), "data": d2, "recebido": d2 <= hoje, "origem": "Outra", "bancoId": nu })));
        }
    }
    d.receb.push(de(json!({ "id": novo_id(), "desc": "Venda de roupas usadas", "valor": c(240.0), "data": dia_no_mes(mes(-1), 11), "recebido": true,
        "origem": "Mercado Livre", "bancoId": nu })));
    // cartão de crédito com compras parceladas
    let cartao = novo_id();
    d.cartoes = vec![de(
        json!({ "id": cartao, "nome": "Nubank", "fecha": 3, "vence": 10, "limite": c(9000.0), "bancoId": nu, "apelido": "Dia a dia", "final4": "4321", "bandeira": "mastercard" }),
    )];
    let livraria = dia_no_mes(m0, hoje.day().saturating_sub(3).max(1));
    let compras = [
        ("Geladeira frost free", "Moradia", 3890.0, dia_no_mes(mes(-2), 15), 10),
        ("Restaurante — aniversário", "Lazer", 286.4, dia_no_mes(mes(-1), 23), 1),
        ("Streaming (TV)", "Lazer", 55.9, dia_no_mes(mes(-1), 2), 1),
        ("Óculos de grau", "Saúde", 980.0, dia_no_mes(mes(-1), 7), 4),
        ("Livraria", "Educação", 148.0, livraria, 1),
    ];
    d.compras = compras
        .iter()
        .map(|(desc, nome_cat, valor, data, n)| {
            de(json!({ "id": novo_id(), "cartaoId": cartao, "desc": desc, "catId": cat(d, nome_cat), "valor": c(*valor), "data": data, "parcelas": n }))
        })
        .collect();
    // aplicações
    let movs = |inicio: f64, mensal: f64| -> Value {
        let mut v = vec![json!({ "data": dia_no_mes(mes(-5), 6), "valor": c(inicio) })];
        v.extend((-4..=0).map(|i| json!({ "data": dia_no_mes(mes(i), 6), "valor": c(mensal) })));
        Value::Array(
            v.into_iter().filter(|x| x["data"].as_str().is_some_and(|s| s <= hoje.to_string().as_str())).collect(),
        )
    };
    d.aplic = vec![
        de(
            json!({ "id": novo_id(), "nome": "Reserva de emergência", "tipo": "CDB", "bancoId": itau, "meta": c(30000.0), "movs": movs(14500.0, 800.0) }),
        ),
        de(
            json!({ "id": novo_id(), "nome": "Aposentadoria", "tipo": "Tesouro Direto", "bancoId": itau, "meta": null, "movs": movs(22000.0, 500.0) }),
        ),
        de(
            json!({ "id": novo_id(), "nome": "Viagem de férias", "tipo": "Caixinha", "bancoId": nu, "meta": c(8000.0), "movs": movs(1500.0, 400.0) }),
        ),
    ];
    // chaves PIX (fictícias)
    d.pix = [
        ("Minha chave (e-mail)", "E-mail", "familia.exemplo@email.com", "Itaú", "minha"),
        ("Meu celular", "Telefone", "(11) 98765-4321", "Nubank", "minha"),
        ("Escola Pequeno Saber", "CNPJ", "12.345.678/0001-90", "Bradesco", "favorecido"),
        ("Diarista — Dona Cida", "Telefone", "(11) 91234-5678", "Caixa", "favorecido"),
    ]
    .iter()
    .map(|(nome, tipo, chave, banco, dono)| {
        de(json!({ "id": novo_id(), "nome": nome, "tipo": tipo, "chave": chave, "banco": banco, "dono": dono }))
    })
    .collect();
    // extrato do mês: uns batem com contas (conciliação automática), outros ficam pendentes
    d.extrato = Vec::new();
    for (dia, desc, valor, banco) in [
        (5, "TED RECEBIDA EMPRESA EXEMPLO LTDA", 9200.0, &itau),
        (5, "BOLETO ESCOLA PEQUENO SABER", -1380.0, &itau),
        (10, "PAGTO ALUGUEL IMOBILIARIA", -1850.0, &itau),
        (10, "DEB AUTOMATICO CONDOMINIO", -620.0, &itau),
        (3, "TARIFA PACOTE SERVICOS", -42.9, &itau),
        (2, "PIX RECEBIDO JOAO SILVA", 150.0, &itau),
    ] {
        let data = dia_no_mes(m0, dia);
        if data <= hoje {
            d.extrato
                .push(de(json!({ "id": novo_id(), "bancoId": banco, "data": data, "desc": desc, "valor": c(valor) })));
        }
    }
    // categorias aprendidas
    for (desc, nome_cat) in [
        ("Supermercado Bom Preço", "Alimentação"),
        ("Posto Shell", "Transporte"),
        ("Farmácia São João", "Saúde"),
        ("Conta de luz", "Energia"),
    ] {
        if let Some(k) = cat(d, nome_cat) {
            aprender(d, desc, &k);
        }
    }
    if d.cfg.extras.get("nome").and_then(Value::as_str).is_none_or(str::is_empty) {
        d.cfg.extras.insert("nome".into(), "Família Exemplo".into());
    }
    d.cfg.demo_pronto = Some(true);
    sincronizar_faturas(d, novo_id);
    conciliar(d, true);
    // saldo de hoje realista: Itaú ~ R$ 6.850 e Nubank ~ R$ 2.340 (o saldo inicial absorve o movimento)
    for (i, alvo) in [(0, 6850.0), (1, 2340.0)] {
        let s = saldo_real(d, &d.bancos[i], hoje, hoje);
        d.bancos[i].saldo_inicial = d.bancos[i].saldo_inicial + Centavos::de_reais(alvo) - s;
    }
    // saldo do extrato que "bate" com o app (aparece como ✅ na conciliação)
    let pendente: Centavos =
        d.extrato.iter().filter(|l| l.conc.is_none() && l.banco_id.as_ref() == Some(&itau)).map(|l| l.valor).sum();
    let valor = saldo_real(d, &d.bancos[0], hoje, hoje) + pendente;
    d.bancos[0].saldo_extrato = Some(SaldoEm { data: hoje, valor, extras: serde_json::Map::new() });
}
