// Valida os backups demo dos goldens contra docs/legado/backup-v4.schema.json.
import Ajv from "ajv/dist/2020.js";
import { readFileSync, readdirSync } from "node:fs";

const raiz = new URL("../../", import.meta.url);
const ler = rel => JSON.parse(readFileSync(new URL(rel, raiz), "utf8"));
const validar = new Ajv({ allErrors: true, strict: false }).compile(ler("docs/legado/backup-v4.schema.json"));
let falhas = 0;
for (const data of readdirSync(new URL("fixtures/golden/demo/", raiz)).sort()) {
  const ok = validar(ler(`fixtures/golden/demo/${data}/backup.json`));
  console.log(ok ? "ok   " : "FALHA", data);
  if (!ok) { falhas++; console.log(validar.errors.slice(0, 10)); }
}
process.exit(falhas ? 1 : 0);
