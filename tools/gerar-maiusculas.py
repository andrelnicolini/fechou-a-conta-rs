"""A opção "Tudo em maiúsculas": cópia de cada letra de app/fonts/ em que a minúscula mostra o desenho da maiúscula. Assim a tela inteira muda sem tocar nos textos: o que foi digitado continua guardado como estava.
Uso, na raiz do projeto (precisa de `pip install fonttools`): python tools/gerar-maiusculas.py [letra…]"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

ORIGEM, DESTINO = Path("app/fonts"), Path("app/fonts/maiusculas")
DESTINO.mkdir(exist_ok=True)

# a posição é o número no nome da cópia, o mesmo de `FONTES` em app/src/tema.rs: letra nova entra no fim
LETRAS = """cinzel comfortaa cormorant-garamond dm-sans eb-garamond figtree inter josefin-sans jost lexend lora manrope
montserrat nunito-sans outfit playfair-display plus-jakarta-sans quicksand raleway red-hat-display rubik sora urbanist
work-sans suse""".split()

for letra in sys.argv[1:] or LETRAS:
    arq = ORIGEM / f"{letra}.ttf"
    f = TTFont(arq)
    for t in f["cmap"].tables:
        if t.isUnicode():
            for cp in list(t.cmap):
                m = chr(cp).upper()
                if len(m) == 1 and ord(m) in t.cmap:
                    t.cmap[cp] = t.cmap[ord(m)]
    # nome só numerado (o de `FONTES`): a licença OFL não deixa a cópia usar o nome da original
    nome = f"Caixa Alta {LETRAS.index(letra) + 1:02}"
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
