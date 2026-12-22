# Gera os esqueletos das 23 telas (ui/telas/*.slint, src/telas/*.rs, src/telas/mod.rs) a partir de app/src/registro.rs.
import re, sys, pathlib
raiz = pathlib.Path(sys.argv[1])
reg = (raiz / "src/registro.rs").read_text(encoding="utf-8")
telas = re.findall(r'^    t\("(\w+)", "([^"]+)", "([^"]+)", "([^"]+)"\),$', reg, re.M)
assert len(telas) == 23, len(telas)
camel = lambda s: s[0].upper() + s[1:]
(raiz / "ui/telas").mkdir(exist_ok=True)
(raiz / "src/telas").mkdir(exist_ok=True)
for id_, tit, ico, passo in telas:
    p = raiz / f"ui/telas/{id_}.slint"
    if not p.exists():
        p.write_text(f'// Tela "{tit}": vazia até o passo {passo}, que preenche este arquivo.\nimport {{ TelaVazia }} from "../comum.slint";\n\nexport component Tela{camel(id_)} inherits TelaVazia {{\n    icone: "{ico}";\n    titulo: "{tit}";\n    passo: "{passo}";\n}}\n', encoding="utf-8", newline="\n")
    p = raiz / f"src/telas/{id_}.rs"
    if not p.exists():
        p.write_text(f'//! Tela "{tit}": callbacks e modelos da tela. Vazia até o passo {passo}.\n\nuse crate::Principal;\nuse crate::estado::Estado;\n\npub fn ligar(_ui: &Principal, _estado: &Estado) {{}}\n', encoding="utf-8", newline="\n")
mods = "".join(f"pub mod {i};\n" for i, *_ in telas)
chamadas = "".join(f"    {i}::ligar(ui, estado);\n" for i, *_ in telas)
(raiz / "src/telas/mod.rs").write_text(f"//! Uma pasta por tela: cada passo 13 mexe só no seu `src/telas/<tela>.rs` e `ui/telas/<tela>.slint`.\n\nuse crate::Principal;\nuse crate::estado::Estado;\n\n{mods}\n/// Chamado uma vez pelo `main.rs`, depois de montar a janela.\npub fn ligar_todas(ui: &Principal, estado: &Estado) {{\n{chamadas}}}\n", encoding="utf-8", newline="\n")
imports = "".join(f'import {{ Tela{camel(i)} }} from "telas/{i}.slint";\n' for i, *_ in telas)
ifs = "".join(f'                    if root.tela == "{i}": Tela{camel(i)} {{ vis: root.vis; }}\n' for i, *_ in telas)
(raiz / "ui/telas.slint").write_text(f"// Gerado a partir de src/registro.rs: importa as 23 telas e mostra a tela atual.\n{imports}\nexport component Conteudo inherits Rectangle {{\n    in property <string> tela;\n    in property <string> vis;\n{ifs.replace('                    ', '    ')}}}\n", encoding="utf-8", newline="\n")
print("ok", len(telas))
