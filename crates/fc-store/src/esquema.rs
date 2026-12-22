//! Esquema do banco. Cada coleção guarda a entidade inteira em `dados` (JSON do formato nativo, dinheiro em
//! centavos); as colunas de filtro e soma são geradas a partir dele pelo próprio SQLite, então nunca divergem.
//! Migração escrita à mão: depois de publicada, nunca muda (mudanças entram como migração nova).

pub const M001: &str = r"
CREATE TABLE contas (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  venc TEXT GENERATED ALWAYS AS (json_extract(dados, '$.venc')) VIRTUAL,
  valor_centavos INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.valor')) VIRTUAL,
  paga INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.paga')) VIRTUAL,
  cat_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.catId')) VIRTUAL,
  banco_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.bancoId')) VIRTUAL,
  cartao_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.cartaoId')) VIRTUAL,
  fatura TEXT GENERATED ALWAYS AS (json_extract(dados, '$.fatura')) VIRTUAL
);
CREATE INDEX contas_id ON contas(id);
CREATE INDEX contas_venc ON contas(venc);
CREATE INDEX contas_cat ON contas(cat_id);
CREATE INDEX contas_banco ON contas(banco_id);
CREATE INDEX contas_fatura ON contas(cartao_id, fatura);

CREATE TABLE receb (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  data TEXT GENERATED ALWAYS AS (json_extract(dados, '$.data')) VIRTUAL,
  valor_centavos INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.valor')) VIRTUAL,
  recebido INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.recebido')) VIRTUAL,
  banco_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.bancoId')) VIRTUAL,
  origem TEXT GENERATED ALWAYS AS (json_extract(dados, '$.origem')) VIRTUAL
);
CREATE INDEX receb_id ON receb(id);
CREATE INDEX receb_data ON receb(data);
CREATE INDEX receb_banco ON receb(banco_id);

CREATE TABLE extrato (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  banco_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.bancoId')) VIRTUAL,
  data TEXT GENERATED ALWAYS AS (json_extract(dados, '$.data')) VIRTUAL,
  valor_centavos INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.valor')) VIRTUAL
);
CREATE INDEX extrato_id ON extrato(id);
CREATE INDEX extrato_banco_data ON extrato(banco_id, data);

CREATE TABLE compras (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  cartao_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.cartaoId')) VIRTUAL,
  data TEXT GENERATED ALWAYS AS (json_extract(dados, '$.data')) VIRTUAL,
  valor_centavos INTEGER GENERATED ALWAYS AS (json_extract(dados, '$.valor')) VIRTUAL
);
CREATE INDEX compras_id ON compras(id);
CREATE INDEX compras_cartao ON compras(cartao_id);

CREATE TABLE saldos (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  ref TEXT GENERATED ALWAYS AS (json_extract(dados, '$.ref')) VIRTUAL,
  mes TEXT GENERATED ALWAYS AS (json_extract(dados, '$.mes')) VIRTUAL
);
CREATE INDEX saldos_id ON saldos(id);
CREATE INDEX saldos_ref_mes ON saldos(ref, mes);

CREATE TABLE lojas (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  cnpj TEXT GENERATED ALWAYS AS (json_extract(dados, '$.cnpj')) VIRTUAL
);
CREATE INDEX lojas_id ON lojas(id);
CREATE INDEX lojas_cnpj ON lojas(cnpj);

CREATE TABLE regras (
  ordem INTEGER PRIMARY KEY,
  dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.chave')) VIRTUAL,
  cat_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.catId')) VIRTUAL
);
CREATE INDEX regras_id ON regras(id);

CREATE TABLE bancos (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX bancos_id ON bancos(id);
CREATE TABLE aplic (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL,
  banco_id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.bancoId')) VIRTUAL);
CREATE INDEX aplic_id ON aplic(id);
CREATE TABLE pix (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX pix_id ON pix(id);
CREATE TABLE cats (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX cats_id ON cats(id);
CREATE TABLE plats (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX plats_id ON plats(id);
CREATE TABLE fixas (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX fixas_id ON fixas(id);
CREATE TABLE cartoes (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX cartoes_id ON cartoes(id);
CREATE TABLE favs (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)),
  id TEXT GENERATED ALWAYS AS (json_extract(dados, '$.id')) VIRTUAL);
CREATE INDEX favs_id ON favs(id);
CREATE TABLE eu (ordem INTEGER PRIMARY KEY, dados TEXT NOT NULL CHECK (json_valid(dados)));

CREATE TABLE cfg (chave TEXT PRIMARY KEY, valor_json TEXT NOT NULL CHECK (json_valid(valor_json)));
CREATE TABLE meta (chave TEXT PRIMARY KEY, valor TEXT);
CREATE TABLE anexos (
  id TEXT PRIMARY KEY,
  dono_tipo TEXT NOT NULL,
  dono_id TEXT NOT NULL,
  nome TEXT NOT NULL,
  mime TEXT NOT NULL,
  dados BLOB NOT NULL,
  criado_em TEXT NOT NULL
);
CREATE INDEX anexos_dono ON anexos(dono_tipo, dono_id);
";

/// As 16 tabelas de coleção (todas menos `cfg`), na ordem de `KEYS` do original.
pub const TABELAS: [&str; 16] = [
    "contas", "receb", "bancos", "aplic", "pix", "extrato", "cats", "plats", "fixas", "regras", "cartoes", "compras",
    "lojas", "favs", "saldos", "eu",
];
