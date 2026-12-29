//! Formatação enquanto se digita (valor em reais e data), contas do calendário e Enter = próximo campo.

use chrono::{Datelike, Local, NaiveDate};
use fc_core::dinheiro::Centavos;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

use crate::telas::contas::ler_data;
use crate::{Digitado, Mascara, Principal};

/// Quantos algarismos (e vírgula) ficam à direita do cursor depois da digitação.
fn a_direita(antes: &str, novo: &str) -> usize {
    let (a, n) = (antes.chars().count(), novo.chars().count());
    // selecionou tudo e digitou por cima: o cursor fica depois do que foi digitado
    if n <= 1 {
        return 0;
    }
    let igual = antes.chars().zip(novo.chars()).take_while(|(a, b)| a == b).count();
    let resto = a.min(n) - igual;
    antes
        .chars()
        .rev()
        .zip(novo.chars().rev())
        .take(resto)
        .take_while(|(a, b)| a == b)
        .filter(|(_, c)| c.is_ascii_digit() || *c == ',')
        .count()
}

/// Posição do cursor em `t` com `direita` algarismos depois dele (0 = no fim).
fn cursor(t: &str, direita: usize) -> usize {
    if direita == 0 {
        return t.len();
    }
    (0..=t.len())
        .filter(|i| t.is_char_boundary(*i))
        .find(|i| t[*i..].bytes().filter(|c| c.is_ascii_digit() || *c == b',').count() == direita)
        .unwrap_or(t.len())
}

/// Entrou mais de um caractere de uma vez, mesmo por cima do que estava escrito?
fn colou(antes: &str, novo: &str) -> bool {
    let (n, a) = (novo.chars().count(), antes.chars().count());
    let inicio = antes.chars().zip(novo.chars()).take_while(|(x, y)| x == y).count();
    let fim = antes.chars().rev().zip(novo.chars().rev()).take_while(|(x, y)| x == y).count();
    n - inicio - fim.min(n - inicio).min(a - inicio) > 1
}

/// O texto do campo sem o "R$" (ou "US$") que aparece na frente.
fn limpo(t: &str) -> String {
    t.chars().filter(|c| !matches!(c, 'R' | 'U' | 'S' | '$' | ' ' | '\u{a0}')).collect()
}

/// Como o campo mostra: "1.500,00" → "R$ 1.500,00"; vazio continua vazio.
fn com(moeda: &str, t: &str) -> String {
    let t = limpo(t);
    if t.is_empty() { t } else { format!("{moeda} {t}") }
}

/// "1500" → "1.500"; "1500,5" → "1.500,5". Ponto digitado (teclado numérico) vira vírgula; texto colado
/// ("1500.50", "R$ 80") é lido como o app lê os valores. Devolve também a posição do cursor. `casas`: depois da vírgula (a cotação tem 4).
fn valor(antes: &str, novo: &str, casas: usize) -> (String, usize) {
    let (antes, novo) = (&*limpo(antes), &*limpo(novo));
    if casas == 2
        && colou(antes, novo)
        && let Some(c) = Centavos::ler(novo)
    {
        let t = if c.0 < 0 { format!("-{}", c.abs().numero()) } else { c.numero() };
        let fim = t.len();
        return (t, fim);
    }
    let direita = a_direita(antes, novo);
    let mut t = novo.to_owned();
    if novo.chars().count() == antes.chars().count() + 1 && novo.matches('.').count() > antes.matches('.').count() {
        let i = antes.bytes().zip(novo.bytes()).take_while(|(a, b)| a == b).count();
        if t[i..].starts_with('.') {
            t.replace_range(i..=i, ",");
        }
    }
    let sinal = if t.trim_start().starts_with('-') { "-" } else { "" };
    let (int, dec) = t.split_once(',').map_or((t.as_str(), None), |(a, b)| (a, Some(b)));
    let algarismos = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (mut int, dec) = (algarismos(int), dec.map(algarismos));
    int = int.trim_start_matches('0').to_owned();
    if int.is_empty() && (dec.is_some() || t.contains('0')) {
        int.push('0');
    }
    let mut r = String::from(sinal);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            r.push('.');
        }
        r.push(c);
    }
    if let Some(d) = dec {
        r.push(',');
        r.extend(d.chars().take(casas));
    }
    let pos = cursor(&r, direita);
    (r, pos)
}

/// Ao sair do campo: "150" → "150,00". O que não é valor fica como está (o erro aparece ao salvar).
fn completar(t: &str) -> String {
    let t = limpo(t);
    match Centavos::ler(&t) {
        Some(c) if c.0 < 0 => format!("-{}", c.abs().numero()),
        Some(c) => c.numero(),
        None => t,
    }
}

/// "22122026" → "22/12/2026"; "1/2" → "01/02/"; só o mês (`mes`): "062027" → "06/2027". Apagando, ou com data colada
/// de outro formato, não mexe.
fn data(antes: &str, novo: &str, mes: bool) -> (String, usize) {
    let direita = a_direita(antes, novo);
    if novo.len() <= antes.len() || !novo.bytes().all(|c| c.is_ascii_digit() || c == b'/') {
        // ao apagar, o cursor fica onde a pessoa apagou
        let pos = cursor(novo, direita);
        return (novo.to_owned(), pos);
    }
    let mut partes = vec![String::new(); if mes { 2 } else { 3 }];
    let ano = partes.len() - 1;
    let mut i = 0;
    for c in novo.chars() {
        let cheia = partes[i].len() == if i == ano { 4 } else { 2 };
        if c == '/' {
            if i < ano && !partes[i].is_empty() {
                if partes[i].len() == 1 {
                    partes[i].insert(0, '0');
                }
                i += 1;
            }
            continue;
        }
        if cheia {
            if i == ano {
                break;
            }
            i += 1;
        }
        partes[i].push(c);
    }
    let mut r = String::new();
    for (k, p) in partes.iter().enumerate() {
        r.push_str(p);
        if k == ano || p.len() < 2 {
            break;
        }
        r.push('/');
    }
    let pos = cursor(&r, direita);
    (r, pos)
}

fn dia_um(ano: i32, mes: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(ano, u32::try_from(mes).ok()?, 1)
}

fn num(n: impl TryInto<i32>) -> i32 {
    n.try_into().unwrap_or(0)
}

pub fn ligar(ui: &Principal) {
    let digitado = |(texto, pos): (String, usize)| Digitado { texto: texto.into(), pos: num(pos) };
    let m = ui.global::<Mascara>();
    m.on_valor(move |antes, novo, casas| digitado(valor(&antes, &novo, usize::try_from(casas).unwrap_or(2))));
    m.on_com(|moeda, t| com(&moeda, &t).into());
    m.on_limpo(|t| limpo(&t).into());
    m.on_data(move |antes, novo, mes| digitado(data(&antes, &novo, mes)));
    m.on_completar(|t| completar(&t).into());
    m.on_inicio(|a, m| dia_um(a, m).map_or(0, |d| num(d.weekday().num_days_from_sunday())));
    m.on_quantos(|a, m| dia_um(a, m).map_or(30, |d| num(d.num_days_in_month())));
    m.on_parte(|t, i| {
        let d = ler_data(&t).unwrap_or_else(|| Local::now().date_naive());
        match i {
            0 => num(d.day()),
            1 => num(d.month()),
            _ => d.year(),
        }
    });
    m.on_texto(|d, m, a| format!("{d:02}/{m:02}/{a:04}").into());
    let fraca = ui.as_weak();
    m.on_proximo(move || teclar(&fraca, Key::Tab));
    let fraca = ui.as_weak();
    m.on_anterior(move || teclar(&fraca, Key::Backtab));
}

/// Aperta uma tecla depois deste evento: o Slint não aceita outra no meio de uma. Não com Timer: com o computador
/// ocupado, as teclas seguintes chegariam antes dele e cairiam no campo anterior.
fn teclar(ui: &slint::Weak<Principal>, tecla: Key) {
    let _ = ui.upgrade_in_event_loop(move |ui| {
        ui.window().dispatch_event(WindowEvent::KeyPressed { text: tecla.into() });
        ui.window().dispatch_event(WindowEvent::KeyReleased { text: tecla.into() });
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Digita uma tecla de cada vez no fim do campo.
    fn digitar(f: impl Fn(&str, &str) -> (String, usize), teclas: &str) -> String {
        teclas.chars().fold(String::new(), |t, c| {
            let (r, pos) = f(&t, &format!("{t}{c}"));
            assert_eq!(pos, r.len(), "cursor no fim: {r}");
            r
        })
    }

    #[test]
    fn valor_enquanto_digita() {
        assert_eq!(digitar(|a, n| valor(a, n, 2), "150"), "150");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "1500"), "1.500");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "1111111"), "1.111.111");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "1500,505"), "1.500,50");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "1500.5"), "1.500,5", "ponto do teclado numérico");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "0,5"), "0,5");
        assert_eq!(digitar(|a, n| valor(a, n, 2), "-20a"), "-20");
        assert_eq!(valor("", "1500.50", 2).0, "1.500,50", "colado");
        assert_eq!(valor("", "R$ 80", 2).0, "80,00", "colado");
        assert_eq!(valor("1.234,00", "1500.50", 2).0, "1.500,50", "colado por cima de outro valor");
        assert_eq!(valor("1.500", "1.50", 2), ("150".into(), 3), "apagar no fim");
        assert_eq!(valor("1.500", "1500", 2), ("1.500".into(), 1), "apagar o ponto anda o cursor");
        assert_eq!(valor("1.500", "12.500", 2), ("12.500".into(), 2), "no meio");
        // com o R$ na frente
        assert_eq!(valor("5", "R$ 52", 2), ("52".into(), 2));
        assert_eq!(valor("5", "R$ ", 2), (String::new(), 0), "apagar tudo apaga o R$");
        assert_eq!(valor("1.500", "R$1.500", 2).0, "1.500", "apagar o espaço não muda o valor");
        assert_eq!(valor("5,67", "R$ 5,677", 4).0, "5,677", "a cotação tem 4 casas");
        assert_eq!((com("R$", "1.500,00"), com("US$", "")), ("R$ 1.500,00".into(), String::new()));
        assert_eq!(completar("R$ 150"), "150,00");
        assert_eq!(valor("5", "", 2), (String::new(), 0));
        assert_eq!(valor("150,00", "2", 2), ("2".into(), 1), "por cima do valor selecionado");
        assert_eq!(valor("150,00", "0", 2), ("0".into(), 1), "por cima do valor selecionado");
        assert_eq!(valor("1.500", "1.70", 2), ("170".into(), 2), "por cima de um pedaço");
        assert_eq!(
            (completar("150"), completar("-2,5"), completar("x")),
            ("150,00".into(), "-2,50".into(), "x".into())
        );
    }

    #[test]
    fn data_enquanto_digita() {
        let data = |a: &str, n: &str| super::data(a, n, false);
        let mes = |a: &str, n: &str| super::data(a, n, true);
        assert_eq!(digitar(mes, "062027"), "06/2027");
        assert_eq!(digitar(mes, "6/27"), "06/27");
        assert_eq!(mes("06/", "06").0, "06", "apagar a barra");
        assert_eq!(data("22/12", "é22/12").0, "é22/12", "letra com acento não trava");
        assert_eq!(digitar(data, "22122026"), "22/12/2026");
        assert_eq!(digitar(data, "1/2/2026"), "01/02/2026");
        assert_eq!(digitar(data, "22/12/2026"), "22/12/2026");
        assert_eq!(digitar(data, "221220269"), "22/12/2026");
        assert_eq!(data("22/", "22").0, "22", "apagar a barra");
        assert_eq!(data("22/12/2026", "0"), ("0".into(), 1), "por cima da data selecionada");
        assert_eq!(data("", "2026-12-22").0, "2026-12-22", "colada");
    }
}
