// Resumo do ano para o imposto de renda (a tela impressa): cartões e as tabelas, uma embaixo da outra.
#import "estilo.typ": *
#let d = json("dados.json")
#show: estilo
#set document(title: d.capa.titulo)

#capa(d.capa)
#v(8mm)
#cards(d.cards)
#v(2mm)
#text(9pt, fill: cinza)[Só organiza os números lançados no app: não calcula imposto nem diz o que pode ser descontado.]

#for s in d.secoes [
  == #s.titulo
  #tabela(s.cab, s.linhas, num: s.num, vazio: s.vazio,
    colunas: range(s.cab.len()).map(i => if i == s.larga { 1fr } else { auto }))
]
