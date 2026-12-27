//! Gráficos dos PDFs em SVG, desenhados como no `htmlRelatorioPdf` do original (o Typst embute o SVG).

use std::fmt::Write;

use fc_core::dinheiro::Centavos;

pub const AZUL: &str = "#257de0";
pub const LARANJA: &str = "#f47230";
/// Cor de categoria sem cor (`var(--muted)` no original).
pub const NEUTRO: &str = "#8a94a6";

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[allow(clippy::cast_precision_loss)]
fn reais(v: Centavos) -> f64 {
    v.0 as f64 / 100.0
}

/// Colunas de entradas (azul) × saídas (laranja) por mês; com `acumulado`, uma linha por cima (relatório anual). Com
/// acumulado negativo, o zero sobe e ganha uma linha, e o que falta aparece embaixo dela.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn colunas(pontos: &[(String, Centavos, Centavos)], acumulado: Option<&[Centavos]>) -> String {
    let passo = 520.0 / pontos.len().max(1) as f64;
    let larg = (passo * 0.3).min(26.0);
    let max = pontos
        .iter()
        .flat_map(|(_, e, s)| [reais(*e), reais(*s)])
        .chain(acumulado.unwrap_or(&[]).iter().map(|a| reais(*a)))
        .fold(1.0, f64::max);
    let min = acumulado.unwrap_or(&[]).iter().map(|a| reais(*a)).fold(0.0, f64::min);
    let escala = 150.0 / (max - min);
    let zero = 170.0 + min * escala;
    let h = |v: f64| v.max(0.0) * escala;
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 560 196" font-family="Caixa Alta 09" font-size="10" fill="#333">"##,
    );
    for (i, (rot, e, s)) in pontos.iter().enumerate() {
        let cx = 40.0 + i as f64 * passo;
        let (he, hs) = (h(reais(*e)), h(reais(*s)));
        let _ = write!(
            svg,
            r#"<rect x="{cx:.1}" y="{:.1}" width="{larg:.1}" height="{he:.1}" rx="4" fill="{AZUL}"/><rect x="{:.1}" y="{:.1}" width="{larg:.1}" height="{hs:.1}" rx="4" fill="{LARANJA}"/><text x="{:.1}" y="188" text-anchor="middle">{}</text>"#,
            zero - he,
            cx + larg + 4.0,
            zero - hs,
            cx + larg + 2.0,
            esc(rot)
        );
    }
    if min < 0.0 {
        let _ = write!(
            svg,
            r##"<line x1="30" y1="{zero:.1}" x2="556" y2="{zero:.1}" stroke="#8a94a6"/><text x="26" y="{:.1}" text-anchor="end">0</text>"##,
            zero + 3.0
        );
    }
    if let Some(acc) = acumulado {
        let pts: Vec<String> = acc
            .iter()
            .enumerate()
            .map(|(i, a)| format!("{:.1},{:.1}", 40.0 + i as f64 * passo + larg + 2.0, zero - reais(*a) * escala))
            .collect();
        let _ =
            write!(svg, r##"<polyline points="{}" fill="none" stroke="#0d4159" stroke-width="2"/>"##, pts.join(" "));
    }
    svg + "</svg>"
}

/// Barras horizontais (nome, valor, cor): saídas por categoria.
#[must_use]
pub fn barras(itens: &[(String, Centavos, String)]) -> String {
    let max = itens.iter().map(|(_, v, _)| reais(*v)).fold(1.0, f64::max);
    let alt = itens.len() * 26 + 4;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 600 {alt}" font-family="Caixa Alta 09" font-size="10" fill="#333">"##
    );
    for (i, (nome, v, cor)) in itens.iter().enumerate() {
        let w = (reais(*v).max(0.0) / max * 330.0).max(2.0);
        let _ = write!(
            svg,
            r#"<g transform="translate(0 {})"><text x="0" y="15">{}</text><rect x="170" y="3" width="{w:.1}" height="16" rx="4" fill="{}"/><text x="{:.1}" y="15">{}</text></g>"#,
            i * 26,
            esc(nome),
            esc(cor),
            178.0 + w,
            esc(&v.to_string())
        );
    }
    svg + "</svg>"
}

#[cfg(test)]
mod testes {
    use super::{barras, colunas};
    use fc_core::dinheiro::Centavos;

    #[test]
    fn svg_valido_e_escapado() {
        let c = colunas(&[("dez/26".into(), Centavos(100), Centavos(50))], Some(&[Centavos(50)]));
        assert!(c.starts_with("<svg") && c.ends_with("</svg>") && c.contains("polyline"));
        assert!(!c.contains("<line"), "sem negativo o zero fica embaixo");
        let n = colunas(&[("dez/26".into(), Centavos(10_000), Centavos(0))], Some(&[Centavos(-5_000)]));
        assert!(n.contains(r#"y1="120.0""#) && n.contains(",170.0\" fill=\"none\""), "{n}");
        let b = barras(&[("A & <B>".into(), Centavos(-5), "#fff".into())]);
        assert!(b.contains("A &amp; &lt;B&gt;") && b.contains(r#"width="2.0""#));
    }
}
