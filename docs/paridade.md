# Diferenças aceitas em relação ao app original

Cada diferença entre a versão em Rust e o app original (`reference/`, v1.44.0) fica aqui, com o motivo. O que não está aqui tem que bater com os goldens.

| Onde | Original | Rust | Motivo |
|---|---|---|---|
| Exportação JSON (backup, sync) | grava `"campo": null` | não grava o campo | o app original trata `null` e ausente do mesmo jeito (`?.`, `||`, `??`); o teste de ida e volta compara sem os `null` |
| `parseCupomTexto` (cupom sem coluna de código e sem cabeçalho "Descrição/Qtd") | o primeiro item engole loja, endereço e títulos; itens sem código se perdem | itens começam depois do último título/endereço; código do item é opcional | defeito achado pelo oráculo; saídas esperadas em `fixtures/corrigido/` (texto-cupom, texto-danfe) |
| Expressões com `\b` e `\d` | ASCII (JS sem a flag `u`) | Unicode (`fancy-regex`) | só muda junto de letras acentuadas ou dígitos não latinos, que não aparecem nos rótulos procurados; os goldens batem |
| Sincronização: depois de aplicar | marca `mudouDesdeSync` de novo (conflito falso na próxima) | `mudouDesdeSync` falso | decisão 1 do plano; o resto da semântica é igual (mais novo por `salvoEm`, ignora o próprio aparelho e arquivos pela metade, `CFG_LOCAL` fica, `syncCfg`); conferido com `tools/oraculo/aceitar-sync.mjs`: o `aplicarSync` do original aceita o arquivo do Rust |
| Sincronização: ao gravar na pasta | grava sem olhar o que há lá | antes confere a pasta: se o tablet salvou algo ainda não visto, ou se há arquivo incompleto, não grava e avisa; clicar fora da pergunta de conflito não grava; o `salvoEm` nunca volta atrás do último visto | o original perdia o que o tablet tinha salvo |
| Backup automático | JSON v4 legível na pasta, rodízio de todos os perfis juntos | `.fcbak` (ZIP com o banco cifrado + `chaves.json`), rodízio por perfil; JSON legível só no botão "Exportar JSON legível", com aviso | o backup não pode deixar os dados sem cifra no disco |
| CSV "Notas e itens": item sem quantidade | escreve `undefined` | célula vazia | defeito do original; com quantidade (o caso normal) o arquivo é idêntico byte a byte |
| Acesso | usuário + senha (PBKDF2) por cadastro, pergunta secreta, "Manter conectado" | perfil + senha (Argon2id abre a chave do banco cifrado), pergunta secreta e Windows Hello para recuperar; pede a senha a cada abertura | a senha é a chave dos dados (ADR 0002); a pergunta e o Hello abrem outras cópias da chave; um "manter conectado" deixaria a chave no disco. Perfis do código de recuperação escolhem a pergunta na próxima entrada |
| Visual antes de entrar | segue o tema escolhido | fixo no acesso e no cadeado do PIN: claro, em Jost e com o nome grande; o tema do perfil só vale depois de entrar | pedido do André |
| PIN | `cfg.pin` (SHA-256 + sal) | Argon2id na tabela `meta` do banco cifrado, fora do `cfg` | o PIN não vai para backup nem sincronização |
| "Esqueci o PIN" | apaga os dados do aparelho para restaurar um backup | sai do perfil e pede a senha | com a senha (ou a pergunta secreta) não há por que apagar nada |
| Bloqueio por inatividade | qualquer clique, tecla ou rolagem conta como uso; bloqueia de novo 5 min depois de sair da janela | teclas que chegam à janela e navegação contam; as telas chamam `mexeu()`; sem o bloqueio por sair da janela | o Slint não tem um gancho global de mouse nem evento de foco da janela; mesmo limite de `cfg.bloqueio` (padrão 15 min) e mesma trava de 5 PINs errados → 30 s |
| Modo demo | dados de exemplo num `localStorage` separado (`demo:`) | dados de exemplo só em memória | nunca grava nem se mistura com um perfil |
| Zoom geral | `webContents.setZoomFactor`: aumenta tudo (letras, botões, gráficos) | multiplica só o tamanho da letra; botões, campos e listas crescem junto porque seguem a letra, margens fixas não | o Slint não tem zoom da janela inteira; o fator da tela do Windows continua valendo |
| Cor dos ícones (`corIcone`) | pinta os ícones do menu | sem efeito; a opção fica guardada no `cfg` | os ícones são emojis coloridos, que não aceitam outra cor |
| Esconder o fundo decorativo (`semFundo`) | tira os desenhos do fundo | não aparece | o app novo não tem fundo decorativo |
| Texto sobre a cor de destaque | `corTexto` (preto ou branco, o que contrastar mais) | igual: no verde padrão `#16a34a` o texto dos botões fica preto | mesma fórmula; os testes travam o resultado |
| Caixas de marcar e listas de escolha | cores do tema | caixa de marcar da casa (`Marcar`) na cor de destaque; a linha escolhida nas listas (ComboBox) ainda mostra o azul do Windows | o estilo Fluent do Slint usa a cor de destaque do Windows e não deixa trocar |
| Sons (`tocar`) | duas notas suaves (oscilador do navegador) ao pagar, receber e no aviso, com `cfg.sons` | as mesmas notas pelo bipe do Windows | sem motor de áudio no app; o bipe é mais seco, mas é o mesmo aviso |
| PDFs | "Imprimir" tira foto da tela (`printToPDF`); o PDF caprichado do mês é HTML impresso; anual é a tela impressa; fechamento não tem PDF | gerados direto com Typst (ADR 0005): mês (as 6 seções de `PARTES_PDF`, respeitando `pdfOcultos`), anual e fechamento (novo); o Relatório do mês fica só com o botão do PDF caprichado (o "Imprimir esta tela" daria o mesmo arquivo) | sem webview não há "foto da tela"; conferidos visualmente nas 3 datas (2026-12-15, 2026-12-31, 2027-01-01): números iguais aos goldens das telas, nada cortado, emoji das descrições aparecem (fonte Segoe UI Emoji do Windows) |
| PDF anual: categorias × 12 meses | tabela larga na tela | página deitada, valores sem "R$" (o título diz "(R$)") | 14 colunas cabem sem cortar texto |
| PDF escaneado (só imagem) | desenha a página (pdf.js) e passa o OCR; também procura QR na página | igual: o Windows desenha até 3 páginas (`Windows.Data.Pdf`) e o OCR lê cada uma; a 1ª vira a prévia | sem pdfium: usa o que o Windows já tem |
| OCR | Tesseract.js no navegador, com a confiança (0 a 100) | OCR do próprio Windows (`Windows.Media.Ocr`, no idioma do Windows, sem internet) | o Windows não dá a confiança: os campos lidos por OCR continuam marcados com ⚠️ para conferir |
| "Enviar documentos" | arrastar os arquivos para a área ou clicar para escolher | só clicar para escolher (vários de uma vez) | o Slint ainda não recebe arquivos arrastados do Windows |
| Conferência (`dlgLer`): datas | seletor de data | texto `dd/mm/aaaa` | como os outros formulários |
| `lerCupom` em PDF | junta o texto do pdf.js com `textoPdf` (leitura crua das strings do PDF) | só o texto da extração por linha, mais os links das páginas | os goldens de PDF batem; `textoPdf` só servia para achar o link da SEFAZ, que agora vem das anotações do PDF |
| Produtos da NF-e em PDF (DANFE) | só acha o produto quando a linha inteira da tabela sai junta no texto do PDF; senão a nota entra sem itens e sem aviso | lê a tabela pela posição das palavras na folha (`danfe.rs`), com descrição em várias linhas e em todas as páginas; sem nenhum produto, a conferência avisa | defeito relatado pelo usuário em 2026-12-23; cada emissor grava as células numa ordem |
| Gastos das faturas em PDF (luz, água, internet, telefone, cartão) | nunca lê os itens; conta com chave de acesso (modelos 62 e 66) entra como "Outra nota", sem vencimento | lê os valores alinhados na folha que somam o total (`fatura.rs`) e reconhece os modelos 62 e 66 como fatura; sem nenhum gasto, a conferência avisa | defeito relatado pelo usuário em 2026-12-23; não há padrão entre as empresas, mas a soma tem de fechar |
| Letra e maiúsculas | 24 fontes, tamanho e espaço à escolha; `text-transform` do CSS, só no celular | as mesmas 24 e a SUSE, tamanho, espaço e "tudo em maiúsculas" em Configurações › Aparência; o padrão é a Jost 12, tudo em maiúsculas (0.9.8); os PDFs usam sempre a Jost | pedido do André (0.9.6) |
| Consulta à SEFAZ | segue redirecionamento para qualquer endereço | redirecionamento só para `.gov.br` (até 5) | segurança: a lista de permissão valia só para o primeiro endereço |
| `lerCupom`: campos `lida` e `erro` | devolvidos junto dos dados | não devolvidos | a tela não usa `lida`; a falha da SEFAZ aparece como dúvida no total |
| Cor de categoria e de fonte de entrada | seletor de cor do navegador (qualquer cor) | paleta com as 12 cores de `CORES_CAT` (as mesmas que o original dá às novas) | o Slint não tem seletor de cor; uma cor guardada fora da paleta continua valendo |
| Campos de data dos formulários | seletor de data do navegador | texto `dd/mm/aaaa` (também aceita `aaaa-mm-dd`), com aviso se estiver errado | o seletor de data do Slint abre um calendário em janela à parte, mais lento para digitar; pode virar opção depois |
| Cor do selo do banco | seletor de cor | a mesma paleta de `CORES_CAT`, clicando no selo; banco conhecido mantém a cor original dele | como nas categorias |
| Prazo da meta (aplicações e cofrinhos) | `<input type="month">` | texto `mm/aaaa` (também aceita `m/aa` e `aaaa-mm`); guardado como `AAAA-MM`, igual ao original | o Slint não tem seletor de mês |
| Contas a pagar e a receber | duas telas | "Meu Movimento": entradas e saídas do mês numa lista só, por data, com os totais embaixo; as próximas contas e as agrupadas são abas | pedido do André (0.9) |
| Menu | contas a pagar, a receber e comissões em Consultas e em Cadastros; abas com nome | barra lateral verde com sete itens no alto e três embaixo; as telas de cada item são abas no alto; Configurações também em abas | pedido do André (0.9) |
| Cadastros | cada um com um desenho; bancos, cartões, PIX, fornecedores e lojas só se excluíam | uma tabela compacta igual para os dez, com todos os campos editáveis na linha (`src/telas/cadastros.rs`) | pedido de quem usa |
| Data do pagamento (`pagaEm`) | só nas contas com nota | pedida ao pagar (hoje já preenchido) e corrigida em Contas pagas; o extrato usa o dia do lançamento. Quem não tem a data aparece no mês do vencimento, "sem data" | saldos, relatórios e fechamento continuam pelo vencimento, como no original |
| Data do aporte e do resgate | sempre o dia de hoje | campo de data, com hoje já preenchido; data depois de hoje não vale | o valor entra no saldo na hora, e nem todo movimento é lançado no dia |
| Comissões | recebida, entra no saldo do banco | não entram no banco nem no extrato; o dinheiro que cai é "Saque de comissões": mexe no saldo e não conta de novo no mês; data de validação (pode ficar vazia) e data de recebimento (o mês em que conta) | pedido do André |
| Transferência entre contas próprias | a entrada do outro banco conta no mês | as duas pontas viram uma transferência, fora das entradas e saídas | pedido do André |
| Ordem dos cadastros e das listas | a de cadastro | alfabética (menos as abas de Cadastros e Configurações, na ordem que ele pediu); meses, tamanhos e prazos ficam na ordem natural | pedido do André |
| Temas e ícones | 9 temas, cores à escolha, alto contraste e zoom; ícone é um emoji digitado | só claro e escuro, com o verde do app; quadro de ícones de traço, todos verdes (o emoji continua guardado, para o tablet) | pedido do André (0.9) |
| Dashboard | quadros que se escondem e mudam de ordem | um desenho só | pedido do André (0.9; redesenhado na 0.9.6, com "Para fazer hoje") |
| Datas | três formatos à escolha | sempre dd/mm/aaaa | pedido do André (0.9) |
| Selo do banco e cartões | sigla numa cor | só a inicial, num ícone chapado na cor do banco ou da bandeira, também no cartão desenhado | pedido do André: nenhum logo de outra empresa no app |
| Bandeira do cartão | não tem | `bandeira` no cartão (`visa`, `mastercard`, `elo`, `amex`, `hipercard`, `hiper`, `diners`), escolhida ao criar o cartão ou na lista de Cadastros › Cartões | o original guarda o campo sem usar |
| Cofrinhos e aplicações | duas telas para a mesma coisa; "Caixinha" era um tipo à parte | uma lista só, "Aplicações": o cofrinho é um tipo (guardado como "Caixinha"); data de abertura em `extras.abertura` | pedido do André |
| Saldo da aplicação | só muda com aporte e resgate | editável: a diferença entra como rendimento (`extras.rend` no movimento) e não sai da conta do banco | o app antigo, no tablet, ainda desconta o rendimento da conta |
| Saldos do mês | começo e fim digitados; a diferença para o app era chamada de "rendimento" até em conta corrente | dois quadros (contas: bate ou quanto falta lançar; aplicações: quanto rendeu); só se digita o fim, o começo vem do mês anterior; com o mês em andamento vale o saldo de hoje, guardado à parte (`extras.parcial` e `extras.em`) | pedido do André |
| Lembrete dos saldos | aviso no Dashboard | também uma janela para digitar na hora, ao entrar do dia 1º ao 5 | pedido do André |
| Transferir | só aporte e resgate na tela da aplicação | janela "Transferir" (menu Bancos e extrato): conta ↔ aplicação, conta ↔ conta e aplicação ↔ aplicação, com os dois saldos na mesma gravação | não conta como gasto nem entrada; o rendimento vem do saldo digitado no dia 1º |
| Extratos das contas | só dentro da conciliação | tela própria em Meu Fechamento, por conta e mês, com o saldo de cada linha; o arquivo que passa do último dia preenche o saldo do mês, se estiver vazio | pedido do André |
| Aporte vindo do extrato | a conta criada fica sem categoria | ganha "Aporte de aplicação" (criada na primeira vez) ou a categoria já aprendida; também as que já estavam sem | pedido do André |
| Dashboard: números | entradas, saídas e sobra em cima, comparadas em %; o fluxo começa em zero | parte do dinheiro que há nas contas (o último saldo digitado mais o que veio depois): tenho, falta pagar, falta receber e com quanto fecho; comparação em reais; vencimentos só dos próximos 30 dias, com total | pedido do André: "fica negativo" aparecia com dinheiro na conta |
| Espaço entre as linhas | 3, 6 ou 11 px | compacto (padrão), normal ou folgado | pedido do André (0.9.6) |
| Lançamento rápido (favoritos) | Configurações › Lançamentos e botões no Dashboard | vem com essas telas (13e e 13f), não com Contas a pagar | as duas pontas moram nessas telas |
| `cfg.pin`, `cfg.pastaSync` e outros de `CFG_LOCAL` | junto das outras configurações | iguais, mas `pin` não migra | ver "Decisões" do plano: senhas e PIN antigos não migram |
| Dashboard: clicar numa barra, fatia ou mês | abre a tela já filtrada (`cat:`, `plat:`, `loja:`, `mes:`) | só mostra; os avisos de orçamento abrem Contas a pagar sem filtro | os filtros vindos de fora das telas ainda não existem; ficam para a revisão final (16) |
| Dashboard: dicas ao passar o mouse nos gráficos | balão com o valor do dia ou do mês | sem balão; o valor do fim do mês aparece embaixo do fluxo e os números das barras e da rosca ficam escritos ao lado | o Slint não tem balão pronto; nenhum número fica só no balão |
| Dashboard: arrumação | blocos em grade que se ajusta à largura; "Perfil: X ·" antes da data | ordem fixa no Resumo (avisos, indicadores, números, fluxo + próximos, rosca + 6 meses), como a grade do original no notebook; em Detalhes os quadros seguem `painelOrdem`; sem o prefixo do perfil | o original também só usa `painelOrdem` no celular; "🧩 Blocos" esconde e mostra os quadros |
| Dashboard: botões dos favoritos (lançamento rápido) | na barra do Dashboard | ainda não | vêm junto com Configurações › Lançamentos (13f) |
| Configurações: opções guardadas que ainda não mudam nada | cada opção age na hora | estas já aparecem e são guardadas, mas o Rust ainda não as lê: `semFundo`, `centavos`, `arredondar`, `continuarCad`, `esconderPagas`, `esconderCatsVazias`, `confirmarExcluir`, `ocultarAoSair` | as outras, nas partes seguintes do 13f e na revisão final (16) |
| Backup: pasta padrão | `Documentos/Minhas Contas/backups` | `Documentos/Fechou a Conta/backups` (com `FC_DADOS`, `<FC_DADOS>/backups`) | os `.fcbak` cifrados não se misturam com os JSON do app antigo |
| Restaurar backup | escolhe o JSON, troca os dados do perfil aberto e recarrega | escolhe o `.fcbak` (em Configurações ou na tela de entrada, até sem perfil criado), fecha o perfil, restaura e volta à entrada; entra com a senha que o perfil tinha no dia do backup | o `.fcbak` leva o banco cifrado com as chaves da época; os dados de antes vão para `.substituidos/<perfil>-<data>` em vez de sumir |
| Perfis: renomear | campo "Nome deste perfil" | não tem: o nome do perfil faz parte do cofre (`chaves.json`) e da pasta | para "renomear", crie outro perfil e importe as configurações; ou restaure um backup |
| Perfis: apagar | "Apagar um perfil…" escolhe qualquer perfil da lista | "Apagar este perfil…" só no perfil aberto (entrou com a senha), com duas confirmações e um `.fcbak` antes (sem backup não apaga) | apagar o perfil de outra pessoa sem a senha dela não pode |
| Perfis: criar | campo "Novo perfil" | "Criar outro perfil" leva à tela de criar (nome, senha e pergunta secreta) | perfil novo precisa de senha |
| Recuperar o acesso | pergunta secreta | Segurança › "Recuperar o acesso": trocar a pergunta e ligar ou desligar o Windows Hello | o Hello usa uma chave guardada pelo Windows (no chip de segurança), que só assina com PIN, digital ou rosto |
| Config › Bancos: cor | seletor de cor livre | a paleta de 12 cores de Cadastros › Bancos | o Slint não tem seletor de cor livre; a paleta é a mesma do cadastro |
| Config › Cartões: limite inválido | vira "sem limite" calado | avisa e não muda | é dinheiro: melhor avisar |
| Meu perfil: CPF, CEP e telefone | a máscara entra enquanto digita | a máscara entra ao salvar (CPF 529.982.247-25) | o Slint não deixa mexer no texto durante a digitação sem perder o cursor |
| Meu perfil: data de nascimento | calendário do navegador | campo dd/mm/aaaa; aceita também 8 dígitos (22121980) | o Slint não tem seletor de data |
| Sobre: ajuda | quatro tópicos que abrem e fecham | os quatro tópicos sempre abertos | o Slint não tem `details`; o texto é curto |
| Sobre: código | link para o repositório antigo (contas-simples) | o repositório novo, em texto | o repositório da versão em Rust ainda não existe no GitHub (só com "enviar") |
| Projeção: cartões | a sobra aparece verde ou vermelha no cartão | o cartão mostra o valor sem cor (a tabela logo abaixo pinta a sobra e o saldo negativo) | os cartões são o componente comum das telas de relatório |
| Comparar: escolher os meses | campo de mês do navegador | ◀ ▶ ao lado de cada mês e os dois atalhos | o Slint não tem seletor de mês |
| Comparar: diferença zero | sem cor | verde | a tabela comum pinta a coluna de valor de verde ou vermelho |
| Anual: gráfico | colunas e a linha do acumulado | na tela, só as colunas (o acumulado está na tabela logo abaixo); no PDF, também a linha | o gráfico da tela é o mesmo do Dashboard |
| Anual: mês a mês | fundo mais forte quanto maior o resultado (mapa de calor) | resultado em verde ou vermelho, sem o fundo | simplificação; a etiqueta de melhor e pior mês continua |
| Anual: categorias × meses | valores com "R$" | valores sem "R$" (o título diz "(R$)") | 13 colunas de dinheiro não cabem com o "R$" sem quebrar linha |
| Anual: PDF | imprime a tela | PDF próprio do fc-report (o mesmo conteúdo, montado para papel) | não há "imprimir a tela" no Slint |
| Abrir de novo com o app aberto | abre uma segunda janela | traz para a frente a janela que já está aberta (uma cópia só) | duas cópias gravando o mesmo banco poderiam brigar |
| Abrir com o Windows minimizado | ícone perto do relógio e os avisos continuam chegando | ícone perto do relógio, mas os avisos só começam depois de entrar com a senha | os dados agora ficam trancados pela senha; sem ela o app não tem o que avisar |
| Desenho da tela | navegador do Electron (placa de vídeo) | desenho por software (`SLINT_BACKEND` troca, se um dia precisar) | com a placa de vídeo a janela abriu em branco neste notebook; por software o app ficou igual e leve |
| Notificação do aviso diário | `Notification` do navegador, com o ícone do app | notificação do Windows com o id `com.andre.contassimples.rs` registrado pelo próprio app; clicar abre o Dashboard | o atalho do instalador (passo 15) leva o mesmo id |
| Versão nova | lê o `package.json` do repositório antigo; "Ver" abre a página do repositório | lê a última release do repositório novo (`fechou-a-conta-rs`); "Atualizar" baixa o instalador, confere o tamanho e o SHA-256 publicados, faz um backup, instala e abre de novo; se algo não confere, "Ver" abre a página da release | pedido do André |
| Instalador | `.msi` do electron-builder, publicado a cada envio para a main (`pc-vX.Y.Z`) | `.msi` do WiX por usuário, publicado só ao enviar uma tag `v*` | assim cada versão publicada é uma escolha, e o aviso de versão nova só aparece quando há uma de verdade |
| Tour guiado | destaca cada parte da tela, 9 passos | um quadro por passo (7), sem destacar; Enter não avança | o Slint não tem como apontar para outro componente; passos sem equivalente (abas do menu, gráficos clicáveis) saíram |
| Novidades | lista de todas as versões do app antigo | só as da versão em Rust | as antigas falam de telas do Electron |
| Atalhos de teclado | tabela Ligado / Teclas / O que faz | uma caixa por atalho, "Teclas — o que faz" | mesma informação, menos colunas |
| Exportar para Excel: datas | calendário do navegador | campo dd/mm/aaaa (já vem 1º de janeiro até hoje) | o Slint não tem seletor de data |
| Subcategoria nas listas de categoria | "↳ Nome" | "› Nome" | o ↳ aparecia como um quadrado |
| ⚡ Favorito: valor digitado errado | vira "sem valor" calado | avisa "Valor inválido" | é dinheiro: melhor avisar |
| ⚡ Favoritos no Dashboard | na mesma linha dos botões | numa linha própria logo abaixo | na linha dos botões o texto ficava cortado |
| Sincronização: carregar o arquivo do tablet | sem backup que falhe, carrega igual | sem backup não carrega (avisa) | trocar todos os dados sem cópia não pode |
| Sincronização: ligar | escolhe a pasta | avisa antes que o arquivo fica sem cifra | o resto do app é cifrado |
| "Apagar tudo" e sincronização | mantém pastaBackup, pastaSync e dispositivo | igual (e também o registro do último backup) | — |
| Backup: falha do automático | tenta de novo no próximo intervalo | avisa uma vez e espera 1 hora para tentar de novo | sem aviso repetido a cada 20 s |
| "Apagar todos os dados" | apaga e recarrega a tela de entrada | faz um backup antes (se falhar, pergunta de novo), apaga e continua no perfil, com a mesma senha e o mesmo PIN | o perfil e a senha não são "dados"; a cópia antes evita perda sem volta |
| Configurações › Segurança: esqueci o PIN | apagar os dados do aparelho e restaurar um backup | digitar a senha no campo "PIN atual" para trocar ou tirar o PIN (o cadeado já oferece "entrar com a senha") | a senha é a chave dos dados; apagar tudo por causa do PIN não faz sentido aqui |
| Textos sobre o PIN | "o app pede o PIN ao abrir e depois de 15 minutos" | "o app trava e pede o PIN depois de N minutos sem uso" (N vem de "Bloquear com o PIN depois de") | ao abrir, o app novo já pede a senha |
| Configurações: "Voltar ao padrão desta seção" | `↺` no botão e no aviso | `🔄` | o `↺` aparece como um quadrado na fonte do app |

## Defeitos do original encontrados pelo oráculo (corrigir no Rust e registrar acima)

- `parseCupomTexto` sobre `texto-cupom.txt`: o primeiro item absorve as linhas de cabeçalho ("CAMPINAS SP Documento Auxiliar… ARROZ 5KG") e o segundo item (CARNE PATINHO, com quantidade decimal) se perde. **Corrigido no passo 6** (tabela acima).

## O que a migração do app antigo não traz

- **Anexos** (fotos, PDFs e XMLs das notas): ficam no IndexedDB do Electron e não entram em nenhum backup do original. A conta vem com a lista `anexos` (nome e tipo), mas sem o arquivo.
- **Usuários, senhas e PIN**: só existem no `localStorage` do aparelho. No app novo cada perfil importado ganha uma senha nova na importação (passo 12b).
- **Chaves deste aparelho** (`CFG_LOCAL`: pasta de sincronização, último backup, histórico…): descartadas; o app novo gera um `dispositivo` próprio.
- **"Meu perfil" vazio**: o original cria `eu: [{}]` só na memória; o backup grava `[{}]` e o `localStorage`, `[]`. Os dois importam igual, exceto por esse item vazio.
