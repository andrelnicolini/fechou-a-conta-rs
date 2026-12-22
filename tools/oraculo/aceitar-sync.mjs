// Confere se o app original aceita um arquivo de sincronização gravado pelo Rust (critério do passo 10):
//   cargo run -p fc-sync --example gerar_sync -- <pasta>   (imprime o caminho do arquivo)
//   node tools/oraculo/aceitar-sync.mjs <arquivo>
// Abre o original num perfil limpo (não demo), responde "OK" nas confirmações, chama aplicarSync e compara as
// coleções carregadas com as do arquivo.
import { chromium } from "playwright";
import { readFileSync } from "node:fs";

const arq = process.argv[2];
if (!arq) { console.error("uso: node aceitar-sync.mjs <arquivo>"); process.exit(2); }
const txt = readFileSync(arq, "utf8");
const APP = new URL("../../reference/index.html", import.meta.url).href;

const navegador = await chromium.launch({ args: ["--allow-file-access-from-files"] });
const ctx = await navegador.newContext({ timezoneId: "America/Sao_Paulo", locale: "pt-BR" });
const page = await ctx.newPage();
const erros = [];
page.on("pageerror", e => erros.push(e.message));
page.on("dialog", d => d.accept());
await page.addInitScript(() => { if (!sessionStorage.getItem("ok")) { localStorage.clear(); sessionStorage.setItem("ok", "1"); } });
await page.goto(APP);
await page.waitForFunction(() => typeof db === "object" && typeof aplicarSync === "function");
const r = await page.evaluate(async txt => {
  const ok = await aplicarSync(txt, true);
  const d = JSON.parse(txt), difs = [];
  for (const k of ["contas", "receb", "bancos", "aplic", "pix", "extrato", "cats", "plats", "fixas", "regras", "cartoes", "compras", "lojas", "favs", "saldos", "eu"])
    if (JSON.stringify(db[k]) !== JSON.stringify(d[k])) difs.push(k);
  return { ok, difs, contas: db.contas.length, ultimaSync: db.cfg.ultimaSync, salvoEm: d.salvoEm, nome: db.cfg.nome };
}, txt);
await navegador.close();
console.log(JSON.stringify({ ...r, erros }, null, 2));
const passou = r.ok && !r.difs.length && !erros.length && r.ultimaSync === r.salvoEm && r.contas > 0;
console.log(passou ? "ACEITO pelo aplicarSync do original" : "RECUSADO");
process.exit(passou ? 0 : 1);
