//! `AppEstado`: os dados do perfil em memória e o estado da navegação (tela, vista, mês, filtros lembrados,
//! modo discreto). Sem Slint, para testar sem janela; `main.rs` liga isto à interface.

use std::cell::RefCell;
use std::rc::Rc;

use chrono::NaiveDate;
use fc_core::data::{AnoMes, MESES_LONGOS};
use fc_core::entidades::Dados;
use fc_core::regras::analises::mes_de;
use serde_json::{Map, Value};

use crate::registro::{self, TELAS_INICIAIS};

/// Estado compartilhado pelos adaptadores das telas (tudo roda na thread da interface).
pub type Estado = Rc<RefCell<AppEstado>>;

#[derive(Debug)]
pub struct AppEstado {
    pub dados: Dados,
    #[allow(dead_code, reason = "usado pelas telas a partir do passo 13")]
    pub hoje: NaiveDate,
    /// Mês financeiro mostrado nas telas que têm navegação por mês.
    pub mes: AnoMes,
    pub tela: &'static str,
    pub vis: String,
    /// Valores escondidos (Ctrl+D).
    pub discreto: bool,
}

impl AppEstado {
    /// Abre na tela inicial das configurações (`telaInicial`), ou no Dashboard.
    #[must_use]
    pub fn novo(dados: Dados, hoje: NaiveDate) -> Self {
        let inicial = dados.cfg.extras.get("telaInicial").and_then(Value::as_str).unwrap_or("painel");
        let tela = TELAS_INICIAIS.iter().copied().find(|t| *t == inicial).unwrap_or("painel");
        let discreto = dados.cfg.extras.get("discretoAoAbrir").and_then(Value::as_bool).unwrap_or(false);
        Self { mes: mes_de(&dados.cfg, hoje), dados, hoje, tela, vis: String::new(), discreto }
    }

    /// Vai para uma tela; `false` (e nada muda) se a tela não existe.
    pub fn ir_para(&mut self, tela: &str, vis: &str) -> bool {
        let Some(t) = registro::tela(tela) else { return false };
        self.tela = t.id;
        vis.clone_into(&mut self.vis);
        true
    }

    pub fn mudar_mes(&mut self, delta: i32) {
        self.mes = self.mes.somar(delta);
    }

    /// "dezembro de 2026".
    #[must_use]
    pub fn rotulo_mes(&self) -> String {
        format!("{} de {}", MESES_LONGOS[self.mes.mes as usize - 1], self.mes.ano)
    }

    #[allow(dead_code, reason = "usado pelas telas a partir do passo 13")]
    /// Filtro lembrado de uma tela (`cfg.filtros[tela]`, como no `restaurarFiltros` do original).
    #[must_use]
    pub fn filtro(&self, tela: &str) -> Option<&Value> {
        self.dados.cfg.extras.get("filtros").and_then(|f| f.get(tela))
    }

    #[allow(dead_code, reason = "usado pelas telas a partir do passo 13")]
    /// Guarda o filtro da tela; `Value::Null` apaga.
    pub fn lembrar_filtro(&mut self, tela: &str, valor: Value) {
        let filtros = self.dados.cfg.extras.entry("filtros").or_insert_with(|| Value::Object(Map::new()));
        if !filtros.is_object() {
            *filtros = Value::Object(Map::new());
        }
        let mapa = filtros.as_object_mut().expect("é objeto");
        if valor.is_null() {
            mapa.remove(tela);
        } else {
            mapa.insert(tela.to_owned(), valor);
        }
    }

    /// Atalhos desligados nas Configurações (`atalhosOff`).
    #[must_use]
    pub fn atalhos_desligados(&self) -> Vec<String> {
        self.dados
            .cfg
            .extras
            .get("atalhosOff")
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
    }
}

#[cfg(test)]
mod testes {
    use super::AppEstado;
    use chrono::NaiveDate;
    use fc_core::entidades::Dados;
    use serde_json::json;

    fn hoje() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 15).unwrap()
    }

    #[test]
    fn abre_na_tela_inicial_e_navega() {
        let mut d = Dados::exemplo();
        d.cfg.extras.insert("telaInicial".into(), "contas".into());
        let mut e = AppEstado::novo(d, hoje());
        assert_eq!((e.tela, e.rotulo_mes().as_str()), ("contas", "dezembro de 2026"));
        assert!(e.ir_para("bancos", "cad"));
        assert!(!e.ir_para("nao-existe", ""));
        assert_eq!((e.tela, e.vis.as_str()), ("bancos", "cad"));
        e.mudar_mes(1);
        assert_eq!(e.rotulo_mes(), "janeiro de 2027");
        let mut d = Dados::exemplo();
        d.cfg.extras.insert("telaInicial".into(), "config".into());
        assert_eq!(AppEstado::novo(d, hoje()).tela, "painel", "só as telas iniciais do original");
    }

    #[test]
    fn filtros_lembrados_por_tela() {
        let mut e = AppEstado::novo(Dados::exemplo(), hoje());
        e.lembrar_filtro("contas", json!({"sit": "aberta"}));
        e.lembrar_filtro("receb", json!("x"));
        assert_eq!(e.filtro("contas"), Some(&json!({"sit": "aberta"})));
        e.lembrar_filtro("contas", serde_json::Value::Null);
        assert_eq!(e.filtro("contas"), None);
        assert_eq!(e.filtro("receb"), Some(&json!("x")));
        e.dados.cfg.extras.insert("atalhosOff".into(), json!(["ctrlK"]));
        assert_eq!(e.atalhos_desligados(), ["ctrlK"]);
    }
}
