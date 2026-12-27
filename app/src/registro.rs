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

/// As 24 telas: as 22 de `docs/legado/telas.md`, "Aplicações" (`data-view="aplic cofrinhos"`) e "Extratos das contas",
/// que o original não tem.
pub const TELAS: [Tela; 24] = [
    t("painel", "Dashboard", "📊", "13e"),
    t("contas", "Minhas contas", "🧾", "13a"),
    t("receb", "Recebidos: salários, vendas e PIX", "📥", "13a"),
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
    t("projecao", "Projeção dos próximos 3 meses", "📈", "13g"),
    t("comparar", "Comparar meses", "⚖️", "13g"),
    t("entradas", "Fontes de entrada", "💰", "13a"),
    t("categorias", "Categorias e orçamentos", "🏷️", "13a"),
    t("motivos", "Motivos de desconto", "💸", "13g"),
    t("notas", "Notas fiscais", "🧾", "13c"),
    t("gastos", "Gastos por produto", "🛒", "13c"),
    t("lojas", "Estabelecimentos", "🏪", "13c"),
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

/// Só o que se cadastra uma vez (categorias, bancos, chaves…); lançamentos ficam nas outras abas.
pub const CADASTROS: &str = "Cadastros";

/// Abas da barra de cima, na ordem que o André pediu: (título, ícone, itens). O menu lateral mostra só os itens da aba
/// atual; no Dashboard, os relatórios. O penúltimo grupo (Cadastros) e o último, sem título (Sobre e Configurações), são
/// ícones no canto da barra.
pub const MENU: [(&str, &str, &[Item]); 8] = [
    (
        "Dashboard",
        "📊",
        &[
            i("painel", "", "📊", "Dashboard"),
            i("relatorio", "", "📑", "Relatório do mês"),
            i("anual", "", "📆", "Relatório anual"),
            i("projecao", "", "📈", "Projeção dos próximos 3 meses"),
            i("comparar", "", "⚖️", "Comparar meses"),
        ],
    ),
    (
        "Minhas contas",
        "🧾",
        &[
            i("contas", "con", "🧾", "A pagar e pagas"),
            i("contas", "cad", "➕", "Lançar conta"),
            i("cartoes", "compra-cad", "➕", "Nova compra no cartão"),
        ],
    ),
    (
        "Recebidos",
        "📥",
        &[
            i("receb", "con", "📥", "Salários, vendas e PIX"),
            i("receb", "cad", "➕", "Nova entrada"),
            i("comissoes", "con", "🤝", "Comissões"),
            i("comissoes", "cad", "➕", "Nova comissão"),
        ],
    ),
    (
        "Bancos",
        "🏦",
        &[
            i("bancos", "con", "🏦", "Meus bancos"),
            i("cartoes", "con", "💳", "Faturas dos cartões"),
            i("aplic", "con", "📈", "Aplicações"),
            i("aplic", "transferir-cad", "🔁", "Transferir"),
            i("pix", "con", "⚡", "Chaves PIX"),
        ],
    ),
    (
        "Saldos e extratos",
        "🔁",
        &[
            i("saldos", "", "📒", "Saldos do mês"),
            i("extratos", "", "📑", "Extratos das contas"),
            i("extrato", "", "🔗", "Conciliação bancária"),
            i("fechamento", "", "✅", "Fechamento do mês"),
        ],
    ),
    (
        "Notas fiscais",
        "🗂️",
        &[
            i("notas", "con", "🗂️", "Notas, cupons e faturas"),
            i("notas", "cad", "📤", "Enviar documentos"),
            i("gastos", "", "🛒", "Gastos por produto"),
            i("lojas", "con", "🏪", "Estabelecimentos"),
        ],
    ),
    (
        CADASTROS,
        "📋",
        &[
            i("aplic", "cad", "📈", "Aplicações"),
            i("cartoes", "cad", "💳", "Cartões"),
            i("categorias", "", "🏷️", "Categorias e orçamentos"),
            i("pix", "cad", "⚡", "Chaves PIX"),
            i("bancos", "cad", "🏦", "Contas bancárias"),
            i("lojas", "cad", "🏪", "Estabelecimentos"),
            i("entradas", "", "💰", "Fontes de entrada"),
            i("bancos", "fornecedores-cad", "👥", "Fornecedores (quem eu pago)"),
            i("motivos", "", "💸", "Motivos de desconto"),
        ],
    ),
    ("", "", &[i("sobre", "", "ℹ️", "Sobre, ajuda e desenvolvedor"), i("config", "", "⚙️", "Configurações")]),
];

/// Se a tela muda com o mês do topo; nas outras o mês nem aparece.
#[must_use]
pub fn tem_mes(tela: &str, vis: &str) -> bool {
    MENU[grupo(tela, vis)].0 != CADASTROS && !matches!(tela, "projecao" | "comparar" | "pix" | "sobre" | "config")
}

/// Aba (grupo do `MENU`) de uma tela: o item com a mesma tela e vista, senão o primeiro com a mesma tela.
#[must_use]
pub fn grupo(tela: &str, vis: &str) -> usize {
    let achar = |f: &dyn Fn(&Item) -> bool| MENU.iter().position(|(_, _, itens)| itens.iter().any(f));
    achar(&|i| i.tela == tela && i.vis == vis).or_else(|| achar(&|i| i.tela == tela)).unwrap_or(0)
}

/// Cadastro da tela, no botão ao lado do título: (texto, id do atalho em `ATALHOS`, formulário em `Form.aberto`).
#[must_use]
pub fn cadastro(tela: &str, vis: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match tela {
        "contas" => ("➕ Lançar conta", "ctrlN", "contas"),
        "receb" => ("➕ Nova entrada", "ctrlE", "receb"),
        "comissoes" => ("➕ Nova comissão", "", "comissoes"),
        "cartoes" if vis == "cad" => ("➕ Novo cartão", "", "cartao"),
        "cartoes" => ("➕ Nova compra", "", "cartoes"),
        "bancos" if vis == "fornecedores-cad" => ("➕ Novo fornecedor", "", "favorecido"),
        "bancos" => ("➕ Nova conta bancária", "", "bancos"),
        "pix" => ("➕ Nova chave", "", "pix"),
        "aplic" if vis == "transferir-cad" => ("🔁 Transferir", "", "transferir"),
        "aplic" => ("➕ Nova aplicação", "", "aplic"),
        "lojas" => ("➕ Novo estabelecimento", "", "lojas"),
        // só pedem o nome; o resto se preenche na lista
        "categorias" => ("➕ Nova categoria", "", "nome"),
        "entradas" => ("➕ Nova fonte de entrada", "", "nome"),
        "motivos" => ("➕ Novo motivo de desconto", "", "nome"),
        _ => return None,
    })
}

/// Telas que podem abrir o app (`telaInicial`, opções do original).
pub const TELAS_INICIAIS: [&str; 6] = ["painel", "contas", "receb", "notas", "extrato", "saldos"];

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
    for item in MENU.iter().flat_map(|(_, _, itens)| itens.iter()) {
        let alvo = normalizar(&format!("{} {}", item.rotulo, tela(item.tela).map_or("", |t| t.titulo)));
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
            assert_eq!(titulo.is_empty(), crate::icones::nome(icone).is_empty(), "aba sem ícone: {titulo}");
            for it in itens {
                assert!(tela(it.tela).is_some(), "{}", it.tela);
            }
        }
        // toda tela aparece no menu
        for t in TELAS {
            assert!(MENU.iter().any(|(_, _, itens)| itens.iter().any(|i| i.tela == t.id)), "{} fora do menu", t.id);
        }
        assert!(TELAS_INICIAIS.iter().all(|t| tela(t).is_some()));
    }

    #[test]
    fn aba_da_tela_pela_vista() {
        assert_eq!(grupo("painel", ""), 0);
        assert_eq!(grupo("contas", "con"), 1);
        assert_eq!(grupo("contas", "cad"), 1, "lançar conta não fica em Cadastros");
        assert_eq!(grupo("contas", "outra"), 1);
        assert_eq!(grupo("receb", "cad"), 2);
        assert_eq!((grupo("anual", ""), grupo("aplic", "con")), (0, 3), "os relatórios ficam no Dashboard");
        assert_eq!(grupo("notas", "cad"), 5);
        assert_eq!((MENU[6].0, grupo("bancos", "cad"), grupo("cartoes", "compra-cad")), (CADASTROS, 6, 1));
        assert_eq!(grupo("config", ""), 7);
        assert!(tem_mes("bancos", "con") && !tem_mes("bancos", "cad"));
    }

    #[test]
    fn busca_ignora_acentos_e_repete_uma_vez() {
        let r = buscar("COMISSÕ");
        assert_eq!(r.len(), 2, "consulta e cadastro");
        assert!(buscar("CONCILIACAO").iter().any(|i| i.tela == "extrato"));
        assert_eq!(buscar("  "), []);
        assert!(buscar("relatorio anual").iter().all(|i| i.tela == "anual"));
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
