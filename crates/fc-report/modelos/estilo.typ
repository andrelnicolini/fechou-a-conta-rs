// Estilo comum dos PDFs (cores e medidas do #relPdf do original).
#let azul = rgb("#0d4159")
#let cinza = rgb("#555555")
#let vermelho = rgb("#c62828")

#let estilo(doc) = {
  set document(author: "Fechou a Conta!")
  set page(paper: "a4", margin: (x: 14mm, top: 14mm, bottom: 16mm),
    footer: context align(right, text(8pt, fill: cinza)[Fechou a Conta! · página #counter(page).display()]))
  set text(font: ("Caixa Alta 09", "Segoe UI Emoji", "Segoe UI Symbol"), size: 10.5pt, lang: "pt", fill: rgb("#111111"))
  set par(leading: 0.55em)
  show heading.where(level: 2): it => block(above: 7mm, below: 3mm, width: 100%, stroke: (bottom: 2pt + azul),
    inset: (bottom: 2mm), sticky: true, text(13pt, fill: azul, weight: "bold", it.body))
  doc
}

#let capa(c) = {
  grid(columns: 2, gutter: 8pt, align: horizon, image("icone.png", width: 11mm),
    text(14pt, weight: 800, fill: azul)[Fechou a Conta!])
  v(12mm)
  text(26pt, weight: "bold", fill: azul, c.titulo)
  v(2mm)
  if c.nome != "" { par(c.nome) }
  if c.perfil != "" { par(c.perfil) }
  text(fill: cinza, c.gerado)
}

// Cartões: [título, valor, detalhe, negativo]
#let cards(cs) = grid(columns: (1fr,) * cs.len(), gutter: 4mm, ..cs.map(((t, v, det, neg)) => block(width: 100%,
  stroke: 0.75pt + rgb("#ccccdd"), radius: 3mm, inset: 3mm, stack(spacing: 2mm,
    text(9pt, fill: cinza, t),
    text(15pt, weight: "bold", fill: if neg { vermelho } else { black }, v),
    text(8.5pt, fill: cinza, det)))))

#let legenda(itens) = text(9pt, itens.map(((cor, nome)) => box(width: 8pt, height: 8pt, radius: 2pt, fill: rgb(cor)) + h(4pt) + nome).join(h(12pt)))

// Tabela com cabeçalho repetido em cada página, linhas zebradas e colunas `num` à direita (negativos em vermelho).
#let tabela(cab, linhas, num: (), colunas: none, tam: 9.5pt, vazio: "Nada neste mês.") = {
  set text(size: tam)
  let n = cab.len()
  let cols = if colunas == none { (1fr,) + (auto,) * (n - 1) } else { colunas }
  let celulas = if linhas.len() == 0 { (table.cell(colspan: n, vazio),) } else {
    linhas.map(l => l.enumerate().map(((i, v)) =>
      if i in num and v.starts-with("-") { text(fill: vermelho, v) } else { v })).flatten()
  }
  table(columns: cols, inset: (x: 2mm, y: 1.6mm),
    fill: (x, y) => if y == 0 { rgb("#eef2f6") } else if calc.even(y) { rgb("#f8fafc") },
    stroke: (x, y) => if y > 0 { (bottom: 0.75pt + rgb("#e3e6ea")) },
    align: (x, y) => horizon + if x in num { right } else { left },
    table.header(..cab.map(c => text(weight: "bold", fill: rgb("#333333"), c))),
    ..celulas)
}
