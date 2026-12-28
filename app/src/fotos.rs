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
        };
        let hoje = e.hoje;
        let _ = crate::telas::comissoes::salvar(&mut e.dados, &f, None, hoje, crate::acesso::novo_id);
    }
    crate::mostrar(ui, &e);
}

/// O perfil preenchido com dados inventados.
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
    e.dados.eu = vec![serde_json::from_value(eu).expect("perfil de exemplo")];
    crate::mostrar(ui, &e);
}

/// Cada movimento de aplicação aparece também como gasto: a pergunta e o aviso da tela.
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

fn proxima(ui: &Principal, pasta: PathBuf, mut fila: std::vec::IntoIter<(String, String, String)>) {
    let Some((tela, vis, secao)) = fila.next() else {
        let _ = slint::quit_event_loop();
        return;
    };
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
        "" => {}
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
        "icones" => {
            use slint::Model;
            let cd = ui.global::<crate::Cd>();
            if let Some(l) = cd.get_linhas().row_data(1) {
                cd.set_icone_aberto(l.id);
            }
        }
        "lista" => com_comissoes(ui),
        "dobro" => com_dobradas(ui),
        "cheio" => com_perfil(ui),
        "oculto" => ui.global::<crate::Tema>().set_discreto(true),
        "editar" => {
            ui.global::<crate::Tema>().set_discreto(false);
            ui.global::<crate::CfEu>().invoke_editar();
        }
        // sair com uma mudança não salva
        "pergunta" => {
            ui.global::<crate::CfEu>().invoke_editar();
            ui.global::<crate::CfEu>().set_rg("1".into());
            ui.invoke_ir_para("painel".into(), "".into());
        }
        "dobro-aviso" => ui.invoke_confirmar_dispensar(),
        "mouse" => mover(ui),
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
        }
    }
    let espera = if ["teclado", "tab", "mouse", "bloqueado", "clique"].contains(&secao.as_str()) { 2500 } else { 250 };
    let fraca = ui.as_weak();
    Timer::single_shot(Duration::from_millis(espera), move || {
        let Some(ui) = fraca.upgrade() else { return };
        let nome = [tela, vis, secao].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        salvar(&ui, &pasta.join(format!("{nome}.png")));
        proxima(&ui, pasta, fila);
    });
}

/// `true` se é uma sessão de fotos: quem chama não mostra a janela.
pub fn ligar(ui: &Principal) -> bool {
    let Some(pasta) = std::env::var_os("FC_FOTOS").map(PathBuf::from) else { return false };
    let _ = std::fs::create_dir_all(&pasta);
    let so = std::env::var("FC_FOTOS_SO").unwrap_or_default();
    let quer = move |t: &str| so.is_empty() || so.split(',').any(|s| s == t);
    ui.window().set_size(PhysicalSize::new(numero("FC_FOTOS_LARGURA", 1280), numero("FC_FOTOS_ALTURA", 820)));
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
        ("painel", "", "bloqueado"),
        ("painel", "", "clique"),
        ("saldos", "", "fins"),
        ("contas", "cad", "erro"),
        ("contas", "cad", "lote"),
        ("contas", "con", "mouse"),
        ("receb", "cad", "teclado"),
        ("receb", "cad", "tab"),
        ("categorias", "", "icones"),
        ("comissoes", "con", "lista"),
        ("aplic", "con", "dobro"),
        ("aplic", "con", "dobro-aviso"),
        ("config", "avisos", "mouse"),
        ("config", "app", "busca"),
        ("config", "eu", "cheio"),
        ("config", "eu", "oculto"),
        ("config", "eu", "editar"),
        ("config", "eu", "pergunta"),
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
        if std::env::var_os("FC_FOTOS_ESCURO").is_some() {
            ui.global::<crate::Tema>().invoke_trocar_modo();
        }
        proxima(&ui, pasta, fila.into_iter());
    });
    true
}
