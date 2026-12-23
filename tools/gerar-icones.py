"""Gera app/src/icones_dados.rs com os ícones de traço do app antigo (Lucide, licença ISC) e o mapa emoji → ícone.

Lê o <svg id="icones"> e o ICONES de reference/index.html. Cada ícone vira dois textos de caminho SVG: o traço
(tudo) e o fundo (formas fechadas, pintadas a 22% da cor de destaque, como o duotone do antigo).
Rodar de novo quando o original mudar:  python tools/gerar-icones.py
"""
import json
import re
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
html = (RAIZ / "reference/index.html").read_text(encoding="utf-8")
ICONES = json.loads(re.search(r"const ICONES = (\{.*?\});", html).group(1))
svg = re.search(r'<svg id="icones".*?</svg>', html, re.S).group(0)
SIMBOLOS = dict(re.findall(r'<symbol id="i-([a-z0-9-]+)" viewBox="0 0 24 24">(.*?)</symbol>', svg))

# Ícones a mais, desenhados no mesmo estilo (traço 2, 24×24), para emojis frequentes que o antigo deixava como emoji
EXTRAS = {
    "key": '<circle cx="7.5" cy="15.5" r="5.5"/><path d="m21 2-9.6 9.6"/><path d="m15.5 7.5 3 3L22 7l-3-3"/>',
    "star": '<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2"/>',
    "image": '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.09-3.09a2 2 0 0 0-2.82 0L6 21"/>',
    "clock": '<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>',
    "circle-help": '<circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>',
    "monitor": '<rect x="2" y="3" width="20" height="14" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/>',
    "type": '<polyline points="4 7 4 4 20 4 20 7"/><line x1="9" x2="15" y1="20" y2="20"/><line x1="12" x2="12" y1="4" y2="20"/>',
    "glasses": '<circle cx="6" cy="15" r="4"/><circle cx="18" cy="15" r="4"/><path d="M14 15a2 2 0 0 0-4 0"/><path d="M2.5 13 5 7c.7-1.3 1.4-2 3-2"/><path d="M21.5 13 19 7c-.7-1.3-1.5-2-3-2"/>',
    "calculator": '<rect x="4" y="2" width="16" height="20" rx="2"/><line x1="8" x2="16" y1="6" y2="6"/><path d="M16 14v4"/><path d="M8 10h.01"/><path d="M12 10h.01"/><path d="M16 10h.01"/><path d="M8 14h.01"/><path d="M12 14h.01"/><path d="M8 18h.01"/><path d="M12 18h.01"/>',
    "columns": '<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M12 3v18"/>',
    "award": '<circle cx="12" cy="8" r="6"/><path d="M15.48 12.89 17 22l-5-3-5 3 1.52-9.11"/>',
    "scale": '<path d="m16 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="m2 16 3-8 3 8c-.87.65-1.92 1-3 1s-2.13-.35-3-1Z"/><path d="M7 21h10"/><path d="M12 3v18"/><path d="M3 7h2c2 0 5-1 7-2 2 1 5 2 7 2h2"/>',
    "info": '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
}
SIMBOLOS.update(EXTRAS)
MAPA = dict(ICONES)
MAPA.update({"🔑": "key", "⭐": "star", "🖼": "image", "🕘": "clock", "❓": "circle-help", "💻": "monitor",
             "ℹ": "info", "📒": "notebook-pen", "🗂": "folder", "♻": "refresh-cw", "⬆": "upload", "👀": "eye",
             "🔤": "type", "👓": "glasses", "🕶": "glasses", "♿": "glasses", "🧮": "calculator", "✍": "pencil",
             "👤": "user", "🧱": "columns", "🏆": "award", "⚖": "scale", "🧠": "lightbulb", "✨": "star"})
# bolinhas coloridas (PONTOS do antigo)
PONTOS = {"🔴": "#dc2626", "🟠": "#d97706", "🟡": "#eab308", "🟢": "#16a34a"}


def n(x):
    return f"{float(x):g}"


def caminho(tag, a):
    """(d, fechado) de um elemento SVG."""
    g = lambda k, p=0: float(a.get(k, p))
    if tag == "path":
        # juntando vários caminhos num só, o "m" do começo deixaria de ser a partir do 0,0: vira "M" (e os pares
        # seguintes, que com "m" eram linhas relativas, ganham o "l")
        m = re.match(r"m\s*(-?[\d.]+)[\s,]*(-?(?:\d+\.?\d*|\.\d+))\s*(.*)$", a["d"], re.S)
        if not m:
            return a["d"], False
        x, y, resto = m.groups()
        return f"M{x} {y}" + ("l" if re.match(r"[-\d.]", resto) else "") + resto, False
    if tag == "line":
        return f"M{n(g('x1'))} {n(g('y1'))}L{n(g('x2'))} {n(g('y2'))}", False
    if tag in ("polyline", "polygon"):
        p = a["points"].split()
        pares = [f"{p[i]} {p[i + 1]}" for i in range(0, len(p) - 1, 2)] if "," not in a["points"] else [q.replace(",", " ") for q in p]
        d = "M" + "L".join(pares)
        return (d + "Z", True) if tag == "polygon" else (d, False)
    if tag in ("circle", "ellipse"):
        cx, cy = g("cx"), g("cy")
        rx = g("r") if tag == "circle" else g("rx")
        ry = g("r") if tag == "circle" else g("ry")
        return (f"M{n(cx - rx)} {n(cy)}A{n(rx)} {n(ry)} 0 1 0 {n(cx + rx)} {n(cy)}"
                f"A{n(rx)} {n(ry)} 0 1 0 {n(cx - rx)} {n(cy)}Z"), a.get("fill") != "currentColor"
    if tag == "rect":
        x, y, w, h = g("x"), g("y"), g("width"), g("height")
        rx = g("rx", a.get("ry", 0))
        ry = g("ry", rx)
        if rx == 0:
            return f"M{n(x)} {n(y)}h{n(w)}v{n(h)}h{n(-w)}Z", True
        return (f"M{n(x + rx)} {n(y)}H{n(x + w - rx)}A{n(rx)} {n(ry)} 0 0 1 {n(x + w)} {n(y + ry)}V{n(y + h - ry)}"
                f"A{n(rx)} {n(ry)} 0 0 1 {n(x + w - rx)} {n(y + h)}H{n(x + rx)}A{n(rx)} {n(ry)} 0 0 1 {n(x)} {n(y + h - ry)}"
                f"V{n(y + ry)}A{n(rx)} {n(ry)} 0 0 1 {n(x + rx)} {n(y)}Z"), True
    raise ValueError(tag)


def icone(corpo):
    traco, fundo = [], []
    for tag, attrs in re.findall(r"<([a-z]+)\s([^>]*?)/?>", corpo):
        a = dict(re.findall(r'([a-z0-9-]+)="([^"]*)"', attrs))
        d, fechado = caminho(tag, a)
        traco.append(d)
        if fechado:
            fundo.append(d)
    return " ".join(traco), " ".join(fundo)


usados = sorted(set(MAPA.values()))
dados = {k: icone(SIMBOLOS[k]) for k in usados}

rs = ["//! GERADO por tools/gerar-icones.py — não editar à mão.",
      "//! Ícones de traço do app antigo (Lucide, licença ISC: <https://lucide.dev/license>): emoji → ícone, e o",
      "//! caminho SVG (24×24) do traço e do fundo (formas fechadas) de cada ícone. A lógica fica em `src/icones.rs`.",
      "",
      "/// (emoji sem U+FE0F, nome do ícone)",
      "pub const MAPA: &[(&str, &str)] = &["]
rs += [f'    ("{e}", "{k}"),' for e, k in sorted(MAPA.items())]
rs += ["];", "", "/// (emoji, cor da bolinha)", "pub const PONTOS: &[(&str, &str)] = &["]
rs += [f'    ("{e}", "{c}"),' for e, c in PONTOS.items()]
rs += ["];", "", "/// (nome, traço, fundo)", "pub const CAMINHOS: &[(&str, &str, &str)] = &["]
rs += [f'    ("{k}", "{t}", "{f}"),' for k, (t, f) in dados.items()]
rs += ["];", ""]
(RAIZ / "app/src/icones_dados.rs").write_text("\n".join(rs), encoding="utf-8", newline="\n")
print(len(MAPA), "emojis,", len(dados), "ícones")
