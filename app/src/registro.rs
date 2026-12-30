//! Registro das telas e do menu (o `#menu` do original, versão notebook) e regras puras de navegação: busca
//! rápida e atalhos. Sem Slint aqui, para testar sem janela.

/// Uma tela do app (`data-view` do original).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tela {
    pub id: &'static str,
    pub titulo: &'static str,
    pub icone: &'static str,
    /// Passo do plano que preenche a tela (docs/legado/telas.md).
    pub passo: &'static str,
}

const fn t(id: &'static str, titulo: &'static str, icone: &'static str, passo: &'static str) -> Tela {
    Tela { id, titulo, icone, passo }
}

/// As 26 telas: as de `docs/legado/telas.md` (contas a pagar e a receber viraram uma só, "Meu Movimento"), "Aplicações"
/// (`data-view="aplic cofrinhos"`) "Extratos das contas", "Planejamento", "Imposto de renda" e "Compras" (assinaturas, etiquetas, preços e garantias), que o original não tem.
pub const TELAS: [Tela; 25] = [
    t("painel", "Dashboard", "📊", "13e"),
    t("contas", "Meu Movimento: contas a pagar, salários, vendas e PIX", "🧾", "13a"),
    t("comissoes", "Comissões", "🤝", "13a"),
    t("cartoes", "Cartões", "💳", "13b"),
    t("bancos", "Meus bancos", "🏦", "13b"),
    t("pix", "Chaves PIX", "⚡", "13b"),
    t("aplic", "Aplicações", "📈", "13b"),
    t("saldos", "Saldos do mês", "📒", "13d"),
    t("extratos", "Extratos das contas", "📑", "13d"),
    t("extrato", "Conciliação bancária", "🔗", "13d"),
    t("fechamento", "Fechamento do mês", "✅", "13g"),
    t("relatorio", "Relatório do mês", "📑", "13e"),
    t("anual", "Relatório anual", "📆", "13g"),
    t("comparar", "Comparar meses", "⚖️", "13g"),
    t("entradas", "Fontes de entrada", "💰", "13a"),
    t("categorias", "Categorias e orçamentos", "🏷️", "13a"),
    t("motivos", "Motivos de desconto", "💸", "13g"),
    t("notas", "Notas fiscais", "🧾", "13c"),
    t("gastos", "Gastos por produto", "🛒", "13c"),
    t("lojas", "Estabelecimentos", "🏪", "13c"),
    t("imposto", "Resumo do ano para o imposto de renda", "🏛️", "—"),
    t("compras", "Assinaturas, marketplace, etiquetas e garantias", "🛒", "—"),
    t("planejar", "Planejamento", "🧭", "—"),
    t("sobre", "Sobre, ajuda e desenvolvedor", "ℹ️", "13f"),
    t("config", "Configurações", "⚙️", "13f"),
];

#[must_use]
pub fn tela(id: &str) -> Option<&'static Tela> {
    TELAS.iter().find(|t| t.id == id)
}

/// Um item do menu: a tela e a "vista" (`data-vis`: `con` consulta, `cad` cadastro, ou vazio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Item {
    pub tela: &'static str,
    pub vis: &'static str,
    pub rotulo: &'static str,
    pub icone: &'static str,
}

const fn i(tela: &'static str, vis: &'static str, icone: &'static str, rotulo: &'static str) -> Item {
    Item { tela, vis, rotulo, icone }
}

/// Só o que se cadastra uma vez (categorias, bancos, chaves…); lançamentos ficam nas outras telas.
pub const CADASTROS: &str = "Cadastros";
/// O mural com a foto e os dados pessoais.
pub const PERFIL: &str = "Meu Perfil";

/// Quantos itens do `MENU` ficam no alto da barra lateral; os outros (Meu Perfil, Cadastros, Configurações e Sobre) ficam
/// embaixo.
pub const NO_ALTO: usize = 7;

/// Barra lateral, na ordem que o André pediu: (título, ícone, abas da tela). Com uma aba só, a tela não mostra abas.
pub const MENU: [(&str, &str, &[Item]); 11] = [
    ("Dashboard", "📊", &[i("painel", "", "📊", "Dashboard")]),
    (
        "Meu Movimento",
        "🧾",
        &[
            i("contas", "con", "🧾", "Entradas e saídas"),
            i("contas", "proximas", "📅", "Próximas contas"),
            i("compras", "assinaturas", "🔄", "Assinaturas"),
        ],
    ),
    (
        "Meus Bancos",
        "🏦",
        &[
            i("bancos", "con", "🏦", "Contas"),
            i("aplic", "con", "📈", "Aplicações"),
            i("cartoes", "con", "💳", "Cartões"),
            i("planejar", "patrimonio", "💎", "Patrimônio"),
        ],
    ),
    (
        "Minhas Vendas",
        "🤝",
        &[
            i("comissoes", "con", "🤝", "Comissões"),
            i("comissoes", "produtos", "📦", "Meus Produtos"),
            i("comissoes", "plataformas", "📊", "Plataformas"),
            i("planejar", "metas", "🎯", "Metas"),
        ],
    ),
    (
        "Notas Fiscais",
        "🗂️",
        &[
            i("notas", "con", "🗂️", "Notas, cupons e faturas"),
            i("notas", "cad", "📤", "Enviar documentos"),
            i("compras", "marketplace", "🛍️", "Marketplace"),
            i("gastos", "", "🛒", "Gastos por produto"),
            i("compras", "garantias", "🛡️", "Garantias"),
        ],
    ),
    (
        "Meu Fechamento",
        "🗓️",
        &[
            i("saldos", "", "📒", "Saldos do mês"),
            i("extratos", "", "🏦", "Extratos"),
            i("extrato", "", "🔗", "Conciliação"),
            i("fechamento", "", "✅", "Fechamento"),
            i("relatorio", "", "📑", "Relatórios"),
        ],
    ),
    (
        "Planejamento",
        "🧭",
        &[
            i("planejar", "calendario", "📅", "Calendário"),
            i("planejar", "previsao", "📉", "Previsão"),
            i("planejar", "dividas", "🧾", "Dívidas"),
        ],
    ),
    (PERFIL, "👤", &[i("config", "eu", "👤", PERFIL)]),
    (
        CADASTROS,
        "📋",
        // na ordem que o André pediu; nomes curtos, para caberem numa linha só
        &[
            i("bancos", "cad", "🏦", "Contas"),
            i("aplic", "cad", "📈", "Aplicações"),
            i("cartoes", "cad", "💳", "Cartões"),
            i("compras", "assinaturas-cad", "🔄", "Assinaturas"),
            i("pix", "cad", "⚡", "PIX"),
            i("categorias", "", "🏷️", "Categorias"),
            i("lojas", "cad", "🏪", "Estabelecimentos e fornecedores"),
            i("entradas", "", "💰", "Fontes"),
            i("motivos", "", "💸", "Descontos"),
        ],
    ),
    (
        "Configurações",
        "⚙️",
        // por ordem de importância; o que cada aba junta está em `ABAS`, em telas/config.rs
        &[
            i("config", "seguranca", "🔒", "Senha e perfis"),
            i("config", "dados", "💾", "Backup"),
            i("config", "aparencia", "🎨", "Aparência"),
            i("config", "avisos", "🔔", "Avisos"),
            i("config", "bancos", "🏦", "Bancos"),
            i("config", "lancar", "✍️", "Lançamentos"),
            i("config", "relatorios", "📑", "Relatórios"),
            i("config", "listas", "📋", "Listas"),
            i("config", "app", "🖥️", "App"),
        ],
    ),
    ("Sobre", "ℹ️", &[i("sobre", "", "ℹ️", "Sobre, ajuda e desenvolvedor")]),
];

/// O que fica dentro da aba Relatórios de Meu Fechamento.
pub const RELATORIOS: [Item; 5] = [
    i("relatorio", "", "📑", "Relatório do mês"),
    i("anual", "", "📆", "Relatório anual"),
    i("comparar", "", "⚖️", "Comparar meses"),
    i("compras", "etiquetas", "🏷️", "Etiquetas"),
    i("imposto", "", "🏛️", "Imposto de renda"),
];

/// Os lançamentos, que abrem uma janela: não são abas, mas a busca (Ctrl+K) acha.
const LANCAR: [Item; 5] = [
    i("contas", "cad", "➕", "Lançar conta a pagar"),
    i("receb", "cad", "➕", "Lançar entrada"),
    i("cartoes", "compra-cad", "➕", "Nova compra no cartão"),
    i("comissoes", "cad", "➕", "Nova comissão"),
    i("aplic", "transferir-cad", "🔁", "Transferir"),
];

/// Qual dos relatórios a tela é.
#[must_use]
pub fn relatorio(tela: &str, vis: &str) -> Option<usize> {
    RELATORIOS.iter().position(|r| r.tela == tela && (r.vis.is_empty() || r.vis == vis))
}

/// Se a tela muda com o mês do topo; nas outras o mês nem aparece.
#[must_use]
pub fn tem_mes(tela: &str, vis: &str) -> bool {
    MENU[grupo(tela, vis)].0 != CADASTROS
        && !matches!(tela, "comparar" | "imposto" | "pix" | "sobre" | "config")
        && !matches!(vis, "proximas" | "previsao" | "patrimonio" | "dividas" | "assinaturas" | "garantias")
}

/// Item da barra e aba de uma tela: a aba com a mesma tela e vista, senão a primeira com a mesma tela.
#[must_use]
pub fn lugar(tela: &str, vis: &str) -> (usize, usize) {
    let tela = match tela {
        t if relatorio(t, vis).is_some() => "relatorio",
        "receb" => "contas",
        t => t,
    };
    let achar = |f: &dyn Fn(&Item) -> bool| {
        MENU.iter().enumerate().find_map(|(g, (_, _, itens))| Some((g, itens.iter().position(f)?)))
    };
    achar(&|i| i.tela == tela && i.vis == vis).or_else(|| achar(&|i| i.tela == tela)).unwrap_or((0, 0))
}

#[must_use]
pub fn grupo(tela: &str, vis: &str) -> usize {
    lugar(tela, vis).0
}

/// Botão de cadastrar ao lado das abas: (texto, id do atalho em `ATALHOS`, formulário em `Form.aberto`).
pub type Botao = (&'static str, &'static str, &'static str);

/// Cadastro principal da tela.
#[must_use]
pub fn cadastro(tela: &str, vis: &str) -> Option<Botao> {
    Some(match tela {
        "contas" => ("➕ Saída", "ctrlN", "contas"),
        "receb" => ("➕ Entrada", "ctrlE", "receb"),
        "comissoes" if vis == "produtos" => ("➕ Novo produto", "", "produto"),
        "comissoes" => ("➕ Nova comissão", "", "comissoes"),
        "cartoes" if vis == "cad" => ("➕ Novo cartão", "", "cartao"),
        "cartoes" => ("➕ Nova compra", "", "cartoes"),
        "bancos" => ("➕ Nova conta", "", "bancos"),
        "pix" => ("➕ Nova chave", "", "pix"),
        "aplic" if vis == "transferir-cad" => ("🔁 Transferir", "", "transferir"),
        "aplic" => ("➕ Nova aplicação", "", "aplic"),
        "lojas" => ("➕ Novo", "", "lojas"),
        // só pedem o nome; o resto se preenche na lista
        "categorias" => ("➕ Nova categoria", "", "nome"),
        "entradas" => ("➕ Nova fonte", "", "nome"),
        "motivos" => ("➕ Novo motivo", "", "nome"),
        "compras" if vis.starts_with("assinaturas") => ("➕ Nova assinatura", "", "assinatura"),
        "compras" if vis == "marketplace" => ("➕ Nova compra", "", "pedido"),
        "planejar" if vis == "patrimonio" => ("➕ Novo bem", "", "bem"),
        "planejar" if vis == "dividas" => ("➕ Nova dívida", "", "divida"),
        _ => return None,
    })
}

/// Os botões da tela, da esquerda para a direita: em Meu Movimento, entrada e saída; em Contas e Aplicações, transferir.
#[must_use]
pub fn botoes(tela: &str, vis: &str) -> Vec<Botao> {
    let antes = match tela {
        "contas" => cadastro("receb", "cad"),
        "bancos" | "aplic" if MENU[grupo(tela, vis)].0 != CADASTROS && vis != "transferir-cad" => {
            cadastro("aplic", "transferir-cad")
        }
        _ => None,
    };
    // em Cadastros a aba já diz o quê: "➕ Nova", e as abas cabem numa linha só
    let curto = |b: Botao| match b.0.match_indices(' ').nth(1) {
        Some((i, _)) if MENU[grupo(tela, vis)].0 == CADASTROS => (&b.0[..i], b.1, b.2),
        _ => b,
    };
    antes.into_iter().chain(cadastro(tela, vis).map(curto)).collect()
}

/// Tira acentos e caixa para comparar ("Comissões" acha "comisso").
#[must_use]
pub fn normalizar(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

/// Busca rápida (Ctrl+K), por enquanto nos itens do menu; as telas acrescentam seus dados nos passos 13.
/// Itens repetidos (mesma tela e vista) aparecem uma vez.
#[must_use]
pub fn buscar(texto: &str) -> Vec<Item> {
    let q = normalizar(texto.trim());
    if q.is_empty() {
        return Vec::new();
    }
    let mut achados: Vec<Item> = Vec::new();
    for item in MENU.iter().flat_map(|(_, _, itens)| itens.iter()).chain(&RELATORIOS).chain(&LANCAR) {
        let menu = MENU[grupo(item.tela, item.vis)].0;
        let alvo = normalizar(&format!("{menu} {} {}", item.rotulo, tela(item.tela).map_or("", |t| t.titulo)));
        if q.split_whitespace().all(|p| alvo.contains(p))
            && !achados.iter().any(|a| a.tela == item.tela && a.vis == item.vis)
        {
            achados.push(*item);
        }
    }
    achados
}

/// Ações de teclado (`ATALHOS` do original).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    NovaConta,
    NovaEntrada,
    Buscar,
    MesAnterior,
    MesProximo,
    BuscaDaTela,
    Discreto,
    Cancelar,
}

/// `ATALHOS`: (id em `atalhosOff`, tecla, descrição), na ordem da tela de Configurações.
pub const ATALHOS: [(&str, &str, &str); 7] = [
    ("ctrlN", "Ctrl + N", "Nova conta"),
    ("ctrlE", "Ctrl + E", "Nova entrada"),
    ("ctrlK", "Ctrl + K", "Buscar em todo o app"),
    ("altSetas", "Alt + ← / →", "Mês anterior / próximo"),
    ("barra", "/", "Ir para a busca da tela"),
    ("ctrlD", "Ctrl + D", "Ocultar / mostrar os valores"),
    ("esc", "Esc", "Cancelar a edição"),
];

/// Tecla → ação, respeitando os atalhos desligados (`atalhosOff`). `tecla` é o texto da tecla ou "Left", "Right",
/// "Esc".
#[must_use]
pub fn atalho(tecla: &str, ctrl: bool, alt: bool, desligados: &[String]) -> Option<Acao> {
    let (id, acao) = match (tecla.to_lowercase().as_str(), ctrl, alt) {
        ("n", true, false) => ("ctrlN", Acao::NovaConta),
        ("e", true, false) => ("ctrlE", Acao::NovaEntrada),
        ("k", true, false) => ("ctrlK", Acao::Buscar),
        ("d", true, false) => ("ctrlD", Acao::Discreto),
        ("left", false, true) => ("altSetas", Acao::MesAnterior),
        ("right", false, true) => ("altSetas", Acao::MesProximo),
        ("/", false, false) => ("barra", Acao::BuscaDaTela),
        ("esc", false, false) => ("esc", Acao::Cancelar),
        _ => return None,
    };
    (!desligados.iter().any(|d| d == id)).then_some(acao)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn menu_so_aponta_para_telas_que_existem() {
        for (titulo, icone, itens) in MENU {
            assert!(!crate::icones::nome(icone).is_empty(), "sem ícone: {titulo}");
            for it in itens {
                assert!(tela(it.tela).is_some(), "{}", it.tela);
                assert!(!crate::icones::nome(it.icone).is_empty(), "aba sem ícone: {}", it.rotulo);
            }
        }
        // toda tela tem um lugar no menu
        for t in TELAS {
            let (g, a) = lugar(t.id, "");
            assert!(MENU[g].2[a].tela == t.id || relatorio(t.id, "").is_some(), "{} fora do menu", t.id);
        }
        assert_eq!(
            MENU.map(|g| g.0),
            [
                "Dashboard",
                "Meu Movimento",
                "Meus Bancos",
                "Minhas Vendas",
                "Notas Fiscais",
                "Meu Fechamento",
                "Planejamento",
                "Meu Perfil",
                "Cadastros",
                "Configurações",
                "Sobre"
            ]
        );
        assert_eq!(MENU[NO_ALTO].0, PERFIL);
    }

    #[test]
    fn lugar_da_tela_pela_vista() {
        let nome = |t: &str, v: &str| {
            let (g, a) = lugar(t, v);
            (MENU[g].0, MENU[g].2[a].rotulo)
        };
        assert_eq!(nome("painel", "").0, "Dashboard");
        assert_eq!(nome("contas", "con"), ("Meu Movimento", "Entradas e saídas"));
        assert_eq!(nome("contas", "cad"), ("Meu Movimento", "Entradas e saídas"), "lançar não fica em Cadastros");
        assert_eq!(nome("receb", "cad"), ("Meu Movimento", "Entradas e saídas"));
        assert_eq!(nome("anual", ""), ("Meu Fechamento", "Relatórios"));
        assert_eq!(nome("extratos", ""), ("Meu Fechamento", "Extratos"));
        assert_eq!(nome("aplic", "transferir-cad"), ("Meus Bancos", "Aplicações"));
        assert_eq!(nome("cartoes", "compra-cad"), ("Meus Bancos", "Cartões"));
        assert_eq!(nome("bancos", "cad"), (CADASTROS, "Contas"));
        assert_eq!(nome("notas", "cad"), ("Notas Fiscais", "Enviar documentos"));
        assert_eq!(nome("config", "eu").0, PERFIL);
        assert_eq!(nome("config", "seguranca").0, "Configurações");
        assert_eq!(nome("config", "dados").0, "Configurações");
        assert_eq!(nome("planejar", "dividas"), ("Planejamento", "Dívidas"));
        assert_eq!(nome("planejar", "metas"), ("Minhas Vendas", "Metas"));
        assert_eq!(nome("comissoes", "produtos"), ("Minhas Vendas", "Meus Produtos"));
        assert_eq!(cadastro("comissoes", "produtos").unwrap().2, "produto");
        assert_eq!(cadastro("comissoes", "con").unwrap().2, "comissoes");
        assert_eq!(nome("planejar", "patrimonio"), ("Meus Bancos", "Patrimônio"));
        assert_eq!(nome("compras", "etiquetas"), ("Meu Fechamento", "Relatórios"));
        assert_eq!(nome("compras", "assinaturas"), ("Meu Movimento", "Assinaturas"));
        assert_eq!(nome("compras", "marketplace"), ("Notas Fiscais", "Marketplace"));
        assert!(tem_mes("compras", "etiquetas") && tem_mes("compras", "marketplace"));
        assert!(tem_mes("planejar", "calendario") && !tem_mes("planejar", "dividas"));
        assert!(tem_mes("bancos", "con") && !tem_mes("bancos", "cad"));
        assert!(tem_mes("contas", "con") && !tem_mes("contas", "proximas"));
    }

    #[test]
    fn botoes_de_cada_tela() {
        let textos = |t: &str, v: &str| botoes(t, v).iter().map(|b| b.0).collect::<Vec<_>>();
        assert_eq!(textos("contas", "con"), ["➕ Entrada", "➕ Saída"]);
        assert_eq!(textos("aplic", "con"), ["🔁 Transferir", "➕ Nova aplicação"]);
        assert_eq!(textos("aplic", "transferir-cad"), ["🔁 Transferir"]);
        assert_eq!(textos("aplic", "cad"), ["➕ Nova"], "em Cadastros não se transfere");
        assert_eq!(textos("painel", ""), [""; 0]);
    }

    #[test]
    fn busca_ignora_acentos_e_repete_uma_vez() {
        let r = buscar("COMISSÕ");
        assert_eq!(r.len(), 4, "consulta, produtos, plataformas e cadastro");
        assert!(buscar("CONCILIACAO").iter().any(|i| i.tela == "extrato"));
        assert_eq!(buscar("  "), []);
        assert!(buscar("relatorio anual").iter().all(|i| i.tela == "anual"));
        assert!(buscar("entrada").iter().any(|i| i.tela == "receb"), "lançar também se acha");
        assert!(buscar("senha perfis").iter().any(|i| i.vis == "seguranca"));
    }

    #[test]
    fn atalhos_e_desligados() {
        assert_eq!(atalho("k", true, false, &[]), Some(Acao::Buscar));
        assert_eq!(atalho("K", true, false, &[]), Some(Acao::Buscar));
        assert_eq!(atalho("Left", false, true, &[]), Some(Acao::MesAnterior));
        assert_eq!(atalho("k", false, false, &[]), None);
        assert_eq!(atalho("Left", false, true, &["altSetas".into()]), None);
        assert_eq!(ATALHOS.len(), 7);
    }
}
