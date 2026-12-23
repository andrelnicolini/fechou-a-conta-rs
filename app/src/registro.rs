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

/// As 23 telas: as 22 de `docs/legado/telas.md` e "Aplicações e cofrinhos" (`data-view="aplic cofrinhos"`).
pub const TELAS: [Tela; 23] = [
    t("painel", "Dashboard", "📊", "13e"),
    t("contas", "Contas a pagar", "🧾", "13a"),
    t("receb", "A receber", "📥", "13a"),
    t("comissoes", "Comissões", "🤝", "13a"),
    t("cartoes", "Cartões", "💳", "13b"),
    t("bancos", "Bancos", "🏦", "13b"),
    t("pix", "Chaves PIX", "⚡", "13b"),
    t("aplic", "Aplicações e cofrinhos", "📈", "13b"),
    t("saldos", "Saldos do mês (1º e último dia)", "📒", "13d"),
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

/// Grupos do menu, na ordem do HTML do original (no notebook `menuOrdem`, `menuOcultos` e `menuCurto` não valem).
/// Cada grupo com título é uma aba da barra de cima; o menu lateral mostra só os itens da aba atual. O último
/// grupo, sem título, é Sobre e Configurações (ícones na barra).
pub const MENU: [(&str, &[Item]); 7] = [
    ("Dashboard", &[i("painel", "", "📊", "Dashboard")]),
    (
        "Consultas",
        &[
            i("contas", "con", "🧾", "Contas a pagar"),
            i("receb", "con", "📥", "A receber"),
            i("comissoes", "con", "🤝", "Comissões"),
            i("cartoes", "con", "💳", "Faturas dos cartões"),
            i("bancos", "con", "🏦", "Saldos dos bancos"),
            i("pix", "con", "⚡", "Chaves PIX"),
            i("aplic", "cofrinhos", "🐷", "Cofrinhos"),
            i("aplic", "con", "📈", "Aplicações"),
        ],
    ),
    (
        "Movimento",
        &[
            i("saldos", "", "📒", "Saldos do mês (1º e último dia)"),
            i("extrato", "", "🔗", "Conciliação bancária"),
            i("fechamento", "", "✅", "Fechamento do mês"),
        ],
    ),
    (
        "Relatórios",
        &[
            i("relatorio", "", "📑", "Relatório do mês"),
            i("anual", "", "📆", "Relatório anual"),
            i("projecao", "", "📈", "Projeção dos próximos 3 meses"),
            i("comparar", "", "⚖️", "Comparar meses"),
        ],
    ),
    (
        "Cadastros",
        &[
            i("contas", "cad", "🧾", "Contas a pagar"),
            i("receb", "cad", "📥", "A receber"),
            i("comissoes", "cad", "🤝", "Comissões"),
            i("cartoes", "cad", "💳", "Cartões e compras no cartão"),
            i("bancos", "cad", "🏦", "Contas bancárias e de quem eu pago"),
            i("pix", "cad", "⚡", "Chaves PIX"),
            i("aplic", "cofrinhos-cad", "🐷", "Cofrinhos"),
            i("aplic", "cad", "📈", "Aplicações"),
            i("entradas", "", "💰", "Fontes de entrada"),
            i("categorias", "", "🏷️", "Categorias e orçamentos"),
            i("motivos", "", "💸", "Motivos de desconto"),
        ],
    ),
    (
        "Notas fiscais",
        &[
            i("notas", "con", "🗂️", "Notas, cupons e faturas"),
            i("notas", "cad", "📤", "Enviar documentos"),
            i("gastos", "", "🛒", "Gastos por produto"),
            i("lojas", "con", "🏪", "Estabelecimentos"),
            i("lojas", "cad", "➕", "Cadastrar estabelecimento"),
        ],
    ),
    ("", &[i("sobre", "", "ℹ️", "Sobre, ajuda e desenvolvedor"), i("config", "", "⚙️", "Configurações")]),
];

/// Aba (grupo do `MENU`) de uma tela: o item com a mesma tela e vista, senão o primeiro com a mesma tela.
#[must_use]
pub fn grupo(tela: &str, vis: &str) -> usize {
    let achar = |f: &dyn Fn(&Item) -> bool| MENU.iter().position(|(_, itens)| itens.iter().any(f));
    achar(&|i| i.tela == tela && i.vis == vis).or_else(|| achar(&|i| i.tela == tela)).unwrap_or(0)
}

/// Cadastro da tela, no botão ao lado do título: (texto, id do atalho em `ATALHOS`).
#[must_use]
pub fn cadastro(tela: &str, vis: &str) -> Option<(&'static str, &'static str)> {
    Some(match tela {
        "contas" => ("➕ Lançar conta", "ctrlN"),
        "receb" => ("➕ Nova entrada", "ctrlE"),
        "comissoes" => ("➕ Nova comissão", ""),
        "cartoes" => ("➕ Nova compra", ""),
        "bancos" => ("➕ Nova conta bancária", ""),
        "pix" => ("➕ Nova chave", ""),
        "aplic" if vis.starts_with("cofrinhos") => ("➕ Novo cofrinho", ""),
        "aplic" => ("➕ Nova aplicação", ""),
        "lojas" => ("➕ Novo estabelecimento", ""),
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
    for item in MENU.iter().flat_map(|(_, itens)| itens.iter()) {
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
        for (_, itens) in MENU {
            for it in itens {
                assert!(tela(it.tela).is_some(), "{}", it.tela);
            }
        }
        // toda tela aparece no menu
        for t in TELAS {
            assert!(MENU.iter().any(|(_, itens)| itens.iter().any(|i| i.tela == t.id)), "{} fora do menu", t.id);
        }
        assert!(TELAS_INICIAIS.iter().all(|t| tela(t).is_some()));
    }

    #[test]
    fn aba_da_tela_pela_vista() {
        assert_eq!(grupo("painel", ""), 0);
        assert_eq!(grupo("contas", "con"), 1);
        assert_eq!(grupo("contas", "cad"), 4);
        assert_eq!(grupo("contas", "outra"), 1);
        assert_eq!(grupo("notas", "cad"), 5);
        assert_eq!(grupo("config", ""), 6);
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
