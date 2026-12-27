# Roadmap — PhotoMesa (edição personalizada do FilmCraft)

Base: `storytold/filmcraft`, commit `4ef95a73`. Estados: concluído · em andamento · planejado.

| Fase | Conteúdo | Estado |
|---|---|---|
| 0 | Análise da arquitetura | concluído |
| 1 | Ambiente, compilação e testes do original | concluído (o usuário pediu que o teste fosse feito por ele) |
| 2 | Curvas nativas, padrão de keyframe novo, painel Motion, editor de curvas | concluído |
| 3 | Biblioteca completa de presets, importar/exportar, Motion Blur | concluído |
| 4 | Motion Tracking 2D: painel, vínculo, confiança, suavização, correção | implementado; aguardando o teste do usuário |
| 5 | Tracking planar, múltiplos rastreadores, recuperação após perda | planejado |
| 6 | Provedor de IA modular, Antigravity CLI, isolamento, painel de conversa | concluído (testado pelo usuário) |
| 7 | Assistente contextual e base de conhecimento distribuível | planejado |
| 8 | Orientação visual, vigia de clique, "assistir junto" | planejado |
| 9 | Edição por IA com Aplicar / Cancelar / Desfazer | planejado |
| 10 | Otimização, testes, correções | planejado |

Fora das fases: atividade no Discord, implementada; só aparece depois que o usuário criar o aplicativo dele e colar o Application ID.

Futuro: rastreamento de câmera 3D.

## Decisões do usuário (2026-12-27)

- Nome do programa: **PhotoMesa**, com ícone próprio, para distinguir do FilmCraft oficial.
- Deixar sempre um projeto de exemplos pronto para dar play.
- Curvas gravadas como **curva nativa** (2 keyframes, editável), não como vários keyframes.
- Interpolação de keyframes novos **configurável, começando em Smooth**. Projetos antigos não mudam.
- Rastrear de tudo, principalmente o que passa na frente da câmera durante a gravação: rosto/cabeça, placas/censura, superfícies planas, movimento rápido.
- Conta **Google AI Pro**. Por enquanto só Gemini.
- O usuário tem uma API paga de outra IA, reservada a um servidor. Só pode ser usada quando o Gemini estiver esgotado **e** depois de ele apertar um botão. Nunca ativar automaticamente.
- Código: fork no GitHub do usuário (público).
- Parar ao fim de cada fase e avisar o usuário.
- Ideia nova, "assistir junto": o Gemini acompanha o vídeo (quadros e áudio) e comenta ou pergunta conforme o pedido.
- Ideia nova, vigia de clique: a IA destaca um botão e já deixa pronta a resposta para quando o usuário clicar; se ele fizer outra coisa, espera ou se desativa sem consumir.
- E-mail dos commits: o pessoal do usuário, já configurado no Git; ele sabe que ficará público.
- Fork criado pelo GitHub CLI (`gh`), com login feito por ele no navegador.
- Gemini **desligado por padrão**; o usuário liga. Ajuda desejada: ensinar passo a passo, opinar sobre a edição, achar problemas, sugerir ideias.
- Ordem alterada: Gemini (fase 6) antes do tracking (fases 4 e 5).
- Com o assistente ligado, podem ir ao Gemini sem perguntar toda vez: estrutura da edição, textos do vídeo, nomes dos arquivos (sem a pasta) e configurações do programa. Imagens, áudio e tela: sempre com autorização.
- IA paga de reserva: a decidir depois; por enquanto só o encaixe.
- Ícone: coruja com fundo verde-azulado, sem o selo laranja.
- Instalação do Antigravity CLI autorizada; o login é feito pelo usuário.
- **Botão único de participação:** ligado, o Gemini pode comentar por iniciativa própria; desligado, só responde quando perguntado.
- Discord: frase "Editando um vídeo", com o tempo de programa aberto e o que está fazendo (editando, exportando, parado). Nunca o nome do projeto. O verbo ("Jogando") é do Discord e não muda.
