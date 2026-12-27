// Fechamento do mês: os 6 passos da tela, com o que falta em cada um.
#import "estilo.typ": *
#let d = json("dados.json")
#show: estilo
#set document(title: d.capa.titulo)

#capa(d.capa)
#v(8mm)
#text(13pt, weight: "bold", d.resumo)
#v(4mm)
#for (i, p) in d.passos.enumerate() {
  block(width: 100%, inset: (y: 3mm), stroke: (bottom: 0.75pt + rgb("#e3e6ea")), breakable: false,
    grid(columns: (9mm, 1fr), gutter: 3mm, align: (center + horizon, left),
      circle(radius: 3.5mm, fill: if p.ok { rgb("#2e7d32") } else { rgb("#eef2f6") },
        align(center + horizon, text(10pt, weight: "bold", fill: if p.ok { white } else { azul }, if p.ok { text(font: ("Segoe UI Symbol", "Caixa Alta 09"), "✔") } else { str(i + 1) }))),
      stack(spacing: 1.5mm, text(weight: "bold", p.titulo), text(fill: cinza, p.detalhe))))
}
