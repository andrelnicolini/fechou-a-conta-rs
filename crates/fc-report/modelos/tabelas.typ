// Imposto de renda e "Meus dados": cartões e as tabelas, uma embaixo da outra.
#import "estilo.typ": *
#let d = json("dados.json")
#show: estilo
#set document(title: d.capa.titulo)

#capa(d.capa)
#v(8mm)
#if d.cards.len() > 0 { cards(d.cards); v(2mm) }
#text(9pt, fill: cinza)[#d.nota]

#for s in d.secoes [
  == #s.titulo
  #tabela(s.cab, s.linhas, num: s.num, vazio: s.vazio,
    colunas: range(s.cab.len()).map(i => if i == s.larga { 1fr } else { auto }))
]
