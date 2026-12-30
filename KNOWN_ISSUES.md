# Problemas conhecidos

## Do FilmCraft original
- Position anda sempre em linha reta entre keyframes; a interpolação só muda o ritmo.
- As alças dos gráficos só ajustam influência, não velocidade: não há overshoot.
- Motion blur do efeito Transform usa sempre 7 amostras e roda na CPU.
- O servidor MCP não é limitado a pastas (upstream #4289).
- `docs/ui-parity.md` diz que faltam alças de transformação no Program, mas o código existe (`transform_handles.rs`).

## Da nossa versão
- Curvas nativas e trajetos curvos não vão para FCPXML, XML, EDL etc.: lá sai a suavização simples. Salvar o projeto no FilmCraft oficial também os apaga.
- Motion Blur roda na CPU nos quadros em que o clipe se move (parado, continua na GPU). Segue a animação do clipe (Movimento) e das camadas de texto/forma; não segue efeitos animados nem camadas de ajuste, e ignora máscaras do efeito.
- As alças do editor do painel Movimento não aparecem com Espelhar ligado nem em Salto, Elástico e Mola, que têm controles próprios.
- Testes de interface neste Windows em português: rode com `FILMCRAFT_LANG=en-US` (os textos esperados são em inglês). Mesmo assim 5 testes de `transitions_ui` falham porque o Windows usa vírgula decimal e eles digitam ponto; com vírgula, passam. Não é defeito do programa.
- O PhotoMesa não se atualiza sozinho: o atualizador original instalaria o FilmCraft oficial por cima.
- Só os textos em português do próprio programa dizem PhotoMesa; links, formato de projeto e outros idiomas continuam FilmCraft.
- O executável ainda se chama `filmcraft.exe` por dentro; a cópia entregue é renomeada.
- Assistente IA: não vê a imagem nem ouve o som; responde e edita só com base na estrutura da edição. Não sabe, por exemplo, onde uma cena muda ou onde há silêncio. O resumo é enviado em cada pergunta.
- Assistente IA: busca na web e criação de subagentes não são cobertas pelas regras de negação do `agy`; quem as interrompe é a terceira trava, no primeiro passo. O `agy` pode já ter iniciado esse passo quando é encerrado.
- Painel solto em janela própria: a correção do Espaço vale só para a janela principal.
- Excluir e fechar lacuna em um espaço vazio selecionado continua recusando quando outra faixa tem clipe no caminho.
- Excluir e fechar lacuna, com outro clipe no mesmo horário em outra faixa, move só a faixa do clipe excluído: o que vem depois nela sai de sincronia com as outras. Sem nada no caminho, todas as faixas sincronizadas andam juntas, como no original.
- Rastreamento: segue posição, tamanho e rotação. Perspectiva (tela ou placa girando em profundidade) fica para a fase 5.
- Rastreamento: precisa de detalhe dentro da região. Parede lisa, céu ou objeto totalmente borrado são recusados. Em movimento muito brusco só a posição é recuperada.
- Rastreamento: o objeto pode sumir por até 1,5 s; mais que isso, para e avisa. Enquanto está coberto, a posição é estimada (linha reta) e o quadro fica marcado como duvidoso. Correção: ir ao quadro, arrastar a região e rastrear de novo.
- Rastreamento em jogos: objetos iguais lado a lado (várias plantas do mesmo tipo) podem confundir quando o objeto fica coberto por muito tempo. A região deve ser desenhada em um quadro em que nada passa na frente do objeto.
- Cada rastreador vale para um clipe: se a gravação foi cortada em pedaços, cada pedaço precisa do seu.
- Rastreamento longo quadro a quadro acumula um pequeno desvio; a correção manual resolve.
- Vincular grava keyframes no lugar dos que a propriedade já tinha, e só no trecho rastreado que está na linha do tempo. Esticar o clipe depois exige vincular (ou esconder) de novo.
- Só clipes com arquivo de vídeo são rastreados; imagens (não se movem), sequências aninhadas, textos e quadros congelados não.
- Discord: a atividade ainda não foi vista funcionando no perfil; falta o Application ID do usuário.
- As barras de zoom dos monitores e de Controles de efeito têm o mesmo defeito de clique da biblioteca quando ficam no tamanho mínimo; só a da linha do tempo foi corrigida.
- Seleção com retângulo segurando Ctrl (inverter): só vale para as faixas visíveis. Legendas em faixas fora da tela também não entram.
- O instalador e o programa não têm assinatura digital: o SmartScreen do Windows avisa na primeira vez.
- Shift+= (expandir faixas) só funciona com outro painel em foco; na linha do tempo, a biblioteca lê "+" como zoom.
