//! Nenhum leitor pode travar com arquivo estranho: texto qualquer entra, resultado (ou nada) sai.

use chrono::NaiveDate;
use fc_import::{boleto, comum, csv, cupom, itens, nfce, nfe, nfse, ofx, texto};
use proptest::prelude::*;

fn todos(t: &str) {
    let hoje = NaiveDate::from_ymd_opt(2026, 12, 15).expect("data");
    let _ = ofx::parse_ofx(t);
    let _ = csv::parse_csv(t);
    let _ = nfe::parse_nfe(t);
    let _ = nfe::parse_cte(t);
    let _ = nfse::parse_nfse(t);
    let _ = nfce::parse_nfce_html(t);
    let _ = cupom::parse_cupom_texto(t);
    let _ = itens::parse_itens(t);
    let _ = boleto::ler_boleto(t, hoje);
    let _ = comum::parse_valor(t);
    let _ = comum::parse_data(t);
    let tipo = texto::tipo_por_texto(t, &comum::acha_chave(t));
    let _ = texto::dados_do_texto(tipo, t, hoje);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn texto_qualquer(t in "\\PC{0,400}") { todos(&t); }

    #[test]
    fn parecido_com_documento(t in "(CNPJ: 11.222.333/0001-81|Emissão: 10/12/2026|Valor total R\\$ 1.234,56|Descrição Qtd|<STMTTRN>|<DTPOSTED>2026|<TRNAMT>-1,5|</STMTTRN>|<infNFe Id=\"NFe1\">|<det><prod><xProd>A</xProd><vProd>x</vProd></prod></det>|</infNFe>|Data;Valor;Saldo|10/12/2026;-1,00;5|1 ARROZ 2 UN X 5,00 10,00|RECIBO|VENCIMENTO 10/12/2026|[0-9 .\\-]{1,60}|[a-zA-Zçã ]{1,20}|\n){0,40}") {
        todos(&t);
    }

    #[test]
    fn bytes_quaisquer(b in proptest::collection::vec(any::<u8>(), 0..400)) {
        todos(&texto::ler_texto(&b));
    }
}
