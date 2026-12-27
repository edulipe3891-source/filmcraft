# Problemas conhecidos

## Do FilmCraft original
- Position anda sempre em linha reta entre keyframes; a interpolação só muda o ritmo.
- As alças dos gráficos só ajustam influência, não velocidade: não há overshoot.
- Motion blur do efeito Transform usa sempre 7 amostras e roda na CPU.
- O servidor MCP não é limitado a pastas (upstream #4289).
- `docs/ui-parity.md` diz que faltam alças de transformação no Program, mas o código existe (`transform_handles.rs`).

## Da nossa versão
- Nenhuma alteração de código ainda.
