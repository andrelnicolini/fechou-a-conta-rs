//! `AppEstado`: os dados do perfil em memória e o estado da navegação (tela, vista, mês, filtros lembrados,
//! modo discreto). Sem Slint, para testar sem janela; `main.rs` liga isto à interface.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use fc_core::data::{AnoMes, MESES_LONGOS};
use fc_core::entidades::Dados;
use fc_core::regras::analises::mes_de;
use serde_json::{Map, Value};

use crate::acesso::{Erro, Sessao, TravaPin};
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
    /// Perfil aberto; `None` antes de entrar e no modo demo (que nunca grava).
    pub sessao: Option<Sessao>,
    pub demo: bool,
    pub ultima_atividade: Instant,
    pub trava_pin: TravaPin,
    /// Gravar o arquivo da sincronização 3 s depois da última mudança nos dados.
    pub sync: fc_sync::pasta::Atraso,
    /// Resumo dos dados (sem o `cfg`) na última gravação: mudou = `mudouDesdeSync`.
    assinatura: u64,
}

/// O dia de hoje. Só no build de depuração, `FC_HOJE=aaaa-mm-dd` finge outro dia.
#[must_use]
pub fn hoje() -> NaiveDate {
    let teste = cfg!(debug_assertions).then(|| std::env::var("FC_HOJE").ok()).flatten();
    teste.and_then(|t| t.parse().ok()).unwrap_or_else(|| chrono::Local::now().date_naive())
}

/// Como o original (`salvar`): só mudança fora do `cfg` conta como "mudou desde a sincronização".
fn assinatura(d: &Dados) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut v = serde_json::to_value(d).unwrap_or_default();
    if let Value::Object(m) = &mut v {
        m.remove("cfg");
    }
    let mut h = std::hash::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

impl AppEstado {
    /// Abre na tela inicial das configurações (`telaInicial`), ou no Dashboard.
    #[must_use]
    pub fn novo(dados: Dados, hoje: NaiveDate) -> Self {
        let inicial = dados.cfg.extras.get("telaInicial").and_then(Value::as_str).unwrap_or("painel");
        let tela = TELAS_INICIAIS.iter().copied().find(|t| *t == inicial).unwrap_or("painel");
        let discreto = dados.cfg.extras.get("discretoAoAbrir").and_then(Value::as_bool).unwrap_or(false);
        Self {
            mes: mes_de(&dados.cfg, hoje),
            assinatura: assinatura(&dados),
            sync: fc_sync::pasta::Atraso::default(),
            dados,
            hoje,
            tela,
            vis: String::new(),
            discreto,
            sessao: None,
            demo: false,
            ultima_atividade: Instant::now(),
            trava_pin: TravaPin::default(),
        }
    }

    /// Troca tudo pelo perfil que acabou de abrir (ou pelo demo, com `sessao` = `None`).
    pub fn abrir(&mut self, dados: Dados, sessao: Option<Sessao>, demo: bool) {
        *self = Self { sessao, demo, ..Self::novo(dados, self.hoje) };
        // como o original ao abrir: as faturas dos cartões acompanham as compras (grava na próxima mudança)
        fc_core::regras::cartao::sincronizar_faturas(&mut self.dados, &mut crate::acesso::novo_id);
        // a opção "mês financeiro" saiu: o mês é o do calendário em todas as telas
        self.dados.cfg.dia_inicio = 1;
        self.mes = mes_de(&self.dados.cfg, self.hoje);
        crate::telas::saldos::separar_parciais(&mut self.dados, self.hoje);
        crate::telas::categorias::categorizar_aportes(&mut self.dados);
        fc_core::regras::conciliacao::separar_comissoes(&mut self.dados);
        crate::telas::entradas::livros_e_recompensas(&mut self.dados, &mut crate::acesso::novo_id);
        fc_core::regras::lancamentos::em_ordem(&mut self.dados);
        if let Some(s) = &self.sessao {
            // não impede abrir: no pior caso o arquivo sem dono fica para a próxima vez
            let _ = s.apagar_anexos_orfaos(&self.dados);
        }
        // as faturas acertadas ao abrir não são "mudança" para a sincronização
        self.assinatura = assinatura(&self.dados);
    }

    /// Acabou de receber ou enviar a sincronização: os dados de agora são os sincronizados.
    pub fn sincronizado(&mut self) {
        self.assinatura = assinatura(&self.dados);
        self.dados.cfg.mudou_desde_sync = Some(false);
        self.sync.cancelar();
    }

    /// Sai do perfil: a chave do banco sai da memória junto com a sessão.
    pub fn fechar(&mut self) {
        *self = Self::novo(Dados::default(), self.hoje);
    }

    /// Grava os dados no banco do perfil (no demo não grava nada).
    ///
    /// # Errors
    /// Erro de SQL; o banco fica como estava.
    pub fn salvar(&mut self) -> Result<(), Erro> {
        let nova = assinatura(&self.dados);
        if nova != self.assinatura {
            self.dados.cfg.mudou_desde_sync = Some(true);
            self.sync.mudou(Instant::now());
        }
        if let Some(s) = &mut self.sessao {
            s.salvar(&self.dados)?;
        }
        self.assinatura = nova;
        Ok(())
    }

    pub fn mexeu(&mut self) {
        self.ultima_atividade = Instant::now();
    }

    /// Com PIN, bloqueia depois de `cfg.bloqueio` minutos parado (padrão 15; 0 = só ao abrir), como o original.
    #[must_use]
    pub fn deve_bloquear(&self, agora: Instant) -> bool {
        let minutos = self.dados.cfg.extras.get("bloqueio").and_then(Value::as_u64).unwrap_or(15);
        minutos > 0
            && self.sessao.as_ref().is_some_and(Sessao::tem_pin)
            && agora.duration_since(self.ultima_atividade) > Duration::from_secs(minutos * 60)
    }

    /// "Vamos começar? São 3 passos": só fora do demo e enquanto não há banco, conta nem entrada.
    #[must_use]
    pub fn boas_vindas(&self) -> bool {
        !self.demo && self.dados.contas.is_empty() && self.dados.receb.is_empty() && self.dados.bancos.is_empty()
    }

    /// Primeiro nome para o "Olá, …" do cadeado.
    #[must_use]
    pub fn primeiro_nome(&self) -> Option<String> {
        let nome = self.dados.cfg.extras.get("nome").and_then(Value::as_str)?;
        nome.split_whitespace().next().map(str::to_owned)
    }

    /// Vai para uma tela; `false` (e nada muda) se a tela não existe.
    pub fn ir_para(&mut self, tela: &str, vis: &str) -> bool {
        // as entradas aparecem em Meu Movimento, junto com as contas
        let (tela, vis) = if tela == "receb" { ("contas", "con") } else { (tela, vis) };
        let Some(t) = registro::tela(tela) else { return false };
        self.tela = t.id;
        vis.clone_into(&mut self.vis);
        true
    }

    pub fn mudar_mes(&mut self, delta: i32) {
        self.mes = self.mes.somar(delta);
    }

    /// "DEZEMBRO/2026".
    #[must_use]
    pub fn rotulo_mes(&self) -> String {
        format!("{}/{}", MESES_LONGOS[self.mes.mes as usize - 1], self.mes.ano).to_uppercase()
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
    fn so_mudanca_nos_dados_conta_para_a_sincronizacao() {
        let mut e = AppEstado::novo(Dados::exemplo(), hoje());
        e.dados.cfg.extras.insert("tema".into(), json!("roxo"));
        e.salvar().unwrap();
        assert_ne!(e.dados.cfg.mudou_desde_sync, Some(true), "mudar só a configuração não conta");
        e.dados.contas.clear();
        e.salvar().unwrap();
        assert_eq!(e.dados.cfg.mudou_desde_sync, Some(true));
        e.sincronizado();
        e.salvar().unwrap();
        assert_eq!(e.dados.cfg.mudou_desde_sync, Some(false));
    }

    #[test]
    fn abre_na_tela_inicial_e_navega() {
        let mut d = Dados::exemplo();
        d.cfg.extras.insert("telaInicial".into(), "contas".into());
        let mut e = AppEstado::novo(d, hoje());
        assert_eq!((e.tela, e.rotulo_mes().as_str()), ("contas", "DEZEMBRO/2026"));
        assert!(e.ir_para("bancos", "cad"));
        assert!(!e.ir_para("nao-existe", ""));
        assert!(e.ir_para("receb", "cad") && e.tela == "contas", "entradas e saídas numa tela só");
        assert!(e.ir_para("bancos", "cad"));
        assert_eq!((e.tela, e.vis.as_str()), ("bancos", "cad"));
        e.mudar_mes(1);
        assert_eq!(e.rotulo_mes(), "JANEIRO/2027");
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

    #[test]
    fn demo_boas_vindas_e_bloqueio() {
        let mut e = AppEstado::novo(Dados::default(), hoje());
        assert!(e.boas_vindas(), "perfil vazio mostra os 3 passos");
        e.ir_para("contas", "");
        e.abrir(crate::acesso::dados_demo(hoje()), None, true);
        assert!(e.demo && !e.boas_vindas() && e.tela == "painel");
        assert!(e.salvar().is_ok(), "demo não grava nada");
        let depois = std::time::Instant::now() + std::time::Duration::from_secs(3600);
        assert!(!e.deve_bloquear(depois), "sem PIN nunca bloqueia");
        e.dados.cfg.extras.insert("nome".into(), json!("Ana Maria Souza"));
        assert_eq!(e.primeiro_nome().as_deref(), Some("Ana"));
        e.fechar();
        assert!(!e.demo && e.dados.contas.is_empty());
    }
}
