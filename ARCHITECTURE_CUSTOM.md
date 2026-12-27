# Arquitetura das funcionalidades personalizadas

Mapa do original: `docs/architecture.md`. Aqui ficam só os pontos de encaixe e as decisões nossas. Tudo abaixo é **projeto**, salvo indicação de implementado.

## Pontos de encaixe no código original

| Assunto | Onde |
|---|---|
| Keyframes e easing | `crates/project/src/keyframe.rs` (`Param::value_at`, `scalar_at`, `ease`) |
| Comandos de keyframe | `crates/engine/src/commands.rs` (`effects.*`, `keyframe_op`), `keyframe_move.rs` (vários de uma vez) |
| Gráficos de valor/velocidade | `crates/ui-egui/src/panels/effect_controls/graphs.rs` |
| Trajeto na tela | `crates/ui-egui/src/panels/motion_path.rs` (supõe trechos retos) |
| Posição/escala/rotação no render | `motion_matrix` em `crates/render/src/lib.rs`; plano de GPU em `plan.rs` |
| Motion blur existente | `transform_fx` e `motion_blurred` em `crates/render/src/vfx/distort.rs` (7 amostras, CPU) |
| Rastreador | `crates/render/src/track.rs` (Shi–Tomasi, Lucas–Kanade piramidal, RANSAC); job em `crates/engine/src/masks.rs` |
| Painéis | `PanelKind` em `crates/ui-egui/src/dock.rs`, despacho em `panels.rs` |
| IDs da interface | `Registry` em `crates/ui-egui/src/automation.rs` |
| Desfazer | `History` em `crates/engine/src/lib.rs`: cópias do projeto inteiro |
| MCP / controle | `crates/automation`, `crates/ui-egui/src/control.rs`, `agents.rs` |

## Curvas (fase 2)

- Campo opcional novo em `Keyframe` descreve a curva do trecho que sai dele (Bézier com alças livres ou função paramétrica: bounce, elastic, spring). `interp` recebe um equivalente simples, usado pelo FilmCraft oficial, que ignora o campo novo e o perde se salvar.
- `value_at` e `scalar_at` precisam usar a mesma função de easing: áudio e vídeo não podem divergir.
- Position é sempre reta entre keyframes hoje. Trajeto curvo é um segundo campo opcional (tangentes espaciais), independente do ritmo.
- Curvas com overshoot passam dos valores dos keyframes: limitar opacidade e outros parâmetros à faixa válida.

## Motion blur (fase 3)

Amostrar `motion_matrix` em vários instantes do obturador, por elemento, no caminho de GPU e de CPU. Preview com menos amostras; exportação com o valor configurado.

## Tracking (fases 4 e 5)

- Reaproveitar `track.rs`. Confiança a partir de pontos rastreados, inliers e erro ida-e-volta. Planar: homografia, com Corner Pin como destino.
- Dados de tracking compartilhados (`Arc`) para não multiplicar memória no histórico de desfazer.

## IA (fases 6 a 9)

- Interface `Provider`; primeiro provedor = processo filho do `agy` oficial com `--output-format stream-json`. Nunca ler nem extrair o token OAuth.
- A IA não executa comandos: propõe comandos de uma lista permitida, o FilmCraft valida, mostra a prévia e só executa após "Aplicar" (um único passo de desfazer).
- MCP próprio, restrito à lista. Não usar o MCP existente: ele expõe todos os comandos e não é limitado a pastas.
- Isolamento: pasta de trabalho vazia, regras de negação e sandbox do Windows. **Condição de entrega:** testes provando que leitura de arquivo pessoal e execução de comando falham. Sem isso, o provedor fica desativado.
- Vigia de clique: feito localmente pelo `Registry`, sem captura de tela e sem gastar cota. As respostas de cada passo vêm prontas junto com o tutorial.
- Assistir junto: a entrada headless documentada do `agy` só aceita texto. Testar se um MCP próprio pode devolver imagens; se não, enviar transcrição e descrição local, e informar a limitação.
