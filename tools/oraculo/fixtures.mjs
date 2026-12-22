// Gera fixtures/entrada/: arquivos de exemplo sintéticos (nenhum dado real). Rodar de novo gera os mesmos bytes.
import { mkdirSync, writeFileSync } from "node:fs";
const D = new URL("../../fixtures/entrada/", import.meta.url);
mkdirSync(D, { recursive: true });
const grava = (n, c) => writeFileSync(new URL(n, D), c);
const dv = (b, pesos) => { let t = 0; for (let i = 0; i < b.length; i++) t += +b[i] * pesos[i]; const r = t % 11; return r < 2 ? 0 : 11 - r; };
const cnpj = b => { const d1 = dv(b, [5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]); return b + d1 + dv(b + d1, [6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]); };
const dvChave = k => { let s = 0, p = 2; for (let i = 42; i >= 0; i--) { s += +k[i] * p; p = p === 9 ? 2 : p + 1; } const r = s % 11; return r < 2 ? 0 : 11 - r; };
const chave = (cn, mod, num) => { const b = "35" + "2612" + cn + mod + "001" + String(num).padStart(9, "0") + "1" + "00001234"; return b + dvChave(b); };
const fc = c => c.replace(/(\d{2})(\d{3})(\d{3})(\d{4})(\d{2})/, "$1.$2.$3/$4-$5");
const C1 = cnpj("112223330001"), C2 = cnpj("445556660001"), C3 = cnpj("778889990001");

// extratos OFX de 2 bancos
const ofx = (banco, linhas, saldo) => `OFXHEADER:100\nDATA:OFXSGML\nVERSION:102\n<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>BRL<BANKACCTFROM><BANKID>${banco}</BANKACCTFROM><BANKTRANLIST>\n`
  + linhas.map(([d, v, memo, id]) => `<STMTTRN><TRNTYPE>${v < 0 ? "DEBIT" : "CREDIT"}<DTPOSTED>${d}120000[-3:BRT]<TRNAMT>${v}<FITID>${id}<MEMO>${memo}</STMTTRN>\n`).join("")
  + `</BANKTRANLIST><LEDGERBAL><BALAMT>${saldo}<DTASOF>20261215</LEDGERBAL></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>\n`;
grava("extrato-itau.ofx", ofx("0341", [["20261201", "-1850.00", "PAGTO ALUGUEL IMOBILIARIA", "A1"], ["20261205", "9200.00", "TED RECEBIDA EMPRESA EXEMPLO", "A2"], ["20261205", "-1380.00", "BOLETO ESCOLA PEQUENO SABER", "A3"], ["20261210", "0.00", "SALDO DO DIA", "A4"], ["20261212", "-42,90", "TARIFA PACOTE SERVICOS", "A5"]], "6850.10"));
grava("extrato-nubank.ofx", ofx("0260", [["20261203", "-189.90", "Internet e celular", "N1"], ["20261208", "-742.00", "Supermercado Bom Preco", "N2"], ["20261211", "150.00", "Pix recebido Joao", "N3"]], "2340.00"));
// CSVs
grava("extrato-cabecalho.csv", "Data;Descrição;Valor;Saldo\n01/12/2026;SALDO ANTERIOR;0,00;1.000,00\n02/12/2026;PIX ENVIADO MARIA;-150,00;850,00\n03/12/2026;\"SUPERMERCADO; FILIAL 2\";-1.234,56;-384,56\n05/12/2026;SALARIO;9.200,00;8.815,44\n");
grava("extrato-sem-cabecalho.csv", "01/12/26;Padaria do bairro;-18,50\n02/12/26;Posto Shell;-320,00\n03/12/26;Reembolso;45,00\n");
grava("extrato-credito-debito.csv", "Data,Histórico,Crédito,Débito\n2026-12-01,Depósito,500.00,\n2026-12-02,Farmácia,,86.40\n2026-12-03,SALDO DO DIA,413.60,\n");
grava("extrato-windows-1252.csv", Buffer.from("Data;Descrição;Valor\n04/12/2026;Água e esgoto SABESP;-98,00\n05/12/2026;Pão de Açúcar;-210,35\n", "latin1"));
// linhas digitáveis
grava("boletos.json", JSON.stringify({ bancario: "34191.79001 01043.510047 91020.150008 1 13500000045000", convenio: "83640000001 5 87450123000 4 11202612150 0 00001234567 8", invalido: "123" }, null, 2) + "\n");
// NF-e, NFC-e (XML), NFS-e e CT-e
const nfe = (mod, num, emit, fant, itens) => `<?xml version="1.0" encoding="UTF-8"?><nfeProc versao="4.00" xmlns="http://www.portalfiscal.inf.br/nfe"><NFe><infNFe Id="NFe${chave(emit, mod, num)}" versao="4.00"><ide><cUF>35</cUF><mod>${mod}</mod><serie>1</serie><nNF>${num}</nNF><dhEmi>2026-12-05T09:30:00-03:00</dhEmi></ide><emit><CNPJ>${emit}</CNPJ><xNome>${fant} LTDA</xNome><xFant>${fant}</xFant><enderEmit><xMun>Campinas</xMun><UF>SP</UF></enderEmit></emit>`
  + itens.map(([d, q, u, v], i) => `<det nItem="${i + 1}"><prod><xProd>${d}</xProd><uCom>${u}</uCom><qCom>${q}</qCom><vProd>${v}</vProd></prod></det>`).join("")
  + `<total><ICMSTot><vNF>${itens.reduce((s, x) => s + +x[3], 0).toFixed(2)}</vNF></ICMSTot></total></infNFe></NFe>${mod === "65" ? `<infNFeSupl><qrCode>https://www.nfce.fazenda.sp.gov.br/qrcode?p=${chave(emit, mod, num)}|2|1|1|ABC</qrCode></infNFeSupl>` : ""}</nfeProc>\n`;
grava("nfe-55.xml", nfe("55", 4567, C2, "Loja Exemplo", [["CADEIRA", "2.0000", "UN", "300.00"], ["MESA", "1.0000", "UN", "500.00"]]));
grava("nfce-65.xml", nfe("65", 891, C1, "Supermercado Bom Preco", [["ARROZ 5KG", "2.0000", "UN", "55.80"], ["CARNE PATINHO", "2.4150", "KG", "105.60"]]));
grava("nfse-abrasf.xml", `<?xml version="1.0"?><CompNfse><Nfse><InfNfse><Numero>1234</Numero><CodigoVerificacao>ABCD1234</CodigoVerificacao><DataEmissao>2026-12-03T10:00:00</DataEmissao><ValoresNfse><ValorLiquidoNfse>350.00</ValorLiquidoNfse></ValoresNfse><PrestadorServico><IdentificacaoPrestador><CpfCnpj><Cnpj>${C3}</Cnpj></CpfCnpj></IdentificacaoPrestador><RazaoSocial>CONTABILIDADE EXEMPLO LTDA</RazaoSocial><Endereco><Uf>SP</Uf></Endereco></PrestadorServico><Servico><Valores><ValorServicos>350.00</ValorServicos></Valores><Discriminacao>Honorarios contabeis de dezembro</Discriminacao></Servico></InfNfse></Nfse></CompNfse>\n`);
grava("cte-57.xml", `<?xml version="1.0"?><cteProc><CTe><infCte Id="CTe${chave(C1, "57", 789)}" versao="4.00"><ide><nCT>789</nCT><dhEmi>2026-12-02T10:00:00-03:00</dhEmi><xMunIni>Campinas</xMunIni><UFIni>SP</UFIni><xMunFim>Santos</xMunFim><UFFim>SP</UFFim></ide><emit><CNPJ>${C1}</CNPJ><xNome>TRANSPORTADORA RAPIDA LTDA</xNome><enderEmit><xMun>Campinas</xMun><UF>SP</UF></enderEmit></emit><vPrest><vTPrest>189.90</vTPrest><vRec>189.90</vRec></vPrest></infCte></CTe></cteProc>\n`);
// HTML de consulta da NFC-e (layout nacional, com #tabResult)
grava("nfce-sp.html", `<html><body><div id="u20" class="txtTopo">SUPERMERCADO BOM PRECO</div><div class="text">CNPJ: ${fc(C1)}</div><table id="tabResult">`
  + [["ARROZ 5KG", "2", "UN", "55,80"], ["CARNE PATINHO", "2,415", "KG", "105,60"], ["LEITE 1L", "12", "UN", "64,80"]].map(([d, q, u, v]) => `<tr><td><span class="txtTit">${d}</span><span class="Rqtd">Qtde.:${q}</span><span class="RUN">UN: ${u}</span></td><td><span class="valor">${v}</span></td></tr>`).join("")
  + `</table><div id="totalNota"><div><label>Valor a pagar R$:</label><span class="totalNumb">226,20</span></div></div><div>Emissão: 05/12/2026 09:30:00</div></body></html>\n`);
grava("nfce-outro-estado.html", `<html><body><div class="txtTopo">PADARIA PAO QUENTE</div><p>CNPJ: ${fc(C2)}</p><table id="tabResult"><tr><td><span class="txtTit">PAO FRANCES KG</span><span class="Rqtd">Qtde.: 0,515</span><span class="RUN">UN: KG</span></td><td><span class="valor">9,27</span></td></tr></table><p>Emissão: 06/12/2026</p></body></html>\n`);
// textos (o que sai do PDF ou do OCR) de cada tipo de documento
const textos = {
  "cupom": `SUPERMERCADO BOM PRECO LTDA\nCNPJ: ${fc(C1)}\nRUA DAS FLORES 100 CAMPINAS SP\nDocumento Auxiliar da Nota Fiscal de Consumidor Eletronica\nARROZ 5KG 2 UN X 27,90 55,80\nCARNE PATINHO 2,415 KG X 43,73 105,60\nQtd. total de itens 2\nValor total R$ 161,40\nValor a pagar R$ 161,40\nEmissão: 05/12/2026 09:30:00\nChave de acesso\n${chave(C1, "65", 891).match(/\d{4}/g).join(" ")}`,
  "danfe": `DANFE\nDOCUMENTO AUXILIAR DA NOTA FISCAL ELETRÔNICA\nRECEBEMOS DE LOJA EXEMPLO LTDA OS PRODUTOS CONSTANTES DA NOTA FISCAL INDICADA AO LADO\nLOJA EXEMPLO LTDA\nCNPJ ${fc(C2)}\nCHAVE DE ACESSO\n${chave(C2, "55", 4567).match(/\d{4}/g).join(" ")}\nDATA DA EMISSÃO\n05/12/2026\nVALOR TOTAL DA NOTA\n800,00\n001 CADEIRA 94017900 000 5102 UN 2,0000 150,00 300,00\n002 MESA 94036000 000 5102 UN 1,0000 500,00 500,00`,
  "darf": `MINISTÉRIO DA FAZENDA\nSECRETARIA DA RECEITA FEDERAL DO BRASIL\nDocumento de Arrecadação de Receitas Federais\nDARF\nCPF ou CNPJ ${fc(C3)}\nPeríodo de Apuração 30/11/2026\nCódigo da Receita 0190\nNúmero do Documento 07.01.23456.7890123-4\nData de Vencimento 30/12/2026\nValor Total 1.502,30\n85890000015 3 02300385261 7 02019012345 2 67890123461 0`,
  "recibo": `RECIBO\nValor: R$ 800,00\nRecebi de André Exemplo a importância de R$ 800,00 (oitocentos reais), referente ao aluguel de dezembro de 2026.\nSão Paulo, 10 de dezembro de 2026\nJoão Proprietário da Silva\nCPF 529.982.247-25`,
  "nfse": `PREFEITURA DO MUNICÍPIO DE SÃO PAULO\nNOTA FISCAL ELETRÔNICA DE SERVIÇOS - NFS-e\nNúmero da Nota 00001234\nData e Hora de Emissão 03/12/2026 10:00:00\nCódigo de Verificação ABCD-1234\nPRESTADOR DE SERVIÇOS\nCPF/CNPJ: ${fc(C3)}\nNome/Razão Social: CONTABILIDADE EXEMPLO LTDA\nTOMADOR DE SERVIÇOS\nVALOR TOTAL DO SERVIÇO = R$ 350,00`,
  "boleto": `Banco Itaú\nBeneficiário: ESCOLA APRENDER LTDA ${fc(C2)}\nVencimento 15/01/2027\n34191.79001 01043.510047 91020.150008 1 13500000045000\nValor do Documento 450,00`,
  "dacte": `DACTE\nDOCUMENTO AUXILIAR DO CONHECIMENTO DE TRANSPORTE ELETRÔNICO\nTRANSPORTADORA RAPIDA LTDA\nCNPJ ${fc(C1)}\nDATA E HORA DE EMISSÃO 02/12/2026\nORIGEM DA PRESTAÇÃO: CAMPINAS - SP\nDESTINO DA PRESTAÇÃO: SANTOS - SP\nVALOR TOTAL DA PRESTAÇÃO DO SERVIÇO 189,90`,
  "fatura": `ENEL DISTRIBUIÇÃO SÃO PAULO\nCNPJ ${fc(C1)}\nCONTA DE ENERGIA ELÉTRICA\nConsumo 230 kWh\nVencimento 20/12/2026\nTOTAL A PAGAR R$ 187,45`,
  "itens": "Arroz 5 kg; 2; 55,80\nFeijão 1 kg - 26,70\nCafé 500 g 39,80\nsem valor nenhum",
};
for (const [n, t] of Object.entries(textos)) grava(`texto-${n}.txt`, t + "\n");
// PDFs mínimos com texto (Helvetica, sem acentos), para comparar a extração de texto
const pdf = linhas => { const st = "BT /F1 12 Tf 50 780 Td 16 TL " + linhas.map(l => `(${l.replace(/[()\\]/g, "\\$&")}) Tj T*`).join(" ") + " ET";
  const objs = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>", "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>", `<< /Length ${st.length} >>\nstream\n${st}\nendstream`];
  let out = "%PDF-1.4\n"; const offs = []; objs.forEach((o, i) => { offs.push(out.length); out += `${i + 1} 0 obj\n${o}\nendobj\n`; });
  return out + `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n` + offs.map(o => String(o).padStart(10, "0") + " 00000 n \n").join("") + `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${out.length}\n%%EOF\n`; };
const semAc = s => s.normalize("NFD").replace(/\p{M}/gu, "");
grava("darf.pdf", pdf(semAc(textos.darf).split("\n")));
grava("fatura-energia.pdf", pdf(semAc(textos.fatura).split("\n")));
console.log("fixtures/entrada gerado");
