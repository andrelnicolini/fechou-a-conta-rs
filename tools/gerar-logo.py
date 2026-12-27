"""Gera icone.png (app e PDFs) e icone.ico (Windows) a partir de app/ui/imagens/icone.svg, usando o Edge sem janela.

Uso: python tools/gerar-logo.py
"""

import base64
import pathlib
import re
import struct
import subprocess
import tempfile

RAIZ = pathlib.Path(__file__).resolve().parent.parent
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
TAMANHOS = [16, 24, 32, 48, 64, 128, 256, 512]

svg = base64.b64encode((RAIZ / "app/ui/imagens/icone.svg").read_bytes()).decode()
pagina = f"""<body><script>
const i = new Image(); i.onload = () => {{ for (const n of {TAMANHOS}) {{
  const c = document.createElement('canvas'); c.width = c.height = n;
  c.getContext('2d').drawImage(i, 0, 0, n, n);
  const p = document.createElement('p'); p.textContent = n + '=' + c.toDataURL('image/png').split(',')[1]; document.body.append(p);
}} }}; i.src = 'data:image/svg+xml;base64,{svg}';
</script></body>"""

with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as pasta:
    arq = pathlib.Path(pasta, "logo.html")
    arq.write_text(pagina, encoding="utf-8")
    saida = subprocess.run(
        [EDGE, "--headless", "--disable-gpu", f"--user-data-dir={pasta}/perfil", "--virtual-time-budget=5000", "--dump-dom", arq.as_uri()],
        capture_output=True, text=True, timeout=60, check=True,
    ).stdout
png = {int(n): base64.b64decode(b) for n, b in re.findall(r"<p>(\d+)=([^<]+)</p>", saida)}
assert sorted(png) == TAMANHOS, f"faltou tamanho: {sorted(png)}"

for destino in ["app/ui/imagens/icone.png", "crates/fc-report/modelos/icone.png"]:
    (RAIZ / destino).write_bytes(png[512])

lados = TAMANHOS[:-1]
cabecalho, posicao = struct.pack("<HHH", 0, 1, len(lados)), 6 + 16 * len(lados)
for n in lados:
    cabecalho += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(png[n]), posicao)
    posicao += len(png[n])
(RAIZ / "app/wix/icone.ico").write_bytes(cabecalho + b"".join(png[n] for n in lados))
print("ok")
