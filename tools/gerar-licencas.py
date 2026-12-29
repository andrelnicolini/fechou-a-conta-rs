"""Gera app/licencas.txt: os avisos de licença de tudo o que vai dentro do programa (bibliotecas, letra e ícones).

Uso, na raiz do projeto e sem internet: `python tools/gerar-licencas.py`. Rode de novo ao mudar uma dependência.
"""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
ALVO = "x86_64-pc-windows-msvc"
APP = "fechou-a-conta"
NOME = re.compile(r"(?i)^(licen[cs]e|copying|copyright|notice|unlicense)")
SLINT = "LicenseRef-Slint-Royalty-free-2.0"
FONTE = "https://crates.io/crates/"

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

ISC = """Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby
granted, provided that the above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE."""


def cargo(*args):
    return subprocess.run(["cargo", *args, "--offline"], cwd=RAIZ, check=True, capture_output=True, encoding="utf-8").stdout


def ler(p):
    return "\n".join(x.rstrip() for x in p.read_text(encoding="utf-8", errors="replace").strip().splitlines())


def arquivos(pasta, licenca):
    """Os avisos que valem para o pacote. Com escolha ("MIT OR Apache-2.0"), fica a MIT."""
    todos = sorted(p for p in pasta.iterdir() if p.is_file() and NOME.match(p.name))
    avisos = [p for p in todos if re.match(r"(?i)notice|copyright", p.name)]
    mit = [p for p in todos if re.search(r"(?i)mit", p.name)]
    if mit and " AND " not in licenca:
        return mit[:1] + avisos
    return todos


def principal():
    arvore = cargo("tree", "-e", "normal", "--prefix", "none", "-p", APP, "--target", ALVO, "-f", "{p}")
    usados = {tuple(l.split()[:2]) for l in arvore.splitlines() if l.strip()}
    meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", ALVO))
    # o SQLCipher e o OpenSSL entram pelo código que o rusqlite compila: são dependências de montagem
    nativos = {"openssl-src": "openssl/LICENSE.txt", "sqlcipher-src": "sqlcipher/LICENSE*"}
    pacotes = sorted(
        (p for p in meta["packages"] if p["source"] and ((p["name"], "v" + p["version"]) in usados or p["name"] in nativos)),
        key=lambda p: (p["name"], p["version"]),
    )
    textos = defaultdict(list)
    padrao = {}  # licença → texto oficial, tirado de um pacote que traz o arquivo
    faltam, lista = [], []
    for p in pacotes:
        nome, pasta = f"{p['name']} {p['version']}", Path(p["manifest_path"]).parent
        lic = p["license"] or "ver o texto"
        slint = pasta / "LICENSES" / f"{SLINT}.md"
        achados = [slint] if SLINT in lic and slint.exists() else arquivos(pasta, lic)
        if p["name"] in nativos:
            achados += sorted(pasta.glob(nativos[p["name"]]))
        lista.append(f"{nome} — {SLINT if SLINT in lic else lic} — {p['repository'] or FONTE + p['name']}")
        for a in achados:
            t = ler(a)
            textos[t].append(nome)
            if len(achados) == 1:
                padrao.setdefault(lic, t)
        if not achados:
            faltam.append((nome, lic, p["authors"]))
    # quem não traz o arquivo da licença: a MIT com os autores do pacote, ou o texto oficial
    apache = next(t for t in textos if "Apache License" in t and "APPENDIX" in t)
    for nome, lic, autores in faltam:
        if "MIT" in lic:
            textos[f"Copyright (c) {', '.join(autores) or 'the ' + nome.split()[0] + ' authors'}\n\n{MIT}"].append(nome)
        elif "Apache-2.0" in lic:
            textos[apache].append(nome)
        elif lic in padrao:
            textos[padrao[lic]].append(nome)
        elif "0BSD" not in lic:  # a 0BSD não pede aviso
            sys.exit(f"sem texto de licença: {nome} ({lic})")
    for arq in sorted((RAIZ / "app/fonts").glob("*-LICENSE.txt")):
        textos[ler(arq)].append(arq.name.removesuffix("-LICENSE.txt").replace("-", " ").title() + " (letra)")
    letras = sorted(a.name.removesuffix("-LICENSE.txt").replace("-", " ").title() for a in (RAIZ / "app/fonts").glob("*-LICENSE.txt"))
    lucide = "ISC License\n\nCopyright (c) 2026 Lucide Icons and Contributors\n\n" + ISC
    feather = "The MIT License (MIT) (for the icons derived from the Feather project)\n\nCopyright (c) 2013-present Cole Bemis"
    textos[f"{lucide}\n\n{feather}\n\n{MIT}"].append("Lucide (os ícones)")
    barra = "=" * 100
    partes = [
        "FECHOU A CONTA! — LICENÇAS DOS COMPONENTES DE TERCEIROS",
        "O app é de André Luiz Nicolini (todos os direitos reservados) e usa os componentes abaixo, cada um com a sua\n"
        "própria licença. O código-fonte de cada biblioteca está no endereço ao lado do nome e em https://crates.io.",
        "\n".join([f"Letras ({', '.join(letras)}) — OFL-1.1 — https://fonts.google.com", "Lucide — ISC — https://lucide.dev", *lista]),
    ]
    for t, quem in sorted(textos.items(), key=lambda x: (-len(x[1]), x[1])):
        partes.append(f"{barra}\n{', '.join(sorted(set(quem)))}\n{barra}\n\n{t}")
    saida = RAIZ / "app/licencas.txt"
    saida.write_text("\n\n".join(partes) + "\n", encoding="utf-8", newline="\n")
    print(f"{len(pacotes)} bibliotecas, {len(textos)} textos, {len(faltam)} sem arquivo, {saida.stat().st_size // 1024} KB")


principal()
