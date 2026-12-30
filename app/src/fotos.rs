//! Só no build de depuração: `FC_FOTOS=<pasta>` abre os dados de exemplo sem mostrar a janela, salva uma foto de cada
//! tela e sai. `FC_FOTOS_LARGURA`/`FC_FOTOS_ALTURA` mudam o tamanho; `FC_FOTOS_SO=contas,config` escolhe as telas;
//! `FC_FOTOS_ANOS=5` repete os exemplos por 5 anos e anota em `tempos.txt` quanto cada tela leva para abrir;
//! `FC_FOTOS_ESCURO=1` usa o modo escuro.

use std::path::PathBuf;
use std::time::Duration;

use slint::platform::{PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize, SharedString, Timer};

use crate::registro::{MENU, RELATORIOS};
use crate::{Ac, Cf, Ct, Principal};

fn numero(nome: &str, padrao: u32) -> u32 {
    std::env::var(nome).ok().and_then(|v| v.parse().ok()).unwrap_or(padrao)
}

fn salvar(ui: &Principal, arq: &std::path::Path) {
    let foto = match ui.window().take_snapshot() {
        Ok(f) => f,
        Err(e) => return eprintln!("{}: {e}", arq.display()),
    };
    if let Err(e) =
        image::save_buffer(arq, foto.as_bytes(), foto.width(), foto.height(), image::ExtendedColorType::Rgba8)
    {
        eprintln!("{}: {e}", arq.display());
    }
}

/// Digita uma tecla a cada 60 ms ("\n" é o Enter e "\u{19}", o Shift + Tab), cada uma depois da anterior, como no teclado.
fn teclar(ui: &Principal, texto: &'static str) {
    let Some(c) = texto.chars().next() else { return };
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(60), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let text = SharedString::from(c);
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        teclar(&ui, &texto[c.len_utf8()..]);
    });
}

/// Repete os lançamentos de exemplo (12 meses) para trás até completar `anos`, três vezes cada um: perto de 70 contas
/// por mês.
fn encher(ui: &Principal, anos: i32) {
    use fc_core::data::add_meses;
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    let d = &mut e.dados;
    let (contas, receb, extrato) = (d.contas.clone(), d.receb.clone(), d.extrato.clone());
    for vez in 1..anos * 3 {
        let m = -12 * (vez / 3);
        d.contas.extend(contas.iter().cloned().map(|mut c| {
            (c.id, c.venc) = (crate::acesso::novo_id(), add_meses(c.venc, m));
            c.paga_em = c.paga_em.map(|p| add_meses(p, m));
            c
        }));
        d.receb.extend(receb.iter().cloned().map(|mut r| {
            (r.id, r.data) = (crate::acesso::novo_id(), add_meses(r.data, m));
            r
        }));
        d.extrato.extend(extrato.iter().cloned().map(|mut l| {
            (l.id, l.data, l.conc) = (crate::acesso::novo_id(), add_meses(l.data, m), None);
            l
        }));
    }
    anotar(&format!("contas {}, entradas {}, extrato {}", d.contas.len(), d.receb.len(), d.extrato.len()));
    crate::mostrar(ui, &e);
}

fn anotar(linha: &str) {
    use std::io::Write;
    let Some(p) = std::env::var_os("FC_FOTOS").map(|p| PathBuf::from(p).join("tempos.txt")) else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{linha}");
    }
}

/// Para o mouse em `FC_FOTOS_MOUSE=x,y`.
fn mover(ui: &Principal) {
    let xy = std::env::var("FC_FOTOS_MOUSE").unwrap_or_else(|_| "700,520".into());
    let Some((x, y)) = xy.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?))) else { return };
    ui.window().dispatch_event(WindowEvent::PointerMoved { position: LogicalPosition::new(x, y) });
}

/// Um clique de verdade, com o mouse, na posição medida na foto de 1366 de largura.
fn clicar_em(ui: &Principal, x: f32, y: f32) {
    // a foto conta os pontos da tela; o clique, os do app, que mudam com o zoom do Windows
    let zoom = ui.window().scale_factor();
    let (position, button) = (LogicalPosition::new(x / zoom, y / zoom), PointerEventButton::Left);
    ui.window().dispatch_event(WindowEvent::PointerMoved { position });
    ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
    ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
}

/// Clica em Meu Movimento, na barra lateral; bloqueado, o clique não pode chegar lá e a foto sai no Dashboard.
fn clicar_no_menu(ui: &Principal, bloqueado: bool) {
    ui.global::<Ac>().set_fase(if bloqueado { "cadeado" } else { "app" }.into());
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(200), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let position = LogicalPosition::new(100.0, 150.0);
        let button = PointerEventButton::Left;
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
        ui.window().dispatch_event(WindowEvent::PointerPressed { position, button });
        ui.window().dispatch_event(WindowEvent::PointerReleased { position, button });
        ui.global::<Ac>().set_fase("app".into());
    });
}

/// Duas comissões na lista: uma recebida e outra ainda sem validação.
fn com_comissoes(ui: &Principal) {
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    for (produto, validacao, data, recebido) in
        [("Perfume Essencial 100 ml", "05/12/2026", "20/12/2026", true), ("Batom", "", "30/12/2026", false)]
    {
        let f = crate::telas::comissoes::Formulario {
            fonte: Some("Mercado Livre".into()),
            produto: produto.into(),
            venda: "1.200,00".into(),
            pct: "12,5".into(),
            valor: "150,00".into(),
            validacao: validacao.into(),
            data: data.into(),
            recebido,
            ..Default::default()
        };
        let hoje = e.hoje;
        let _ = crate::telas::comissoes::salvar(&mut e.dados, &f, None, hoje, crate::acesso::novo_id);
    }
    crate::mostrar(ui, &e);
}

/// Dados inventados para as funções novas: 12 meses de comissões, bens, dívidas, metas, etiquetas, garantia, preços…
/// Os produtos à venda e três vendas: uma no banco, uma a receber atrasada e uma no saldo da plataforma.
fn meus_produtos(d: &mut fc_core::entidades::Dados, hoje: chrono::NaiveDate, banco: fc_core::id::Id) {
    use fc_core::data::add_dias;
    use fc_core::dinheiro::Centavos;
    use fc_core::regras::produtos::{Destino, Produto, Venda, guardar, vender};
    let l = serde_json::json!([
        { "id": "p1", "nome": "Dom Casmurro", "tipo": "Livro", "preco": 3_500, "custo": 1_200, "qtd": 1, "estado": "Usado", "autor": "Machado de Assis", "editora": "Editora Exemplo", "ano": "2008", "isbn": "9780000000002",
          "anuncios": [{ "onde": "Shopee", "link": "https://exemplo.com/1" }, { "onde": "Mercado Livre", "link": "https://exemplo.com/2" }] },
        { "id": "p2", "nome": "Caderno costurado à mão", "tipo": "Artesanato", "preco": 4_900, "custo": 1_800, "qtd": 6, "estado": "Novo", "anuncios": [{ "onde": "Shopee", "link": "https://exemplo.com/3" }] },
        { "id": "p3", "nome": "Relógio de parede dos anos 60", "tipo": "Item único", "preco": 28_000, "custo": 9_000, "qtd": 1, "estado": "Usado", "reservado": true, "anuncios": [{ "onde": "Mercado Livre", "link": "" }] },
        { "id": "p4", "nome": "Coleção de discos de vinil", "tipo": "Item único", "preco": 45_000, "qtd": 1, "estado": "Usado", "anuncios": [] },
        { "id": "p5", "nome": "Marcador de páginas personalizado", "tipo": "Artesanato", "preco": 1_200, "custo": 300, "qtd": null, "anuncios": [{ "onde": "Shopee", "link": "https://exemplo.com/4" }] },
        { "id": "p6", "nome": "Box de romances policiais", "tipo": "Livro", "preco": 12_000, "custo": 13_000, "qtd": 1, "estado": "Seminovo", "autor": "Vários autores" },
        { "id": "p7", "nome": "Enciclopédia ilustrada", "tipo": "Livro", "preco": 9_000, "custo": 2_000, "qtd": 1, "estado": "Usado" }]);
    let l: Vec<Produto> = serde_json::from_value(l).unwrap_or_default();
    guardar(d, l);
    let venda = |dias: i64, valor: i64, taxa: i64, onde: &str| Venda {
        data: add_dias(hoje, -dias),
        qtd: 1,
        valor: Centavos(valor),
        taxa: Centavos(taxa),
        frete: Centavos(500),
        onde: onde.into(),
        ..Venda::default()
    };
    let novo = &mut crate::acesso::novo_id;
    for (id, v, destino) in [
        ("p7", venda(9, 9_000, 1_260, "Mercado Livre"), Destino::Banco(banco.clone())),
        ("p6", venda(6, 12_000, 0, ""), Destino::AReceber(banco, add_dias(hoje, -1))),
        ("p5", venda(2, 1_200, 200, "Shopee"), Destino::Plataforma),
    ] {
        let _ = vender(d, id, v, destino, novo);
    }
}

#[allow(clippy::too_many_lines, reason = "a lista dos exemplos")]
fn com_novidades(ui: &Principal) {
    use fc_core::data::dia_no_mes;
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    if e.dados.contas.iter().any(|c| c.id.as_str() == "nv-tv") {
        return;
    }
    let (hoje, mes) = (e.hoje, e.mes);
    let d = &mut e.dados;
    let ids: Vec<(String, String)> = d.cats.iter().map(|c| (c.nome.clone(), c.id.as_str().to_owned())).collect();
    let cat = |nome: &str| ids.iter().find(|c| c.0 == nome).map(|c| c.1.clone());
    let banco = d.bancos[0].id.as_str().to_owned();
    let dia = |m: i32, n: u32| dia_no_mes(mes.somar(m), n).to_string();
    let conta = |id: String, desc: &str, valor: i64, venc: String, mais: serde_json::Value| {
        let mut c = serde_json::json!({ "id": id, "desc": desc, "valor": valor, "venc": venc, "paga": true, "catId": cat("Alimentação"), "bancoId": banco });
        c.as_object_mut().unwrap().extend(mais.as_object().cloned().unwrap_or_default());
        serde_json::from_value(c).expect("conta de exemplo")
    };
    for i in 0..12 {
        let v = if i == 0 { 5_990 } else { 4_490 };
        d.contas.push(conta(format!("nv-st{i}"), "Streaming de filmes", v, dia(-i, 5), serde_json::json!({})));
        for (k, (nome, base, espera)) in
            [("Mercado Livre", 32_000, 15), ("Natura", 21_000, 6), ("Amazon (livros)", 9_000, 40)]
                .into_iter()
                .enumerate()
        {
            let valor = base + i64::from(i * 7 % 5) * 2_300 * (i64::try_from(k).unwrap_or(0) + 1);
            let data = dia_no_mes(mes.somar(-i), 18);
            let validada = fc_core::data::add_dias(data, -espera);
            d.receb.push(serde_json::from_value(serde_json::json!({ "id": format!("nv-c{k}{i}"), "valor": valor, "data": data, "comissao": true, "origem": nome,
                "produto": "Venda", "recebido": i > 0, "recebidoEm": (i > 0).then_some(data), "validadaEm": validada })).unwrap());
        }
    }
    let nota = |loja: &str, itens: serde_json::Value| serde_json::json!({ "nota": { "loja": loja, "cnpj": "11222333000181", "itens": itens } });
    let garantia = fc_core::data::add_dias(hoje, 20);
    d.contas.push(conta("nv-tv".into(), "Loja de eletrônicos", 289_000, dia(-11, 20), nota("Loja de eletrônicos", serde_json::json!([
        { "desc": "Televisão 50 polegadas", "valor": 240_000, "garantia": garantia }, { "desc": "Fone de ouvido sem fio", "valor": 49_000, "garantia": "2027-10-20" }]))));
    d.contas.push(conta("nv-m1".into(), "Mercado do Bairro", 6_300, dia(-1, 8), nota("Mercado do Bairro", serde_json::json!([
        { "desc": "Arroz branco tipo 1 5 kg", "valor": 3_190 }, { "desc": "Café torrado 500 g", "valor": 1_990 }, { "desc": "Leite integral 1 L", "qtd": 2, "valor": 1_120 }]))));
    d.contas.push(conta("nv-m2".into(), "Atacado Central", 7_000, dia(0, 9), nota("Atacado Central", serde_json::json!([
        { "desc": "Arroz branco tipo 1 5 kg", "valor": 2_690 }, { "desc": "Café torrado 500 g", "valor": 2_290 }, { "desc": "Leite integral 1 L", "qtd": 4, "valor": 1_996 }]))));
    let em = |n: i64| fc_core::data::add_dias(hoje, n).to_string();
    for (id, desc, valor, quando, pedido) in [
        (
            "nv-p1",
            "Shopee · Fone sem fio",
            12_990,
            -6,
            serde_json::json!({ "loja": "Shopee", "produto": "Fone sem fio", "chega": em(4), "rastreio": "BR123456789XX" }),
        ),
        (
            "nv-p2",
            "Mercado Livre · Cafeteira",
            34_900,
            -14,
            serde_json::json!({ "loja": "Mercado Livre", "produto": "Cafeteira", "chega": em(-3), "numero": "2000001234" }),
        ),
        (
            "nv-p3",
            "Shein · Blusa de frio",
            8_950,
            -20,
            serde_json::json!({ "loja": "Shein", "produto": "Blusa de frio", "recebido": em(-12), "devolvido": em(-5) }),
        ),
        ("nv-p4", "AMAZON BR", 5_980, -10, serde_json::Value::Null),
        (
            "nv-p5",
            "Temu · Organizador",
            4_500,
            -18,
            serde_json::json!({ "loja": "Temu", "produto": "Organizador", "recebido": em(-8) }),
        ),
    ] {
        let mais = if pedido.is_null() { serde_json::json!({}) } else { serde_json::json!({ "pedido": pedido }) };
        d.contas.push(conta(id.into(), desc, valor, em(quando), mais));
    }
    d.contas.push(conta(
        "nv-d".into(),
        "Consulta com o dentista",
        35_000,
        dia(-3, 12),
        serde_json::json!({ "catId": cat("Saúde") }),
    ));
    d.contas.push(conta(
        "nv-e".into(),
        "Mensalidade do curso",
        42_000,
        dia(-2, 10),
        serde_json::json!({ "catId": cat("Educação") }),
    ));
    d.contas.push(conta(
        "nv-div".into(),
        "Compras da viagem",
        90_000,
        dia(0, 21),
        serde_json::json!({ "paga": false, "tags": ["viagem", "família"],
        "partes": [{ "catId": cat("Transporte"), "valor": 12_000 }, { "catId": cat("Lazer"), "valor": 8_000 }] }),
    ));
    let bens = serde_json::json!([{ "id": "1", "nome": "Apartamento", "tipo": "Imóvel", "valor": 32_000_000, "custo": 24_000_000, "desde": "2019-04-10" },
        { "id": "2", "nome": "Carro 1.0 flex", "tipo": "Veículo", "valor": 4_800_000, "custo": 6_200_000, "desde": "2022-08-01" }]);
    if d.eu.is_empty() {
        d.eu.push(fc_core::entidades::Eu::default());
    }
    d.eu[0].extras.insert("bens".into(), bens);
    let cartao = d.cartoes.first().map(|c| c.id.as_str().to_owned());
    let hoje_30 = fc_core::data::add_dias(hoje, 30);
    let assinaturas = serde_json::json!([
        { "id": "1", "nome": "Música sem anúncio", "valor": 2_390, "meses": 1, "desde": fc_core::data::add_dias(hoje, 1), "catId": cat("Lazer"), "cartaoId": cartao },
        { "id": "2", "nome": "Academia do bairro", "valor": 11_990, "meses": 1, "desde": fc_core::data::add_dias(hoje, -3), "catId": cat("Saúde"), "bancoId": banco },
        { "id": "3", "nome": "Domínio do site", "valor": 4_000, "meses": 12, "desde": hoje_30, "catId": null }]);
    d.eu[0].extras.insert("assinaturas".into(), assinaturas);
    d.cfg.extras.insert("metaComissoes".into(), 80_000.into());
    meus_produtos(d, hoje, fc_core::id::Id(banco.clone()));
    if let Some(p) = d.plats.iter_mut().find(|p| p.nome == "Natura") {
        p.extras.insert("metaComissoes".into(), 20_000.into());
    }
    for (nome, devo, valor, parcelas) in
        [("Empréstimo do banco", true, "450,00", "12"), ("Emprestei ao João", false, "200,00", "5")]
    {
        let f = crate::telas::planejar::dividas::Formulario {
            nome: nome.into(),
            devo,
            valor: valor.into(),
            parcelas: parcelas.into(),
            primeira: fc_core::data::data_br(dia_no_mes(mes, 15)),
            cat: None,
        };
        let _ = crate::telas::planejar::dividas::criar(d, &f, hoje, crate::acesso::novo_id);
    }
    crate::mostrar(ui, &e);
}

/// O perfil preenchido com dados inventados.
fn com_senha() {
    let senha = secrecy::SecretString::from("segredo1".to_owned());
    let pergunta = (fc_vault::pergunta::PERGUNTAS[0].to_owned(), "Rex Pastor".to_owned());
    let nome = format!("Fotos {}", chrono::Local::now().timestamp_millis());
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    let kdf = fc_vault::Kdf::MINIMO;
    let s = crate::acesso::Sessao::criar_com(&crate::acesso::raiz(), &nome, &senha, &e.dados, kdf, &pergunta);
    let s = s.expect("perfil de teste");
    s.definir_pin(Some("2468")).expect("PIN de teste");
    e.sessao = Some(s);
}

fn com_perfil(ui: &Principal) {
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    let eu = serde_json::json!({
        "tipo": "pf", "nomeCompleto": "Maria Exemplo da Silva", "doc": "529.982.247-25", "rg": "12.345.678-9",
        "nasc": "1985-03-07", "profissao": "Professora", "estadoCivil": "Casado(a)", "renda": 920_000,
        "enderecos": [{"id": "1", "tipo": "Casa", "rua": "Rua das Flores", "numero": "123", "compl": "apto 32",
            "bairro": "Centro", "cidade": "Porto Alegre", "uf": "RS", "cep": "90000-000", "principal": true}],
        "contatos": [{"id": "2", "tipo": "Celular", "valor": "(51) 98765-4321", "principal": true},
            {"id": "3", "tipo": "E-mail", "valor": "maria.exemplo@exemplo.com.br", "principal": true}],
        "emergencia": [{"id": "4", "nome": "João Exemplo", "parentesco": "Irmão", "tel": "(51) 91234-5678"}],
        "redes": [{"id": "5", "tipo": "Site", "valor": "https://exemplo.com.br"}],
    });
    let mut eu: fc_core::entidades::Eu = serde_json::from_value(eu).expect("perfil de exemplo");
    // os bens, as assinaturas e os produtos moram no mesmo registro
    if let Some(antes) = e.dados.eu.first() {
        eu.extras.extend(
            antes.extras.clone().into_iter().filter(|(k, _)| ["bens", "assinaturas", "produtos"].contains(&k.as_str())),
        );
    }
    e.dados.eu = vec![eu];
    crate::mostrar(ui, &e);
}

/// Cada movimento de aplicação aparece também como gasto: a pergunta e o aviso da tela.
/// Uma conta de cada banco conhecido e quatro cartões, para ver os símbolos e as cores.
fn com_bancos(ui: &Principal) {
    let est = crate::acesso::tela::estado();
    let mut e = est.borrow_mut();
    if e.dados.bancos.len() < 10 {
        for n in "Itaú,Bradesco,Santander,Caixa,Banco do Brasil,Inter,Sicredi,Sicoob,C6 Bank,PicPay,Mercado Pago,BTG,Banrisul,Next,PagBank,Neon,Stone,XP,Safra,Cresol,Shopee,EmanaPay,Cooperativa".split(',') {
            let b = serde_json::json!({ "id": n, "nome": n, "saldoInicial": 0 });
            e.dados.bancos.push(serde_json::from_value(b).expect("conta de exemplo"));
        }
        for (n, banco, cor, bandeira, final4) in [
            ("Black", "Itaú", None, "visa", "0912"),
            ("Ourocard", "Banco do Brasil", None, "elo", "7788"),
            ("Loja", "", Some("#fff3b0"), "hipercard", ""),
        ] {
            let c = serde_json::json!({ "id": n, "nome": n, "fecha": 5, "vence": 12, "limite": 500_000, "bancoId": (!banco.is_empty()).then_some(banco), "cor": cor, "bandeira": bandeira, "final4": final4, "apelido": "Viagem" });
            e.dados.cartoes.push(serde_json::from_value(c).expect("cartão de exemplo"));
        }
    }
    crate::mostrar(ui, &e);
}

fn com_dobradas(ui: &Principal) {
    let est = crate::acesso::tela::estado();
    {
        let mut e = est.borrow_mut();
        let d = &mut e.dados;
        for a in &d.aplic {
            let Some(m) = a.movs.iter().rfind(|m| m.valor.0 > 0 && !m.rendimento()) else { continue };
            let mut c = d.contas[0].clone();
            (c.id, c.desc, c.valor) = (crate::acesso::novo_id(), "APLICACAO RDB".into(), m.valor);
            (c.paga, c.paga_em, c.venc) = (true, Some(m.data), m.data);
            (c.banco_id, c.cartao_id, c.anexos) = (a.banco_id.clone(), None, None);
            d.contas.push(c);
        }
        crate::mostrar(ui, &e);
    }
    crate::telas::aplic::conferir(ui, &est);
}

fn tamanho(ui: &Principal) {
    ui.window().set_maximized(false);
    ui.window().set_size(PhysicalSize::new(numero("FC_FOTOS_LARGURA", 1280), numero("FC_FOTOS_ALTURA", 820)));
}

#[allow(clippy::too_many_lines, reason = "uma lista de casos")]
fn proxima(ui: &Principal, pasta: PathBuf, mut fila: std::vec::IntoIter<(String, String, String)>) {
    let Some((tela, vis, secao)) = fila.next() else {
        let _ = slint::quit_event_loop();
        return;
    };
    // uma cena que abre a janela do relógio a deixa maximizada
    tamanho(ui);
    crate::telas::extrato::fechar_previa(ui);
    ui.set_busca_visivel(false);
    crate::telas::pagar::fechar(ui);
    let inicio = std::time::Instant::now();
    ui.invoke_ir_para(tela.as_str().into(), vis.as_str().into());
    if numero("FC_FOTOS_ANOS", 0) > 0 {
        let contas = inicio.elapsed().as_millis();
        let _ = ui.window().take_snapshot();
        anotar(&format!(
            "{tela} {vis}: {contas} ms preparando + {} ms desenhando",
            inicio.elapsed().as_millis() - contas
        ));
    }
    match secao.as_str() {
        "" | "acessos" => {}
        "editar-lado" => {
            let est = crate::acesso::tela::estado();
            let id = |e: &crate::estado::AppEstado| match tela.as_str() {
                "receb" => e.dados.receb.first().map(|r| r.id.clone()),
                _ => e.dados.contas.iter().find(|c| !c.paga).map(|c| c.id.clone()),
            };
            let id = id(&est.borrow()).map_or_default(|i| SharedString::from(i.as_str()));
            if tela == "receb" {
                ui.global::<crate::Rb>().invoke_editar(id);
            } else {
                ui.global::<Ct>().invoke_editar(id);
            }
        }
        // a busca que lança: a linha que aparece e a janela que ela abre
        "frase" => {
            ui.set_busca_visivel(true);
            ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
            teclar(ui, "mercado 85,90 ontem");
        }
        "frase-abrir" => ui.invoke_lancar_frase("mercado 85,90 ontem".into()),
        "frase-entrada" => ui.invoke_lancar_frase("recebi 500 de freela".into()),
        "lote" => ui.global::<Ct>().set_modo(1),
        "erro" => {
            ui.global::<Ct>().set_modo(0);
            // depois que a janela do formulário existe
            let fraca = ui.as_weak();
            Timer::single_shot(Duration::from_millis(120), move || {
                if let Some(ui) = fraca.upgrade() {
                    ui.global::<Ct>().invoke_salvar();
                }
            });
        }
        "teclado" => {
            ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
            teclar(ui, "Teste\n1500,5\n05012027");
        }
        // a tecla Tab não sai da janela: na segunda volta as letras do fim do alfabeto trocam as do começo
        "tab" => {
            ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
            teclar(ui, "\tA\tB\tC\tD\tE\tF\tG\tH\tI\tJ\tK\tL\tM\tN\tO\tP\tQ");
        }
        "editar-cad" => ui.global::<crate::Cd>().invoke_editar(),
        "variados" => {
            com_bancos(ui);
            if tela == "bancos" && std::env::var_os("FC_SALVAR").is_some() {
                ui.global::<crate::Rl>().invoke_pdf();
            }
        }
        "fechado" | "pedir" => {
            crate::telas::protegido::FOTO_FECHADA.set(true);
            com_perfil(ui);
            crate::telas::protegido::esquecer(ui);
            if secao == "pedir" {
                ui.global::<crate::CfEu>().invoke_abrir();
            }
        }
        "lista" => com_comissoes(ui),
        // o ícone de desfazer da linha do aluguel: a conta volta a ficar em aberto
        "desfazer" => {
            let fraca = ui.as_weak();
            Timer::single_shot(Duration::from_millis(500), move || {
                if let Some(ui) = fraca.upgrade() {
                    clicar_em(&ui, 1040.0, 636.0);
                }
            });
        }
        // na janela do fornecedor, escolher "Estabelecimento" troca de janela
        "troca" => {
            ui.global::<crate::Form>().set_aberto("favorecido".into());
            let fraca = ui.as_weak();
            Timer::single_shot(Duration::from_millis(500), move || {
                let Some(ui) = fraca.upgrade() else { return };
                ui.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
                clicar_em(&ui, 683.0, 306.0);
                teclar(&ui, "\u{F700}\n");
            });
        }
        "fornecedor" => ui.global::<crate::Form>().set_aberto("favorecido".into()),
        "lojas" => {
            let lojas = serde_json::json!([
                { "id": "l1", "nome": "Farmácia Exemplo" },
                { "id": "l2", "nome": "Supermercado Exemplo", "cnpj": "12345678000190" }
            ]);
            let est = crate::acesso::tela::estado();
            est.borrow_mut().dados.lojas = serde_json::from_value(lojas).expect("lojas");
            let f = crate::telas::bancos::NovoFav {
                nome: "Pintor Exemplo".into(),
                banco: "Caixa".into(),
                ..Default::default()
            };
            crate::telas::bancos::adicionar_fav(&mut est.borrow_mut().dados, &f, crate::acesso::novo_id())
                .expect("fornecedor");
            ui.invoke_ir_para(tela.as_str().into(), vis.as_str().into());
        }
        // as parcelas de uma conta agrupada
        "editar-lote" | "lote-salvo" => {
            use slint::Model;
            let ct = ui.global::<Ct>();
            ct.set_agrupar(true);
            ct.invoke_mudar_vista();
            if let Some(b) =
                ct.get_blocos().iter().filter(|b| !b.unica && b.editavel).max_by_key(|b| b.parcelas.row_count())
            {
                ct.invoke_editar_lote(b.id);
                if secao == "lote-salvo" {
                    ct.set_desc(format!("{} (novo)", ct.get_desc()).into());
                    ct.set_valor("123,45".into());
                    ct.invoke_salvar_lote();
                }
            }
        }
        "agrupadas" => {
            use slint::Model;
            ui.global::<Ct>().set_agrupar(true);
            ui.global::<Ct>().invoke_mudar_vista();
            let blocos = ui.global::<Ct>().get_blocos();
            if let Some(b) = blocos.row_data(0) {
                blocos.set_row_data(0, crate::BlocoConta { aberto: true, ..b });
            }
        }
        "novo" => {
            com_novidades(ui);
            // com a pasta de teste, também salva o PDF e a planilha do imposto
            if std::env::var_os("FC_SALVAR").is_some() {
                ui.global::<crate::Im>().invoke_pdf();
                ui.global::<crate::Im>().invoke_csv();
            }
        }
        "pedido-editar" => {
            com_novidades(ui);
            ui.global::<crate::Pd>().invoke_editar("nv-p2".into());
        }
        // a compra nova até o fim, no cartão, e o reembolso que voltou
        "pedido-salvo" => {
            com_novidades(ui);
            let pd = ui.global::<crate::Pd>();
            crate::telas::pedidos::limpar(&pd);
            pd.set_p_data(fc_core::data::data_br(crate::acesso::tela::estado().borrow().hoje).into());
            pd.invoke_voltou("nv-p3".into());
            pd.set_p_produto("Luminária de mesa".into());
            pd.set_p_valor("89,90".into());
            pd.set_p_chega("05/01/2027".into());
            pd.set_p_parcelas("2".into());
            pd.set_p_onde(i32::try_from(slint::Model::row_count(&pd.get_ondes())).unwrap_or(1) - 1);
            pd.invoke_salvar();
        }
        "pedido-novo" => {
            com_novidades(ui);
            ui.global::<crate::Form>().set_aberto("pedido".into());
        }
        "prod-novo" => {
            com_novidades(ui);
            ui.global::<crate::Form>().set_aberto("produto".into());
        }
        "prod-editar" => {
            com_novidades(ui);
            ui.global::<crate::Pr>().invoke_editar("p1".into());
        }
        // tira o primeiro anúncio e põe outro: fica o do Mercado Livre e um em branco
        "prod-anuncios" => {
            com_novidades(ui);
            let pr = ui.global::<crate::Pr>();
            pr.invoke_editar("p1".into());
            pr.invoke_tirar_anuncio(0);
            pr.invoke_novo_anuncio();
        }
        "prod-erro" => {
            com_novidades(ui);
            ui.global::<crate::Form>().set_aberto("produto".into());
            ui.global::<crate::Pr>().invoke_salvar();
        }
        "prod-venda" => {
            com_novidades(ui);
            let pr = ui.global::<crate::Pr>();
            pr.invoke_vender("p2".into());
            pr.set_v_qtd("2".into());
            pr.invoke_mudou_qtd();
            pr.set_v_taxa("9,80".into());
            pr.set_v_destino(1);
            pr.invoke_calcular();
        }
        // a venda até o fim, na conta escolhida
        "prod-vendido" => {
            com_novidades(ui);
            let pr = ui.global::<crate::Pr>();
            pr.invoke_vender("p3".into());
            pr.set_v_destino(0);
            pr.set_v_banco(1);
            pr.invoke_salvar_venda();
        }
        "prod-busca" => {
            com_novidades(ui);
            let pr = ui.global::<crate::Pr>();
            pr.set_busca("vinil".into());
            pr.invoke_filtrar();
        }
        "prod-total" => {
            com_novidades(ui);
            ui.global::<crate::Dt>().invoke_abrir("vendas-falta|tudo|".into());
        }
        // com FC_FOTO, também põe foto em dois produtos
        "prod-vitrine" => {
            com_novidades(ui);
            let pr = ui.global::<crate::Pr>();
            pr.set_busca("".into());
            if std::env::var_os("FC_FOTO").is_some() {
                for id in ["p1", "p4"] {
                    pr.invoke_editar(id.into());
                    pr.invoke_escolher_foto();
                    pr.invoke_salvar();
                }
            }
            pr.invoke_mostrar_como(1);
        }
        "pedido-total" => {
            com_novidades(ui);
            ui.global::<crate::Dt>().invoke_abrir("marketplace|2026|".into());
        }
        "lancar-conta" => ui.global::<crate::Cx>().invoke_lancar_assinatura("2".into()),
        "lancar-cartao" => ui.global::<crate::Cx>().invoke_lancar_assinatura("1".into()),
        "assinatura" => ui.global::<crate::Cx>().invoke_cadastrar_descoberta(0),
        // o extrato que abre ao clicar num total
        "ver-hoje" | "ver-dia" | "ver-cat" | "ver-fecho" | "ver-loja" | "ver-entrou" | "ver-divida" | "ver-editar" => {
            let est = crate::acesso::tela::estado();
            let (hoje, banco, divida) = {
                let e = est.borrow();
                let d = &e.dados;
                (
                    e.hoje,
                    d.bancos[0].id.0.clone(),
                    crate::telas::planejar::dividas::lista(d).first().map(|x| x.marca.id.clone()),
                )
            };
            let mes = fc_core::data::AnoMes::de(hoje);
            let chave = match secao.as_str() {
                "ver-hoje" | "ver-editar" => format!("dia||{}", fc_core::data::data_br(hoje)),
                "ver-dia" => format!("dia||15/{:02}/{}", mes.mes, mes.ano),
                "ver-cat" => "cat||Alimentação".into(),
                "ver-fecho" => format!("fecho||..{}", fc_core::data::dia_no_mes(mes, 31)),
                "ver-loja" => format!("loja|{}|Atacado Central", mes.ano),
                "ver-entrou" => format!("entrou||{banco}"),
                _ => format!("divida|tudo|{}", divida.unwrap_or_default()),
            };
            let dt = ui.global::<crate::Dt>();
            dt.invoke_abrir(chave.into());
            if secao == "ver-editar" {
                use slint::Model;
                if let Some(l) = dt.get_linhas().iter().find(|l| l.ir.starts_with("conta:")) {
                    dt.invoke_clicar(l.ir);
                }
            }
        }
        "bem" | "divida" => ui.global::<crate::Form>().set_aberto(secao.as_str().into()),
        "dividir" => ui.global::<Ct>().invoke_editar("nv-div".into()),
        "produto" => {
            com_novidades(ui);
            ui.global::<crate::Gs>().invoke_abrir("leite integral 1 l".into());
        }
        "nota" => {
            com_novidades(ui);
            ui.global::<crate::Nt>().invoke_abrir("nv-tv".into());
        }
        "dolar" => {
            ui.global::<crate::Form>().set_aberto("comissoes".into());
            let us = ui.global::<crate::Us>();
            us.set_ligado(true);
            us.set_valor("12,50".into());
            us.set_cotacao("5,6772".into());
            us.invoke_calcular();
        }
        "dobro" => com_dobradas(ui),
        // com um perfil de teste de verdade (em FC_DADOS), com senha e PIN: a janela confere mesmo
        "pin-errado" | "pin-certo" => {
            if secao == "pin-errado" {
                ui.global::<crate::CfEu>().invoke_cancelar();
                com_senha();
            }
            com_perfil(ui);
            ui.global::<crate::CfEu>().invoke_abrir();
            let gd = ui.global::<crate::Gd>();
            gd.set_digitado(if secao == "pin-certo" { "2468" } else { "1357" }.into());
            gd.invoke_confirmar();
        }
        "cheio" => {
            crate::telas::protegido::FOTO_FECHADA.set(false);
            com_perfil(ui);
            if std::env::var_os("FC_SALVAR").is_some() {
                ui.global::<crate::CfDados>().invoke_meus_dados();
            }
        }
        "oculto" => ui.global::<crate::Tema>().set_discreto(true),
        "editar" => {
            ui.global::<crate::Tema>().set_discreto(false);
            ui.global::<crate::CfEu>().invoke_editar();
        }
        // sair com uma mudança não salva
        "pergunta" => {
            crate::acesso::tela::estado().borrow_mut().sessao = None;
            ui.global::<crate::CfEu>().invoke_editar();
            ui.global::<crate::CfEu>().set_rg("1".into());
            ui.invoke_ir_para("painel".into(), "".into());
        }
        // dois prints da mesma lista; um só, com o começo sem o dia
        "print" | "print-falta" => {
            let banco = crate::acesso::tela::estado().borrow().dados.bancos.first().map(|b| b.id.clone());
            let nomes: &[&str] = if secao == "print" { &["titulo", "titulo-2"] } else { &["titulo-2"] };
            let arq =
                |n: &&str| PathBuf::from(format!("{}/../fixtures/entrada/print-{n}.png", env!("CARGO_MANIFEST_DIR")));
            crate::telas::extrato::ler_prints(ui, nomes.iter().map(arq).collect(), banco);
        }
        "dobro-aviso" => ui.invoke_confirmar_dispensar(),
        "mouse" => mover(ui),
        "mais-avisos" => {
            crate::telas::detalhe::fechar(ui);
            ui.global::<crate::Pn>().set_avisos_abertos(true);
        }
        "mes-passado" | "mes-que-vem" => {
            crate::telas::detalhe::fechar(ui);
            let est = crate::acesso::tela::estado();
            let mut e = est.borrow_mut();
            e.mes = e.mes.somar(if secao == "mes-passado" { -1 } else { 1 });
            crate::mostrar(ui, &e);
            e.mes = e.mes.somar(if secao == "mes-passado" { 1 } else { -1 });
        }
        "atualizar" => {
            let i =
                fc_import::versao::Instalador { endereco: String::new(), tamanho: 46_764_032, sha256: String::new() };
            crate::telas::config::ajuda::perguntar_atualizar(ui, "9.9.9", String::new(), i);
        }
        "bloqueado" | "clique" => clicar_no_menu(ui, secao == "bloqueado"),
        // o que o menu do relógio pede
        "pagar" => ui.invoke_bandeja("pagar".into()),
        // a janela do dia 1º, com um saldo já digitado
        "fins" => {
            let fim = |nome: &str, tipo: &str, texto: &str, aplic| crate::LinhaFim {
                id: nome.into(),
                nome: nome.into(),
                tipo: tipo.into(),
                app: "R$ 1.000,00".into(),
                texto: texto.into(),
                aplic,
            };
            let linhas = vec![fim("Inter", "Corrente", "", false), fim("Reserva", "CDB", "1.008,50", true)];
            let sd = ui.global::<crate::Sd>();
            sd.set_fins(slint::ModelRc::new(slint::VecModel::from(linhas)));
            sd.set_fins_mes("dezembro/2026".into());
            sd.set_fins_dia("31/12/2026".into());
            ui.global::<crate::Form>().set_aberto("saldos".into());
        }
        "busca" => {
            ui.global::<Cf>().set_busca("senha".into());
            ui.global::<Cf>().invoke_buscar();
        }
        _ => {
            ui.global::<Cf>().invoke_abrir(secao.as_str().into());
            let guardadas = "🗂️ 2 cópia(s) guardada(s) ao restaurar um backup, com 3,4 MB. São os dados de antes de cada restauração.";
            ui.global::<crate::CfDados>().set_guardadas(guardadas.into());
            let acesso = |a: &str, b: &str| crate::InfoPar { a: a.into(), b: b.into() };
            let acessos = vec![
                acesso("28/12/2026 08:12", "Entrou no app"),
                acesso("28/12/2026 08:11", "⚠️ Senha errada"),
                acesso("27/12/2026 19:40", "Entrou no app"),
            ];
            ui.global::<crate::CfDados>().set_acessos(slint::ModelRc::new(slint::VecModel::from(acessos)));
        }
    }
    let espera =
        if ["teclado", "tab", "mouse", "desfazer", "troca", "bloqueado", "clique", "print", "print-falta", "frase"]
            .contains(&secao.as_str())
        {
            2500
        } else {
            250
        };
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(espera), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let nome = [tela, vis, secao].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        salvar(&ui, &pasta.join(format!("{nome}.png")));
        proxima(&ui, pasta, fila);
    });
}

fn letras(ui: &Principal, pasta: &std::path::Path, n: usize) {
    let fontes = crate::tema::FONTES;
    let Some(nome) = fontes.get(n / 2).map(|f| f[0]) else {
        let _ = slint::quit_event_loop();
        return;
    };
    let cfg = serde_json::json!({ crate::tema::FONTE: nome, crate::tema::MAIUSCULAS: n % 2 == 1, "menosAnim": true });
    crate::tema::atualizar(ui, cfg.as_object().expect("objeto"));
    let (fraca, pasta) = (ui.as_weak(), pasta.to_owned());
    Timer::single_shot(Duration::from_millis(150), move || {
        let Some(ui) = fraca.upgrade() else { return };
        salvar(&ui, &pasta.join(format!("letra-{:02}{}.png", n / 2 + 1, if n % 2 == 1 { "-alta" } else { "" })));
        letras(&ui, &pasta, n + 1);
    });
}

/// `true` se é uma sessão de fotos: quem chama não mostra a janela.
#[allow(clippy::too_many_lines, reason = "a lista das cenas")]
pub fn ligar(ui: &Principal) -> bool {
    let Some(pasta) = std::env::var_os("FC_FOTOS").map(PathBuf::from) else { return false };
    let _ = std::fs::create_dir_all(&pasta);
    let so = std::env::var("FC_FOTOS_SO").unwrap_or_default();
    let quer = move |t: &str| so.is_empty() || so.split(',').any(|s| s == t);
    tamanho(ui);
    let fraca = ui.as_weak();
    let mut fila: Vec<(String, String, String)> = MENU
        .iter()
        .flat_map(|(_, _, itens)| itens.iter())
        .chain(&RELATORIOS[1..])
        .filter(|i| quer(i.tela))
        .map(|i| (i.tela.to_owned(), i.vis.to_owned(), String::new()))
        .collect();
    for (tela, vis, extra) in [
        ("painel", "", "pagar"),
        ("painel", "", "frase"),
        ("painel", "", "frase-abrir"),
        ("painel", "", "frase-entrada"),
        ("contas", "con", "editar-lado"),
        ("receb", "con", "editar-lado"),
        ("painel", "", "bloqueado"),
        ("painel", "", "clique"),
        ("saldos", "", "fins"),
        ("contas", "cad", "erro"),
        ("contas", "cad", "lote"),
        ("contas", "con", "mouse"),
        ("contas", "con", "desfazer"),
        ("receb", "cad", "teclado"),
        ("receb", "cad", "tab"),
        ("categorias", "", "editar-cad"),
        ("bancos", "cad", "editar-cad"),
        ("aplic", "cad", "editar-cad"),
        ("cartoes", "cad", "editar-cad"),
        ("aplic", "cad", "novo"),
        ("compras", "assinaturas-cad", "novo"),
        ("compras", "assinaturas-cad", "editar-cad"),
        ("cartoes", "con", "variados"),
        ("bancos", "con", "variados"),
        ("bancos", "cad", "variados"),
        ("contas", "con", "variados"),
        ("comissoes", "con", "lista"),
        ("lojas", "cad", "lojas"),
        ("lojas", "cad", "fornecedor"),
        ("lojas", "cad", "troca"),
        ("contas", "proximas", "agrupadas"),
        ("contas", "proximas", "editar-lote"),
        ("contas", "proximas", "lote-salvo"),
        ("contas", "proximas", "mouse"),
        ("aplic", "con", "dobro"),
        ("aplic", "con", "dobro-aviso"),
        ("config", "avisos", "mouse"),
        ("config", "app", "busca"),
        ("config", "eu", "pedir"),
        ("config", "eu", "fechado"),
        ("config", "eu", "cheio"),
        ("config", "eu", "oculto"),
        ("config", "eu", "editar"),
        ("planejar", "calendario", "novo"),
        ("planejar", "previsao", "novo"),
        ("planejar", "patrimonio", "novo"),
        ("planejar", "dividas", "novo"),
        ("planejar", "metas", "novo"),
        ("planejar", "patrimonio", "bem"),
        ("planejar", "dividas", "divida"),
        ("planejar", "calendario", "ver-hoje"),
        ("planejar", "calendario", "ver-dia"),
        ("planejar", "calendario", "ver-editar"),
        ("planejar", "dividas", "ver-divida"),
        ("painel", "", "ver-cat"),
        ("painel", "", "ver-fecho"),
        ("bancos", "con", "ver-entrou"),
        ("anual", "", "ver-loja"),
        ("comissoes", "plataformas", "novo"),
        ("comissoes", "con", "dolar"),
        ("imposto", "", "novo"),
        ("compras", "assinaturas", "novo"),
        ("compras", "assinaturas", "assinatura"),
        ("compras", "assinaturas", "lancar-conta"),
        ("compras", "assinaturas", "lancar-cartao"),
        ("compras", "etiquetas", "novo"),
        ("compras", "garantias", "novo"),
        ("compras", "marketplace", "novo"),
        ("compras", "marketplace", "pedido-novo"),
        ("compras", "marketplace", "pedido-editar"),
        ("compras", "marketplace", "pedido-salvo"),
        ("compras", "marketplace", "pedido-total"),
        ("comissoes", "produtos", "novo"),
        ("comissoes", "produtos", "prod-novo"),
        ("comissoes", "produtos", "prod-erro"),
        ("comissoes", "produtos", "prod-editar"),
        ("comissoes", "produtos", "prod-anuncios"),
        ("comissoes", "produtos", "prod-venda"),
        ("comissoes", "produtos", "prod-vendido"),
        ("comissoes", "produtos", "prod-busca"),
        ("comissoes", "produtos", "prod-vitrine"),
        // por último: o extrato ao lado fica aberto nas cenas da mesma aba
        ("comissoes", "produtos", "prod-total"),
        ("compras", "etiquetas", "dividir"),
        ("gastos", "", "produto"),
        ("notas", "con", "nota"),
        ("extrato", "", "print"),
        ("extrato", "", "print-falta"),
        ("config", "eu", "pin-errado"),
        ("config", "eu", "pin-certo"),
        ("config", "seguranca", "acessos"),
        ("painel", "", "mes-passado"),
        ("painel", "", "mes-que-vem"),
        ("planejar", "calendario", "mes-que-vem"),
        ("painel", "", "mais-avisos"),
        // por último: a pergunta fica aberta por cima das seguintes
        ("config", "eu", "pergunta"),
        ("painel", "", "atualizar"),
    ] {
        if quer(tela) {
            fila.push((tela.into(), vis.into(), extra.into()));
        }
    }
    Timer::single_shot(Duration::from_millis(300), move || {
        let Some(ui) = fraca.upgrade() else { return };
        salvar(&ui, &pasta.join("acesso.png"));
        if quer("acesso") {
            for vista in ["entrar", "criar", "esqueci", "migrar", "importar", "importar-senha"] {
                ui.global::<Ac>().set_vista(vista.into());
                salvar(&ui, &pasta.join(format!("acesso-{vista}.png")));
            }
        }
        ui.global::<Ac>().invoke_demo();
        if quer("acesso") {
            // o cadeado de um perfil que usa o modo escuro
            let mut x = fc_core::entidades::Extras::new();
            crate::tema::trocar_modo(&mut x);
            for (fase, nome) in [("cadeado", "acesso-pin.png"), ("app", "acesso-depois.png")] {
                ui.global::<Ac>().set_fase(fase.into());
                crate::tema::atualizar(&ui, &x);
                salvar(&ui, &pasta.join(nome));
            }
            let est = crate::acesso::tela::estado();
            crate::tema::atualizar(&ui, &est.borrow().dados.cfg.extras);
        }
        if let Ok(anos @ 1..) = i32::try_from(numero("FC_FOTOS_ANOS", 0)) {
            encher(&ui, anos);
        }
        {
            let est = crate::acesso::tela::estado();
            let mut e = est.borrow_mut();
            // para o botão de desfazer a importação aparecer
            e.dados.extrato.iter_mut().for_each(|l| drop(l.extras.insert("lote".into(), "x".into())));
        }
        {
            // paradas, as telas saem inteiras na foto; mais opções: {"letraFonte":"SUSE","menuEncolhido":true}
            let cfg = std::env::var("FC_FOTOS_CFG").unwrap_or_else(|_| "{}".into());
            let cfg: fc_core::entidades::Extras = serde_json::from_str(&cfg).expect("FC_FOTOS_CFG");
            let est = crate::acesso::tela::estado();
            let mut e = est.borrow_mut();
            e.dados.cfg.extras.insert("menosAnim".into(), true.into());
            e.dados.cfg.extras.extend(cfg);
            crate::tema::atualizar(&ui, &e.dados.cfg.extras);
        }
        // uma foto por letra, normal e em maiúsculas: nenhuma pode cair na do Windows
        if std::env::var_os("FC_FOTOS_LETRAS").is_some() {
            letras(&ui, &pasta, 0);
            return;
        }
        if std::env::var_os("FC_FOTOS_ESCURO").is_some() {
            ui.global::<crate::Tema>().invoke_trocar_modo();
        }
        proxima(&ui, pasta, fila.into_iter());
    });
    true
}
