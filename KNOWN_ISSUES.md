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
