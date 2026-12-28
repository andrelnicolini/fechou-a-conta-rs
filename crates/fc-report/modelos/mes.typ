// Relatório do mês (htmlRelatorioPdf do original): capa, seções e lançamentos, cada parte numa página.
#import "estilo.typ": *
#let d = json("dados.json")
#show: estilo
#set document(title: d.capa.titulo)

#capa(d.capa)
#v(8mm)
#cards(d.cards)
#if d.graf [
  == Entradas × saídas — últimos 6 meses
  #image("colunas.svg", width: 100%)
  #legenda((("#257de0", "Entradas"), ("#f47230", "Saídas")))
]

#if (d.cats, d.fontes, d.lojas, d.bancos).any(x => x != none) {
  pagebreak()
  if d.cats != none [
    == Saídas por categoria
    #if d.cats.len() > 0 { image("barras.svg", width: 100%) }
    #tabela(("Categoria", "Previsto", "Pago", "% das saídas"), d.cats, num: (1, 2, 3))
  ]
  if d.fontes != none [
    == Entradas por fonte
    #tabela(("Fonte", "Previsto", "Recebido"), d.fontes, num: (1, 2))
  ]
  if d.lojas != none [
    == Onde gastei
    #tabela(("Estabelecimento", "Compras", "Total"), d.lojas, num: (1, 2))
  ]
  if d.bancos != none [
    == Saldos dos bancos
    #tabela(("Banco", "Saldo calculado"), d.bancos.map(b => (grid(columns: 2, gutter: 2mm, align: horizon, box(width: 5mm, height: 5mm, radius: 1.2mm,
      fill: rgb(b.cor), align(center + horizon, if b.svg != "" { image(bytes(b.svg), format: "svg", width: 3.2mm) } else {
        text(8pt, weight: "bold", fill: rgb(b.tinta), b.letra) })), b.nome), b.saldo)), num: (1,))
  ]
}

#if d.lanc != none {
  pagebreak()
  [== Todos os lançamentos do mês]
  tabela(("Data", "Tipo", "Descrição", "Categoria / fonte", "Banco", "Valor", "Situação"), d.lanc, num: (5,),
    colunas: (auto, auto, 2fr, 1fr, auto, auto, auto), tam: 8.5pt)
}
