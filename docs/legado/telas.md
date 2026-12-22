# Telas e funções transversais → passo dono

23 telas (`data-view`; a lista original tinha 22 e esquecia "Aplicações e cofrinhos"), 9 diálogos e 3 painéis laterais do `reference/index.html`.

| Tela / função | O que tem | Passo |
|---|---|---|
| `painel` | Dashboard: blocos configuráveis (`painelOrdem`, `painelOcultos`), abas Resumo/Detalhes, avisos, rosca "para onde vai cada R$ 100" | 13e (feito) |
| `contas` | Contas a pagar: filtros, marcar paga (com desconto), várias de uma vez, painel lateral da conta | 13a (feito) |
| `receb` | Contas a receber / entradas do mês | 13a (feito) |
| `entradas` | Fontes de entrada (plats), lembrete por dia | 13a (feito; o aviso "Lançar Salário de …" aparece no dashboard, 13e) |
| `categorias` | Categorias e subcategorias (`paiId`), cor, ícone, orçamento | 13a (feito; como no original, a subcategoria só aparece nas listas de escolha com "↳", sem tela para criar) |
| `comissoes` | Vendas e comissões (viram entradas) | 13a (feito) |
| `cartoes` | Cartões, faturas, compras parceladas, limite usado | 13b (feito) |
| `bancos` | Contas bancárias, saldo calculado × real, rendimentos (encerrar fica em Configurações › Bancos, 13f) | 13b (feito) |
| `pix` | Chaves PIX minhas e de favorecidos (`favs`) | 13b (feito) |
| `aplic` | Aplicações e cofrinhos (`data-view="aplic cofrinhos"`): saldos, aportes e resgates | 13b (feito) |
| `notas` | Notas fiscais: leitor único (XML, PDF, foto + OCR), conferência (`dlgLer`), painel lateral editável (`notaPainel`) | 13c (feito) |
| `lojas` | Estabelecimentos ("onde gastei") | 13c (feito) |
| `gastos` | Gastos por produto ("com o que gastei", `prodPainel`; o `itemPainel` é o painel de conta, feito no 13a) | 13c (feito) |
| `extrato` | Importar OFX/CSV, conciliação, saldo banco × app (sem arrastar o arquivo: o botão abre o diálogo do Windows) | 13d (feito) |
| `saldos` | Saldos do fim do mês por banco e aplicação (o "Novo cofrinho" rápido desta tela só existe no celular; no notebook fica em Aplicações) | 13d (feito) |
| `relatorio` | Relatório do mês, PDF, CSV | 13e (feito) |
| `anual` | Relatório anual e PDF | 13g (feita): ◀ ano ▶, cartões, gráfico de colunas dos 12 meses, mês a mês com melhor e pior mês, categorias × meses, fontes, lojas e o PDF do fc-report |
| `comparar` | Comparar meses | 13g (feita): mês A e B com ◀ ▶, "Mês anterior × atual", "Mesmo mês do ano passado", cartões e as tabelas por categoria e por loja com diferença e variação |
| `projecao` | Projeção dos próximos meses | 13g (feita): cartões (saldo de hoje, sobra de cada mês e o aviso do pior mês), mês a mês e as 10 maiores saídas |
| `fechamento` | Fechamento do mês | 13g (feita): os 6 passos com o que falta, quantos estão em dia, os atalhos para cada tela ("Ver em aberto" já filtra as contas), marcar e reabrir o mês e o PDF do fechamento |
| `motivos` | Motivos de desconto | 13g (feita): adicionar, renomear no próprio campo (Enter ou ao sair), excluir com confirmação, quantas contas usam cada um e voltar aos 4 padrão |
| `config` | Configurações: Meu perfil (ViaCEP), Dashboard, Menu, Banco padrão por categoria, Lançamento rápido, Relatórios, Comportamento, Perfis e usuários, Backup, Sincronização, Aparência (9 temas, 24 fontes), exportar/importar configurações, "Apagar tudo" | 13f, parte 1 (feita): as 17 seções à esquerda, "Voltar ao padrão desta seção" com Desfazer e as opções simples da tabela `OPC`; Aparência com Cores e fonte e os quadros do Dashboard. Parte 2 (feita): Segurança (trocar a senha, PIN, bloquear agora, sair). Parte 3 (feita): Backup e dados (backup `.fcbak` automático e na hora, pasta, JSON legível, o que está guardado, modo demonstração, apagar tudo). Parte 3b (feita): restaurar um `.fcbak` (aqui e na tela de entrada). Parte 4 (feita): Perfis e privacidade (trocar, criar e apagar perfil; levar as configurações) e o código de recuperação novo em Segurança. Parte 5 (feita): Sincronização com o tablet (pasta, ao entrar, "Sincronizar agora", gravar 3 s depois de cada mudança, conflito, histórico). Parte 6 (feita): Lançamentos (banco padrão por categoria e ⚡ favoritos, com os botões no Dashboard). Parte 7 (feita): Listas e telas (colunas visíveis nas contas e nas entradas). Parte 8 (feita): Bancos e cartões (ordem, cor, encerrado; banco e limite de cada cartão). Parte 9 (feita): Categorias e entradas (subcategorias, regras aprendidas, lembrete das entradas fixas). Parte 10 (feita): Relatórios e planilhas (partes do PDF, pasta e o relatório automático ao entrar, exportar CSV). Parte 11 (feita): Atalhos de teclado (ligar e desligar cada um). Parte 12 (feita): App e ajuda (tour guiado, novidades da versão, também sozinhas na primeira entrada de uma versão nova, e mostrar de novo os avisos dispensados; procurar versão nova e abrir com o Windows ficam no passo 14). Parte 13a (feita): Meu perfil, foto ou avatar (também ao lado da saudação no Dashboard) e dados pessoais. Parte 13b (feita): endereços (o CEP preenche rua, bairro, cidade e UF pelo ViaCEP), telefones e e-mails, contatos de emergência e redes, em cartões com principal, copiar, editar e excluir |
| `sobre` | Sobre, ajuda e novidades | 13f (feita): versão, onde ficam os dados, backups, lançamentos, ajuda (com o texto adaptado à versão em Rust: senha, código de recuperação, OCR do Windows) e desenvolvedor, com o crédito ao plano e o selo do Slint |
| Tela de acesso (`#acesso`), PIN (`#cadeado`), primeira execução, modo demo | login PBKDF2, pergunta secreta, bloqueio por inatividade; "Vamos começar? São 3 passos" | 12b (feito) |
| `dlgSemana` | Resumo da semana | 14 |
| `dlgBlocos` | Organizar o dashboard | 13e |
| `dlgNovidades` | Novidades da versão | 13f |
| `dlgCad` | Cadastro rápido (genérico) | 12a |
| `dlgBusca` | Busca rápida Ctrl+K em todo o app | 12a |
| `dlgValor` | Pedir valor (cupom sem total) | 13c |
| `dlgPagar` | Pagar com desconto, chaves PIX do favorecido | 13a (feito) |
| `dlgLer` | Conferência de documentos lidos | 13c |
| `dlgConta` | Editar conta / documento | 13a (feito) |
| Atalhos de teclado (`ATALHOS`, `atalhosOff`) | | 12a |
| Sons, toasts, menosAnim, discreto (esconder valores) | | toasts e discreto: 12a; menosAnim: 12c (`Tema.menos-anim`, as telas do 13 respeitam); sons: 14 |
| Filtros lembrados (`restaurarFiltros`) | | 12a |
| Tour guiado | | 13f (precisa das telas prontas para apontar) |
| PDF da tela atual (`imprimir`), PDF caprichado | | 11 |
| Bandeja, abrir com o Windows, notificações, verificação de versão | | 14 |
