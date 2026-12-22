// Relatório anual (a tela "Relatório anual" do original): cartões, gráfico, mês a mês, categorias × meses
// (página deitada, para caber os 12 meses sem cortar), fontes e lojas.
#import "estilo.typ": *
#let d = json("dados.json")
#show: estilo
#set document(title: d.capa.titulo)

#capa(d.capa)
#v(8mm)
#cards(d.cards)

== Entradas × saídas mês a mês
#align(center, image("colunas.svg", height: 52mm))
#legenda((("#257de0", "Entradas"), ("#f47230", "Saídas"), ("#0d4159", "Acumulado no ano")))

== Mês a mês
#tabela(("Mês", "Entradas", "Saídas", "Resultado", "Acumulado"), d.meses, num: (1, 2, 3, 4), vazio: "Nada neste ano.")

#page(flipped: true)[
  == Saídas por categoria, mês a mês (R\$)
  // sem "R$" em cada célula: 14 colunas cabem na folha deitada
  #tabela(("Categoria", ..d.cab_meses, "Total"), d.categorias.map(l => l.map(v => v.replace("R$\u{a0}", ""))),
    num: range(1, 14), colunas: (1fr,) + (auto,) * 13, tam: 7.5pt, vazio: "Nada neste ano.")
]

== Entradas por fonte
#tabela(("Fonte", "Previsto", "Recebido"), d.fontes, num: (1, 2), vazio: "Nada neste ano.")

== Lojas onde mais gastei
#tabela(("Estabelecimento", "Compras", "Total"), d.lojas, num: (1, 2), vazio: "Nada neste ano.")
