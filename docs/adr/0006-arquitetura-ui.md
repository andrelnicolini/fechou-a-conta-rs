# ADR 0006 — Arquitetura da interface (Slint)

**Situação:** aceita (2026-12-22)

**Contexto.** Os passos 12b, 12c, 13a–13g e 14 preenchem telas em paralelo. Cada um precisa mexer só nos seus arquivos, sem disputar `main.rs`, o registro de telas ou a janela principal.

**Decisão.**

- **Estado:** `AppEstado` (`app/src/estado.rs`) guarda `Dados` em memória e a navegação (tela, vista, mês, modo discreto, filtros lembrados em `cfg.filtros`). É compartilhado como `Rc<RefCell<…>>` (`Estado`) e só é tocado na thread da interface. Não depende de Slint e é testado sem janela.
- **Registro:** `app/src/registro.rs` lista as 24 telas (as 22 de `docs/legado/telas.md`, "Aplicações e cofrinhos" e "Contas pagas"), o menu do notebook na ordem do HTML do original (5 grupos; `menuOrdem`, `menuOcultos` e `menuCurto` só valiam no celular), a busca rápida e os atalhos (`ATALHOS`, com `atalhosOff`).
- **Uma pasta por tela:** `app/ui/telas/<tela>.slint` (componente `Tela<Nome>` com a propriedade `vis`) e `app/src/telas/<tela>.rs` (`pub fn ligar(ui, estado)`). `ui/telas.slint` e `src/telas/mod.rs` são gerados por `tools/gerar-telas.py` a partir do registro; um passo 13 só edita os dois arquivos da sua tela.
- **Comandos:** a interface chama callbacks (`ir-para`, `mudar-mes`, `tecla`, `buscar`…), que o Rust trata e devolve como propriedades e `VecModel`.
- **IO:** trabalho pesado vai por `trabalho::em_segundo_plano(tarefa, depois)`, que roda a tarefa numa thread e devolve o resultado com `slint::invoke_from_event_loop`.
- **Serviços comuns** (`servicos.rs`): `avisar` (toast de 3,5 s), `confirmar(texto, sim)` e `tocar(som)`; o som fica vazio até o 12c.
- **Sistema** (`sistema/mod.rs`): bandeja, abrir com o Windows, notificações, uma instância só e `--minimizado`. A interface já é chamada pelo `main.rs`; o passo 14 preenche.
- **Tema:** o global `Tema` (`ui/tema.slint`) tem as cores do tema claro padrão do original, fonte e tamanho; o 12c liga às Configurações.

**Consequências.** Uma tela nova pede registro + `python tools/gerar-telas.py app` (que não sobrescreve telas já existentes). Paridade visual exata com o HTML não é meta (ADR 0001); a janela foi conferida por captura de tela.
