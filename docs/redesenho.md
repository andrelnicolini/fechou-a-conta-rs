# Redesenho do visual e da recuperação de acesso (decidido com o André em 22/12/2026)

Respostas dadas no app, uma a uma. Serve de lista do que fazer; marcar `(feito)` ao terminar cada linha.

## Recuperar o acesso (sem código de recuperação) (feito)

- Dois jeitos: **Windows Hello** (PIN, digital ou rosto; só neste computador) e **pergunta secreta** (como no app antigo).
- Windows Hello com chave guardada pelo Hello (KeyCredentialManager, chave no TPM): a assinatura de um desafio fixo abre a cópia da chave do banco. Sem Hello ligado no Windows, o app oferece só a pergunta. (O André vai ligar o PIN do Windows.)
- Perfis e backups que usam o código: na próxima entrada com a senha, o app pede a pergunta secreta e liga o Hello; o código antigo deixa de valer.

## Layout e menus

- Barra fina em cima, como no app antigo: logo, abas só com ícone, que abrem o nome ao passar o mouse (Dashboard, A pagar, A receber, Consultas, Movimento, Relatórios | Notas fiscais), mês com ◀ ▶, ocultar valores, foto e nome do perfil, e ícones de Buscar, Cadastros, Sobre e Configurações. Cadastros só tem o que se cadastra uma vez; lançamentos ficam nas abas.
- Menu lateral estreito, só com as telas da aba escolhida; some no Dashboard e no Sobre.
- Cadastros: uma tabela só para os dez, o mais compacta possível (a densidade das outras listas não vale aqui). Clicar no texto edita; sair do campo ou Enter grava, Esc desiste. O botão verde abre a janela de cadastrar; a tela abre na lista.
- Configurações: seções no menu lateral, separadas por grupo, com busca em cima (as abas no topo ocupavam 3 linhas e foram trocadas a pedido do André). Dentro da seção: um só quadro, linhas baixas numa coluna estreita e chaves de liga/desliga.
- Botão redondo flutuante no canto inferior direito para lançar uma conta, só no Dashboard (nas outras telas cobria o fim das tabelas).

## Ícones

- Ícones de traço do app antigo (Lucide) no app inteiro, no lugar dos emojis: menus, abas, títulos, botões, quadros.
- Duas cores, como no antigo: traço na cor do texto e preenchimento suave (22%) na cor de destaque.
- Emojis sem ícone correspondente (avatares, setas de texto) continuam como estão.

## Aparência

- Tema automático (segue o Windows). Fundo escuro azul bem escuro (atual). Menu e barra no verde degradê (atual).
- Fonte Inter. Mais compacto. Quadros e botões mais limpos e planos, cantos pouco arredondados (6 px).
- Títulos de telas e quadros mais fortes. Animações suaves e rápidas.
- Valores em dinheiro em negrito e com cor (a pagar vermelho, recebido verde).
- Listas em cartões separados. Situação das contas com faixa colorida na esquerda e etiqueta (Vencida, Hoje, Paga, Em aberto).
- Dashboard: fileira de cartões com números grandes em cima, a partir do dinheiro que há nas contas (Tenho hoje, Falta pagar, Falta receber, Fecho o mês com). Embaixo, menor, "No mês": entradas, saídas, sobra e renda comprometida, comparadas em reais. O gráfico começa no saldo do dia 1º e só avisa quando o dinheiro acaba de verdade. Próximos vencimentos: 30 dias, com total.
- Listas com as linhas bem juntas; Contas pagas tem o total no fim da lista.
- Saldos do mês: conferência em dois quadros (contas e aplicações). Só se digita um saldo por mês; não bateu, o botão "Ver o extrato" leva ao extrato da conta.
- Do dia 1º ao 5, uma janela pede os saldos do fim do mês; pode ficar para depois.
- Gráficos em tons da cor de destaque, menos a rosca de categorias, que usa a cor de cada categoria.
- O app é usado sempre em tela inteira e abre maximizado; na janela estreita as tabelas largas rolam para o lado.
- Lista vazia: só uma frase.
- Avisos rápidos embaixo no centro (atual). Tela de entrada fica como está.

## Botões e formulários

- Principal na cor de destaque escolhida. Secundários com contorno fino. Excluir é só o ícone de lixeira, vermelho ao passar o mouse.
- Ações dos cartões (pagar, editar, excluir) aparecem ao passar o mouse.
- Cadastrar e editar numa janela no meio da tela, com fundo escurecido.
- Excluir pergunta antes (atual).
- Filtros em fileira de botões (chips).
- Calendário ao clicar na data; R$ formatando enquanto digita; erros embaixo do campo; Enter vai para o próximo campo e salva no último.
- Dicas ao parar o mouse; atalho escrito no botão em letra menor; frases de ajuda nos formulários (já existem).

## Ícone perto do relógio e Menu Iniciar

- Ícone de uma cor só (o recibo, branco). Nome "Fechou a Conta!".
- Menu: Abrir, Lançar conta a pagar, Ver o aviso do dia, Fazer backup agora, Abrir com o Windows (marcar), Sair; com ícones.
- O `.exe` com o ícone do app embutido. Pasta "Fechou a Conta!" no Menu Iniciar com o app e o desinstalar.
