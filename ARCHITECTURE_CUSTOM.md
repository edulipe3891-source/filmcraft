# Arquitetura das funcionalidades personalizadas

Mapa do original: `docs/architecture.md`. Aqui ficam só os pontos de encaixe e as decisões nossas. Tudo abaixo é **projeto**, salvo indicação de implementado.

## Pontos de encaixe no código original

| Assunto | Onde |
|---|---|
| Keyframes e easing | `crates/project/src/keyframe.rs` (`Param::value_at`, `scalar_at`, `ease`) |
| Comandos de keyframe | `crates/engine/src/commands.rs` (`effects.*`, `keyframe_op`), `keyframe_move.rs` (vários de uma vez) |
| Gráficos de valor/velocidade | `crates/ui-egui/src/panels/effect_controls/graphs.rs` |
| Trajeto na tela | `crates/ui-egui/src/panels/motion_path.rs` (trechos retos no original; curvos quando há `path`) |
| Posição/escala/rotação no render | `motion_matrix` em `crates/render/src/lib.rs`; plano de GPU em `plan.rs` |
| Motion blur existente | `transform_fx` e `motion_blurred` em `crates/render/src/vfx/distort.rs` (7 amostras, CPU) |
| Rastreador | `crates/render/src/track.rs` (Shi–Tomasi, Lucas–Kanade piramidal, RANSAC); job em `crates/engine/src/masks.rs` |
| Painéis | `PanelKind` em `crates/ui-egui/src/dock.rs`, despacho em `panels.rs` |
| IDs da interface | `Registry` em `crates/ui-egui/src/automation.rs` |
| Desfazer | `History` em `crates/engine/src/lib.rs`: cópias do projeto inteiro |
| MCP / controle | `crates/automation`, `crates/ui-egui/src/control.rs`, `agents.rs` |

## Curvas (fase 2) — implementado

- Modelo: `crates/project/src/motion_curve.rs`. `MotionCurve` (Bézier, Bounce, Elastic, Spring, com intensidade, inverter e espelhar) e `MotionPath` (alças do trajeto, andado por distância). `Keyframe` ganhou `curve` e `path`, opcionais; o original os ignora e toca `interp`.
- `ease()` em `keyframe.rs` usa a curva antes da interpolação simples: áudio e vídeo passam pela mesma função. Escolher Linear, Hold etc. apaga a curva (`set_interpolation`).
- Comandos `motion.*`: `crates/engine/src/motion.rs`. Biblioteca do usuário em `motion-curves.json`, na pasta de dados. Sem pasta de dados (testes, engine puro) o keyframe novo continua Linear.
- Painel: `crates/ui-egui/src/panels/motion.rs` (`PanelKind::Motion`). O editor segue a curva da seleção; todo ajuste é `motion.apply` com `merge`, um passo de desfazer por gesto.
- Trajeto curvo no monitor: `panels/motion_path.rs`.

## Motion blur (fase 3) — implementado

Efeito `motion_blur` (Blur & Sharpen), um por clipe. `crates/render/src/motion_blur.rs` calcula os instantes do obturador e faz a média, em luz linear, das posições de `motion_matrix`; `item_layer_ex` chama. Gráficos são redesenhados em cada instante, então camadas animadas também borram. `RenderOptions::final_quality` (exportação e quadro exportado) usa as amostras de exportação; o resto usa as da prévia. Fora de `GPU_EFFECTS`: `gpu_chain` manda para a CPU só os quadros em que o clipe se move.

## Nome e ícone

`os_window.rs` (nome e `APP_ID`), `framework.rs`, `apps/filmcraft/build.rs`, `assets/app-icon/photomesa*`. O atualizador é desligado em `apps/filmcraft/src/main.rs`. Nomes de crates, formato `.fcproj` e variáveis `FILMCRAFT_*` não mudam, para facilitar o merge.

## Espaço e Excluir e fechar lacuna
- `app/pointer_space.rs`: plugin do egui registrado depois do runtime. O framework deixa o teclado no último item clicado, e lá o Espaço ativava esse item. Se o foco veio do mouse, o plugin solta o foco enquanto o Espaço está apertado, para o atalho rodar, e o devolve depois. Se veio do Tab, o Espaço continua sendo do controle. Só age no modo Editar, sem diálogo aberto e fora de campos de texto.
- `app/timeline_travel.rs`: plugin do egui registrado depois do runtime, como o do Espaço. Ajusta a entrada antes de a biblioteca ler: roda sobre a régua vira rolagem no tempo (quando a preferência é rolar o tempo) e o ponteiro sobre a barra de zoom no tamanho mínimo vai para o meio da área que a biblioteca de fato clica. As medidas (16 e 40 pontos) são as da biblioteca; um teste avisa se mudarem.
- `edit.rippleDelete` aceita `others: "cut" | "keep"` (`ripple_delete_items_with`, no crate `edit`). Sem ele, recusa como no original. Menu e atalho passam `keep` (`menus.rs`), sem perguntar; CLI e IA escolhem.

## Rastreamento 2D (fase 4) — implementado
- Dados: `crates/project/src/tracker.rs`. `TrackItem.trackers` (campo opcional; o original o ignora e o apaga ao salvar). Medidas por quadro da mídia, em pixels do clipe: centro, tamanho, rotação, confiança, manual. Suavização e correção manual são calculadas ali; suavizar não altera as medidas.
- Um passo: `crates/render/src/follow.rs`. Usa `track.rs` e confere a semelhança da imagem; se falhar ou destoar (salto, borrão), procura em volta, só posição.
- Comandos `tracking.*` e o trabalho em segundo plano: `crates/engine/src/tracking.rs`. Cada quadro é medido contra o último em que o objeto foi reconhecido, nunca contra um quadro duvidoso, e conferido com uma imagem mais antiga (a cada 12 quadros): sem isso o rastreador passava a seguir o que cobria o objeto. 8 quadros seguidos sem reconhecer encerram o rastreio.
- Em que vídeo cai uma região nova: `tracking::video_at` (o vídeo selecionado que está ali, senão o de cima). Imagem selecionada nunca é rastreada: ela é o que vai seguir. `tracking.add` com `"space":"sequence"` recebe a posição na imagem do Programa.
- `crates/render/src/follow.rs` olha só em volta da região (`Expect`: para onde o objeto deve ter ido e até que distância procurar), compara também as cores (`Look`) e descarta lugares onde já havia algo igual. Depois de escondido, o objeto só pode reaparecer até onde seu movimento recente (`went`) o levaria; ele é comparado com até 5 aparências guardadas (`LOOKS`). Região pequena é medida em resolução maior (`FINE`).
- `tracking.apply` grava keyframes comuns no Movimento do clipe ou no caminho de uma máscara (mantém só os necessários). **Não é vínculo vivo**: depois de corrigir, vincular de novo. `tracking.censor` cria mosaico ou desfoque com máscara que segue.
- Interface: `panels/tracking.rs` (painel) e `panels/tracking_monitor.rs` (região, trajeto e arraste na imagem; só age com o painel aberto e o cursor sobre a região).

## Rastreamento planar (fase 5) — planejado
- Homografia sobre os mesmos pontos, com Corner Pin como destino.

## Atividade no Discord — implementada, exibição não comprovada
- `crates/engine/src/discord.rs` guarda liga/desliga e o Application ID (`discord.json`). `crates/ui-egui/src/presence.rs` fala com o Discord local pelo canal `discord-ipc-0`, numa thread própria. Não usa token nem Client Secret e não envia nome de projeto ou arquivo.
- Testado com o Discord real: a conexão abre e um ID inexistente é recusado. A exibição no perfil só pode ser testada com o ID do usuário.

## IA — implementado na fase 6
- `crates/assistant`: `Provider` (trait), `antigravity.rs` (Gemini pelo `agy` oficial, com o login do usuário) e leitor de Markdown. Outro provedor entra implementando `Provider`.
- `crates/engine/src/assistant.rs`: liga/desliga, histórico (`assistant.json` na pasta de dados) e `assistant.context`, o resumo que vai ao Gemini. Não inclui caminhos, imagens nem som.
- `panels/assistant.rs`: painel Assistente IA. Sem "Deixar o Gemini editar" (desligado de fábrica), só responde.
- `crates/engine/src/assistant_actions.rs`: as ações que o Gemini pode pedir. Ele não recebe ferramentas: escreve um bloco `photomesa` em JSON na resposta, e o programa confere cada ação numa lista permitida e a executa. Abrir, salvar e exportar arquivos, configurações, plugins, scripts e qualquer caminho de arquivo ficam de fora. Cada bloco é um passo de desfazer e para no primeiro erro.
- `panels/assistant/hands.rs`: executa os blocos, devolve os resultados ao Gemini (até 15 rodadas por pergunta), abre painéis e troca ferramentas, e desfaz o que ele fez.
- `framework.rs` (`TAKEN`): solta teclas que a biblioteca pegava antes do app (F, Shift+F, 0, Shift+0, Shift+=, Shift+-). O teste `no_command_of_the_framework_takes_a_key_of_the_app` acusa se uma atualização trouxer outra.
- Três travas: (1) permissões que negam tudo mais sandbox; (2) pasta vazia, sem as variáveis de chaves pagas; (3) o programa encerra a resposta no primeiro passo de ferramenta. A 3 foi testada com o `agy` real (comando, subagente e busca na web): `cargo test -p filmcraft-assistant -- --ignored`.

## IA (fases 6 a 9)

- Interface `Provider`; primeiro provedor = processo filho do `agy` oficial com `--output-format stream-json`. Nunca ler nem extrair o token OAuth.
- A IA não executa comandos: propõe comandos de uma lista permitida, o FilmCraft valida, mostra a prévia e só executa após "Aplicar" (um único passo de desfazer).
- MCP próprio, restrito à lista. Não usar o MCP existente: ele expõe todos os comandos e não é limitado a pastas.
- Isolamento: pasta de trabalho vazia, regras de negação e sandbox do Windows. **Condição de entrega:** testes provando que leitura de arquivo pessoal e execução de comando falham. Sem isso, o provedor fica desativado.
- Vigia de clique: feito localmente pelo `Registry`, sem captura de tela e sem gastar cota. As respostas de cada passo vêm prontas junto com o tutorial.
- Assistir junto: a entrada headless documentada do `agy` só aceita texto. Testar se um MCP próprio pode devolver imagens; se não, enviar transcrição e descrição local, e informar a limitação.
- `packaging/windows/leve.ps1`: roda compilações e testes sem atrapalhar quem usa o PC: área de trabalho própria e invisível, prioridade mínima, um terço do processador, e quase nada enquanto algo ocupa a tela inteira.
