// Oráculo de paridade: roda o app original (reference/index.html) no Chromium com data, fuso e sorteios fixos
// e grava as respostas em fixtures/golden/. Rodar duas vezes seguidas deve gerar arquivos idênticos.
import { chromium } from "playwright";
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const RAIZ = new URL("../../", import.meta.url);
const APP = new URL("reference/index.html", RAIZ).href;
const GOLD = new URL("fixtures/golden/", RAIZ), ENTRADA = new URL("fixtures/entrada/", RAIZ);
const DATAS = { "2026-12-15": "2026-12-15T10:00:00-03:00", "2027-01-01": "2027-01-01T08:00:00-03:00", "2026-12-31": "2026-12-31T23:30:00-03:00" };

const ordenar = v => Array.isArray(v) ? v.map(ordenar) : v && typeof v === "object" ? Object.fromEntries(Object.keys(v).sort().map(k => [k, ordenar(v[k])])) : v;
function grava(rel, dado) {
  const url = new URL(rel, GOLD); mkdirSync(new URL(".", url), { recursive: true });
  writeFileSync(url, typeof dado === "string" ? dado : JSON.stringify(ordenar(dado), null, 2) + "\n");
}

// Math.random com semente fixa (mulberry32) e modo demo ligado antes do app carregar
const INIT = `(() => { let a = 20261215; Math.random = () => { a |= 0; a = a + 0x6D2B79F5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a);
  t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; };
  if (!sessionStorage.getItem("oraculo")) { localStorage.clear(); localStorage.setItem("contas-simples:demo", "1"); sessionStorage.setItem("oraculo", "1"); } })();`;

const navegador = await chromium.launch({ args: ["--allow-file-access-from-files"] });
async function abrir(iso) {
  const ctx = await navegador.newContext({ timezoneId: "America/Sao_Paulo", locale: "pt-BR", viewport: { width: 1366, height: 690 } });
  const page = await ctx.newPage();
  const erros = [];
  page.on("pageerror", e => erros.push(e.message));
  page.on("dialog", d => d.dismiss());
  await page.addInitScript(INIT);
  await page.clock.setFixedTime(new Date(iso));
  await page.goto(APP);
  await page.waitForFunction(() => typeof db === "object" && db.cfg?.demoPronto);
  await page.waitForTimeout(1500); // timers da abertura (resumo da semana, novidades) gravam o cfg sozinhos
  // tela de acesso e diálogos de abertura fora do caminho, sem mexer nos dados
  await page.evaluate(() => { document.querySelectorAll("#acesso, #cadeado").forEach(e => e.hidden = true); document.querySelectorAll("dialog[open]").forEach(d => d.close()); });
  return { page, ctx, erros };
}

rmSync(GOLD, { recursive: true, force: true });

// ---------- funções puras sobre os arquivos de entrada (a data não importa) ----------
{
  const { page, ctx, erros } = await abrir(DATAS["2026-12-15"]);
  const arqs = readdirSync(ENTRADA).sort();
  const b64 = n => readFileSync(new URL(n, ENTRADA)).toString("base64");
  for (const n of arqs) {
    const base = n.replace(/\.[^.]+$/, ""), ext = n.split(".").pop();
    const r = await page.evaluate(async ({ n, ext, dados }) => {
      const bytes = Uint8Array.from(atob(dados), c => c.charCodeAt(0));
      const arq = new File([bytes], n, { type: { xml: "text/xml", pdf: "application/pdf", html: "text/html", csv: "text/csv", ofx: "application/x-ofx" }[ext] || "text/plain" });
      const txt = await lerTexto(arq), out = { lerTexto: txt };
      const tenta = (nome, f) => { try { out[nome] = f(); } catch (e) { out[nome] = { erro: e.message }; } };
      if (ext === "ofx") tenta("parseOFX", () => parseOFX(txt));
      if (ext === "csv") tenta("parseCSV", () => parseCSV(txt));
      if (ext === "xml") { tenta("parseNFe", () => parseNFe(txt)); tenta("parseNFSe", () => parseNFSe(txt)); tenta("parseCTe", () => parseCTe(txt)); }
      if (ext === "html") tenta("parseNFCeHtml", () => parseNFCeHtml(txt));
      if (ext === "txt") {
        tenta("parseCupomTexto", () => parseCupomTexto(txt)); tenta("parseItens", () => parseItens(txt));
        tenta("tipoPorTexto", () => tipoPorTexto(txt, achaChave(txt))); tenta("dadosDoTexto", () => dadosDoTexto(tipoPorTexto(txt, achaChave(txt)), txt));
      }
      if (ext === "pdf") { out.textoPdfLegivel = await textoPdfLegivel(arq).catch(e => ({ erro: e.message })); }
      if (ext === "json") { const b = JSON.parse(txt); out.lerBoleto = Object.fromEntries(Object.entries(b).map(([k, v]) => [k, lerBoleto(v)])); out.linhaDigitavel = Object.fromEntries(Object.entries(b).map(([k, v]) => [k, linhaDigitavel(v)])); }
      if (ext === "pdf" || ext === "xml" || ext === "txt") { const d = await lerDocumento(arq).catch(e => ({ erro: e.message })); out.lerDocumento = d.erro && !d.arq ? d : { tipo: d.tipo, origem: d.origem, d: d.d, duvidas: d.duvidas, erro: d.erro || null }; }
      return out;
    }, { n, ext, dados: b64(n) });
    for (const [fn, v] of Object.entries(r)) grava(`funcoes/${fn}/${base}.json`, v ?? null);
  }
  // valores, datas e descrições soltas
  const soltos = await page.evaluate(() => {
    const valores = ["1.234,56", "-1.234,56", "1234.56", "R$ 10,00", "(10,00)", "10,5", "0,01", "abc", "", "1.000", "12,345", "-0,50", "50.000,00"];
    const datas = ["05/12/2026", "05/12/26", "05.12.2026", "2026-12-05", "2026-12-05T10:00", "5/12/2026", "", "31-12-2026"];
    const descs = ["SALDO DO DIA", "S A L D O", "Saldo anterior", "PIX RECEBIDO", "  saldo final", "Pagamento"];
    const chaves = ["Pix 12/12 Supermercado 123*", "COMPRA CARTAO - POSTO SHELL 2", "Conta de luz (dez/26)"];
    return { parseValor: Object.fromEntries(valores.map(v => [v, parseValor(v)])), lerDinheiro: Object.fromEntries(valores.map(v => [v, lerDinheiro(v)])),
      parseData: Object.fromEntries(datas.map(v => [v, parseData(v)])), ehSaldo: Object.fromEntries(descs.map(v => [v, ehSaldo(v)])),
      chaveDesc: Object.fromEntries(chaves.map(v => [v, chaveDesc(v)])),
      chaveValida: Object.fromEntries(["35261211222333000181650010000008911000012345", "0".repeat(44), "123"].map(v => [v, chaveValida(v)])) };
  });
  for (const [fn, v] of Object.entries(soltos)) grava(`funcoes/${fn}/soltos.json`, v);
  // constantes do app (padrões das configurações, categorias e fontes iniciais)
  grava("constantes.json", await page.evaluate(() => ({ CFG_PADRAO, CFG_LOCAL, CATS_PADRAO, PLATS_PADRAO, CORES_CAT, CORES_CAT_V1, ICONES_CAT, BLOCOS, TEMAS, FONTES, VISUAL_PADRAO, OPC, SECOES_CFG, DESC_CFG, PADRAO_EXTRA })));
  // parcelas do cartão: 2.000 pares (valor, n) sorteados com semente fixa
  const parc = await page.evaluate(() => {
    let a = 42; const rnd = () => { a |= 0; a = a + 0x6D2B79F5 | 0; let t = Math.imul(a ^ a >>> 15, 1 | a); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; };
    db.cartoes.push({ id: "oraculo", nome: "Teste", fecha: 3, vence: 10 }); // parcelas() acha o cartão em db.cartoes
    const r = Array.from({ length: 2000 }, () => { const valor = Math.round(1 + rnd() * 4999999) / 100, n = 1 + Math.floor(rnd() * 24);
      return { valor, n, parcelas: parcelas({ id: "x", cartaoId: "oraculo", desc: "x", valor, data: "2026-12-05", parcelas: n }).map(({ compra, ...p }) => p) }; });
    db.cartoes.pop(); return r;
  });
  grava("regras/parcelas.json", parc);
  if (erros.length) grava("erros-funcoes.json", erros);
  await ctx.close();
}

// ---------- dados demo, regras, telas e CSVs em cada data fixa ----------
for (const [data, iso] of Object.entries(DATAS)) {
  const { page, ctx, erros } = await abrir(iso);
  const demo = await page.evaluate(() => {
    const ls = Object.fromEntries(Object.keys(localStorage).filter(k => k.startsWith("demo:")).sort().map(k => [k, JSON.parse(localStorage.getItem(k))]));
    return { localStorage: ls, sync: JSON.parse(JSON.stringify(pacoteSync())), backup: JSON.parse(JSON.stringify({ versao: 4, perfil: nomePerfil(), ...db })) };
  });
  for (const [k, v] of Object.entries(demo)) grava(`demo/${data}/${k}.json`, v);

  const regras = await page.evaluate(() => {
    const m = hoje().slice(0, 7);
    const descs = ["Supermercado Bom Preço", "SUPERMERCADO BOM PRECO 123", "Posto Shell", "posto shell centro", "Farmácia São João", "Conta de luz", "Conta de luz dez/26",
      "Aluguel", "Condomínio", "Escola dos filhos", "Netflix", "Uber", "Padaria", "Feira e padaria", "IPVA", "Dentista", "Livraria", "Restaurante", "Seguro do carro", "Água"];
    return {
      statusConta: Object.fromEntries(db.contas.map(c => [c.id, statusConta(c)])),
      statusReceb: Object.fromEntries(db.receb.map(r => [r.id, statusReceb(r)])),
      faturas: db.contas.filter(c => c.cartaoId || c.fatura).map(c => ({ id: c.id, desc: c.desc, valor: c.valor, venc: c.venc, paga: c.paga, cartaoId: c.cartaoId ?? null })),
      parcelasDemo: Object.fromEntries(db.compras.map(cp => [cp.id, parcelas(cp).map(({ compra, ...p }) => p)])),
      candidatos: Object.fromEntries(db.extrato.filter(l => !l.conc).map(l => [l.id, candidatos(l).map(x => ({ tipo: x.tipo, id: x.item.id, rot: x.rot }))])),
      extratoConciliado: Object.fromEntries(db.extrato.map(l => [l.id, l.conc ? { tipo: l.conc.tipo, id: l.conc.id } : null])),
      saldoBanco: Object.fromEntries(db.bancos.map(b => [b.id, saldoBanco(b)])),
      orcamentos: orcamentos(m).map(o => ({ cat: o.c.id, gasto: o.g, pct: o.pct })),
      previsaoNegativa: previsaoNegativa(), lembretesFontes: lembretesFontes(), lembreteSaldos: lembreteSaldos(), textoAviso: textoAviso(),
      sugerirCat: Object.fromEntries(descs.map(d => [d, sugerirCat(d)])),
    };
  });
  for (const [k, v] of Object.entries(regras)) grava(`regras/${data}/${k}.json`, JSON.parse(JSON.stringify(v ?? null)));

  // telas: os números são calculados dentro da renderização, então vale o texto mostrado
  const telas = {};
  for (const tela of ["painel", "relatorio", "anual", "projecao", "comparar", "fechamento", "motivos"]) {
    telas[tela] = await page.evaluate(t => {
      irPara(t); render();
      const sec = document.querySelector(`section[data-view="${t}"]`);
      const blocos = [...sec.querySelectorAll("[data-bloco]")];
      const limpa = s => s.replace(/[ \t]+/g, " ").replace(/\n\s*\n+/g, "\n").trim();
      return blocos.length ? Object.fromEntries(blocos.map(b => [b.dataset.bloco, limpa(b.innerText)])) : { texto: limpa(sec.innerText) };
    }, tela);
  }
  for (const [t, v] of Object.entries(telas)) grava(`telas/${data}/${t}.json`, v);

  // CSVs: troca o baixar() por um que guarda nome e conteúdo
  const csvs = await page.evaluate(async () => {
    const pegos = []; window.baixar = async (nome, conteudo) => { pegos.push({ nome, conteudo }); };
    irPara("relatorio"); render(); $("btCsv").click();
    const f = $("fExportar"), ano = hoje().slice(0, 4);
    f.de.value = `${+ano - 1}-01-01`; f.ate.value = `${ano}-12-31`;
    for (const v of ["lanc", "notas"]) { const b = document.createElement("button"); b.value = v; b.type = "submit"; b.hidden = true; f.append(b); f.requestSubmit(b); b.remove(); }
    await new Promise(r => setTimeout(r, 50));
    return pegos;
  });
  for (const c of csvs) grava(`csv/${data}/${c.nome.replace(/\d{4}-\d{2}-\d{2}/g, "DATA").replace(/relatorio-\d{4}-\d{2}/, "relatorio-MES")}`, c.conteudo);

  // contas fixas: gerarFixas só roda no celular; força a condição
  const fixas = await page.evaluate(() => {
    document.documentElement.classList.add("celular");
    const antes = new Set(db.contas.map(c => c.id)); gerarFixas();
    return db.contas.filter(c => !antes.has(c.id)).map(({ id, ...c }) => c);
  });
  grava(`regras/${data}/gerarFixas.json`, fixas);
  if (erros.length) grava(`erros-${data}.json`, erros);
  await ctx.close();
}
await navegador.close();
console.log("goldens gerados em", fileURLToPath(GOLD));
