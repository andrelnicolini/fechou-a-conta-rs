"""Fontes da opção "Tudo em maiúsculas": cópias das 24 de app/fonts/ em que cada letra minúscula mostra o desenho da
maiúscula. Assim a tela inteira muda sem tocar nos textos: o que foi digitado continua guardado como estava.
Uso, na raiz do projeto (precisa de `pip install fonttools`): python tools/gerar-maiusculas.py"""

from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

ORIGEM, DESTINO = Path("app/fonts"), Path("app/fonts/maiusculas")
DESTINO.mkdir(exist_ok=True)

for i, arq in enumerate(sorted(ORIGEM.glob("*.ttf")), 1):
    f = TTFont(arq)
    for t in f["cmap"].tables:
        if t.isUnicode():
            for cp in list(t.cmap):
                m = chr(cp).upper()
                if len(m) == 1 and ord(m) in t.cmap:
                    t.cmap[cp] = t.cmap[ord(m)]
    # nome só numerado (o de FONTES em app/src/tema.rs): a licença OFL não deixa a cópia usar o nome da original
    nome = f"Caixa Alta {i:02}"
    for n in f["name"].names:
        if n.nameID in (1, 3, 4, 16):
            n.string = nome
        elif n.nameID == 6:
            n.string = nome.replace(" ", "")
    # as minúsculas ficaram sem uso: saem, e o arquivo cai quase pela metade
    op = subset.Options(layout_features=["*"], name_IDs=["*"], name_languages=["*"], notdef_outline=True)
    s = subset.Subsetter(op)
    s.populate(unicodes=f.getBestCmap().keys())
    s.subset(f)
    f.save(DESTINO / arq.name)
    print(f"{arq.name}: {arq.stat().st_size} -> {(DESTINO / arq.name).stat().st_size}")
