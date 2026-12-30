# Registro de desenvolvimento

## 2026-12-27 — Fase 0
- Repositório clonado em `4ef95a73`; branch `custom/main`; remoto original renomeado para `upstream`.
- Análise de keyframes, tracking, motion blur, painéis, desfazer, MCP e formato de projeto (ver `ARCHITECTURE_CUSTOM.md`).
- Documentação e termos do Antigravity consultados: uso headless e com interface de terceiros permitido; entrada headless só de texto; nenhuma opção documentada para remover ferramentas.
- Iniciada a instalação do Rust e do Microsoft C++ Build Tools.

## 2026-12-27 — Fase 1
- Rust 1.101.0 (MSVC), Visual Studio Build Tools 2022 e GitHub CLI instalados. Fork: https://github.com/edulipe3891-source/filmcraft
- Compilação para teste, sem LTO, 18 min 33 s com 6 tarefas (PC de 16 GB). Bash:
  `CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo build --release --locked -j 6 -p filmcraft -p filmcraft-cli`
- Testes do original (`RUST_MIN_STACK=16777216`): project, render e engine com 2007 aprovados, 0 falhas, 7 ignorados pelo próprio projeto. Testes de interface ainda não executados.
- No programa real: abrir, criar texto, desfazer, refazer e capturar a tela. Pela CLI: importar H.264/AAC, salvar, reabrir e exportar 4 s em 720p (3,2 s; SSIM 0,974).
- Reprodução do projeto demo em 1/2 por 2,5 s: 0 quadros perdidos com o PC livre (duas medições); 12 perdidos enquanto compilava. Base de comparação para as próximas fases.
- Cópia para o usuário: pasta `../FilmCraft Custom` (fora do repositório), com `portable.txt` para guardar os dados na própria pasta.

## 2026-12-27 — Fases 2 e 3
- Curvas nativas por keyframe (17 presets, intensidade, inverter, espelhar, curva própria, importar/exportar), trajeto reto/suave/arco, painel Movimento, padrão configurável para keyframes novos (começa em Suave). Motion Blur por elemento: ângulo do obturador, amostras, qualidade menor na prévia e máxima na exportação.
- Nome e ícone PhotoMesa. O atualizador do original não é usado, para não instalar o FilmCraft por cima.
- Acréscimo não pedido: variável `FILMCRAFT_LANG` força o idioma da interface; serve para rodar os testes em inglês neste Windows em português.
- Testes finais: project 119, engine 1497, render 364, interchange 193 e interface (`--lib` e binários menores) 382, todos aprovados. Ignorados pelo próprio projeto: 3 no engine e 3 no render. Clippy, formatação e `xtask assets` sem erros. Não executados: `xtask layers` e `xtask wasm`.
- Suíte de interface `it` com `FILMCRAFT_LANG=en-US`: 951 aprovados, 5 falhas, 4 ignorados. As 5 são de `transitions_ui` e vêm da vírgula decimal do Windows (ver `KNOWN_ISSUES.md`). A suíte rodou antes de retirar o selo de GPU do Motion Blur (só o selo mudou); não foi repetida depois.
- Corrigido no caminho: o Motion Blur mostrava o selo de acelerado por GPU, mas roda na CPU.
- No programa real, com uma cópia do projeto de exemplos: abrir, aplicar curva, desfazer, refazer e salvar (arquivos iguais, fora o nome). Reprodução em 1/2, 5 s por exemplo: 0 quadros perdidos nos 7 na versão final; numa medição anterior o exemplo de Motion Blur perdeu 9 de 148.
- Exportação dos exemplos (44 s, 1080p, 30 q/s, codificação por software): 157 s, com outras tarefas rodando no PC.
- Entrega: pasta `../PhotoMesa` (fora do repositório), com `Exemplos/Exemplos PhotoMesa.fcproj` e `.mp4`. A cena de vídeo do Exemplo 7 é o padrão de barras coloridas do próprio programa.

## 2026-12-27 — Fase 6 e dois consertos
- Assistente IA: crate `filmcraft-assistant`, painel de conversa, histórico, resposta aos poucos, cancelar, Markdown. Desligado por padrão. Só responde; não edita, não vê imagem, não ouve som.
- Isolamento com o `agy` 1.6.4 real: arquivo pessoal, terminal e escrita bloqueados (sem as travas, o mesmo teste leu o arquivo-isca). Comando, subagente e busca na web encerram a resposta no primeiro passo.
- Consertado: Espaço não tocava depois de um clique em clipe, botão de faixa ou item do projeto. Vem do original.
- Consertado: Excluir e fechar lacuna só recusava na barra de status quando outra faixa sincronizada tinha clipe no mesmo horário. Agora pergunta: cortar o trecho em todas as faixas ou fechar só na faixa.
- Conferido na versão release com uma cópia do projeto do usuário: Espaço depois de 5 cliques diferentes; exclusão com A2 e A3 no caminho; desfazer.
- Testes: engine 1500, edit 105, interface `--lib` 370, assistant 9 mais o teste com o `agy` real, todos aprovados. Interface `it`: FAILED. 956 passed; 5 failed; 4 ignored; 0 measured; 0 filtered out; finished in 715.32s; as falhas são as 5 já conhecidas de `transitions_ui` (vírgula decimal). Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-27 — Fase 4 (rastreamento 2D) e atividade no Discord
- Rastreamento de posição, tamanho e rotação: região desenhada na imagem, para a frente, para trás e quadro a quadro, em segundo plano com progresso e tempo restante, pausar, continuar, cancelar, confiança, trajeto, correção arrastando, suavização, vários rastreadores por clipe, vínculo com clipes e máscaras, mosaico e desfoque.
- Medido na versão release com vídeos H.264 1080p de movimento conhecido: placa andando e mudando de tamanho por 10 s, erro médio 2,0 px e máximo 3,5 px, 36 quadros/s; placa a até 78 px por quadro, erro médio 1,5 px e máximo 3,2 px. Vídeos artificiais; ainda não medido com gravação real de câmera.
- Corrigido nesse teste: quando algo cobria o objeto, o rastreador passava a seguir o que cobriu, com confiança alta. Agora para e avisa.
- Exemplo: `../PhotoMesa/Exemplos/Rastreamento.fcproj`. Reproduzido por 4 s: 0 quadros perdidos.
- Discord: conexão e recusa de um ID inexistente testadas com o Discord real. A exibição no perfil não foi testada: falta o Application ID do usuário.
- Testes: project 122, edit 105, render 367, engine 1508, todos aprovados. Interface `it`: 958 aprovados e as 5 falhas conhecidas de `transitions_ui`. `--lib` da interface: 371 aprovados e 1 falha (faltava a dica do item de menu do Discord), consertada; depois do conserto foram repetidos os testes de menus, links, tradução, painéis e rastreamento, todos aprovados. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-27 — Espaço com o cursor no campo de tempo
- O usuário apertou Espaço e não tocou: o cursor estava no campo de tempo do Programa, o espaço era digitado ali e o campo ficava vermelho. Agora, nos campos de tempo do Programa, da Origem e da linha do tempo, Espaço encerra a digitação (aproveita um tempo válido, descarta o resto) e toca. `app/pointer_space.rs`.

## 2026-12-27 — Rastreador: correções depois do teste do usuário
- O usuário selecionou um emoji (imagem) e o rastreador mediu o próprio emoji, que não se move. Agora a região vai para o vídeo que está embaixo dela; a imagem selecionada já aparece em "O que vai seguir". Imagem é recusada com explicação.
- Medido na gravação real dele (jogo, 1080p a 90 quadros/s), numa cópia do projeto: apareceram dois defeitos que o vídeo artificial não mostrava. Perdia o objeto quando um cursor passava na frente por mais de 7 quadros (0,08 s), e pulava para plantas iguais. Agora tolera 0,6 s, compara cores, procura em volta de onde o objeto deveria estar e descarta lugares onde já havia algo igual.
- Região pequena é medida em resolução maior. Velocidade na gravação real: cerca de 50 quadros/s. Nos vídeos artificiais: erro médio 2,0 e 1,9 px; a placa rápida agora passa por trás de uma parede e é reencontrada (até 14,5 px de erro enquanto está escondida, marcado como duvidoso).
- O painel não passa mais da borda com nomes longos, e os erros aparecem nele.
- Limite visto: girassol com ervilhas passando na frente o tempo todo ficou com 86 de 144 quadros duvidosos, até cerca de 20 px fora.
- Fixture `masks_tests.rs`: a cobertura tinha a mesma estampa do objeto e se repetia a poucos pixels; ganhou estampa própria.
- Testes: engine 1510, render 369, interface `--lib` 372, aprovados. Interface `it`: 960 aprovados e as 5 falhas conhecidas de `transitions_ui`. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-28 — Rastreador que pulava para a planta igual; Excluir e fechar lacuna sem pergunta
- O emoji ainda ia embora: quando a planta ficava coberta, o rastreador assumia a planta idêntica ao lado. Agora, depois de escondido, o objeto só pode reaparecer até onde o movimento recente dele levaria; guarda até 5 aparências e tolera 1,5 s escondido.
- Medido na gravação do usuário (cópia do projeto), em 19 plantas: antes 11 pulos em 114 rastreamentos; agora 0 em 114, e 0 em 114 começando em outros momentos. Cobertura de 95% e 91% dos quadros; o resto para e avisa. O emoji vinculado ficou na planta nos 144 quadros. Vídeos artificiais: erro médio 2,0 e 1,8 px.
- Excluir e fechar lacuna, a pedido do usuário, não pergunta mais: exclui o clipe e fecha a lacuna na faixa dele; as outras ficam onde estão. Vale para menu e atalho. Se nada está no caminho, todas as faixas sincronizadas andam juntas, como no original.
- Conferido na versão release com uma cópia do projeto do usuário: exclusão de 8 clipes sem pergunta, mudando só a faixa do clipe, e desfazer.
- O teste `the_panel_tracks_corrects_and_hides` falhou uma vez com o PC ocupado: parava de esperar depois de 12 s, com o rastreamento ainda andando. Agora espera o fim.
- Testes: engine 1511, edit 105, render 369, interface `--lib` 372, aprovados. Interface `it`: 960 aprovados e as 5 falhas conhecidas de `transitions_ui`. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-28 — A linha do tempo encolhia ao andar por ela
- O usuário relatou que, ao andar com o scroll do mouse, a linha do tempo diminui. Medido numa cópia do projeto dele (1 h 32 min): a roda em cima da régua dava zoom (12 → 7,2 pontos/s em 5 passos) em vez de andar; e a barra de baixo, quando está no tamanho mínimo, é desenhada com 40 pontos mas clicada como se tivesse 16, então pegar no meio dela dava zoom (12 → 2,9) e pegar na direita pulava uma página. Os dois vêm da biblioteca do original.
- Agora a roda na régua anda como nas faixas, e a barra no tamanho mínimo só move a linha do tempo. Zoom continua em Alt+roda, nos atalhos e nas pontas da barra quando ela está maior. `app/timeline_travel.rs`.

## 2026-12-28 — Seleção com retângulo e faixas fora da tela
- O usuário relatou que o retângulo não marca as faixas que não aparecem, e a ação seguinte deixa essas faixas para trás. A biblioteca só considera as faixas visíveis.
- Agora entram também as faixas escondidas entre duas marcadas e as que ficam além da borda que o retângulo ultrapassa. Faixa bloqueada escondida fica de fora. `panels/timeline/sweep.rs`.
- Conferido na versão release com uma cópia do projeto do usuário: roda na régua e barra de baixo só andam (zoom igual antes e depois); retângulo de V1 até A3 com A1 fora da tela marca os quatro, a exclusão tira os quatro e desfazer devolve tudo.
- Testes das duas correções de 28/12: interface `--lib` 372 aprovados; `it` 963 aprovados e as 5 falhas conhecidas de `transitions_ui`. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. O engine não mudou. Não executado: `xtask wasm`.

## 2026-12-28 — Arrastar com a rodinha do mouse apertada
- O usuário explicou que o problema principal era este: apertar a rodinha para mover a linha do tempo, em cima da linha entre as faixas, mudava a altura da faixa. Repetido na cópia do projeto: altura 60 → 78 e a linha do tempo parada. Sobre a régua e os cabeçalhos ela não fazia nada. Vem da biblioteca do original.
- Agora a rodinha apertada só move, de qualquer lugar da linha do tempo. `app/timeline_travel.rs`.
- Conferido na versão release com a cópia do projeto do usuário: 13 lugares, sempre 90 pontos andados em 90 arrastados, sem mudar altura, zoom, divisão nem clipe. Interface `--lib` 372 aprovados; `it` 964 aprovados e as 5 falhas conhecidas de `transitions_ui`. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-28 — Instalador e programa sem DLL de fora
- No notebook do usuário o programa não abria: faltava `VCRUNTIME140.dll` (Visual C++). As compilações entregues não usavam `+crt-static`, como o `package.ps1` original usa.
- `packaging/windows/photomesa.ps1` compila com o runtime dentro e com `neural-voices` (que a versão oficial traz), recusa programa que ainda peça DLL do Visual C++ e gera `PhotoMesa-Instalador.exe` (`photomesa.iss`, Inno Setup 6.7.4) e `PhotoMesa.zip`. Usar sempre esse caminho para entregar.
- Conferido: `dumpbin` só lista DLLs do Windows; instalar, abrir os dois projetos de exemplo, reinstalar por cima mantendo `data` e exemplos alterados, e desinstalar. Testes de narração com `neural-voices`: 20 aprovados. Código Rust sem mudanças. Não testado em um computador sem o Visual C++.

## 2026-12-30 — F volta a abrir o clipe na Origem; Gemini edita
- O usuário relatou que F ia para tela cheia. A biblioteca da interface usa F e Shift+F para trocar de modo de tela e responde antes do app. Também segurava 0, Shift+0, Shift+= e Shift+-. Todas soltas em `framework.rs`; um teste compara as teclas da biblioteca com as do app.
- F com um clipe selecionado debaixo do cursor abre esse clipe, mesmo com outro por cima.
- A pedido do usuário, o Gemini pode editar, com o botão "Deixar o Gemini editar" (desligado de fábrica) e "Desfazer o que o Gemini fez". Ver `ARCHITECTURE_CUSTOM.md`.
- Conferido na versão release: F numa cópia do projeto do usuário abre a Origem no mesmo quadro, sem mudar a janela. Gemini real, em cópias: título, corte e exclusão, animação de escala com curva suave, efeito, transição e volume; desfazer devolveu tudo; pedido de salvar arquivo e abrir outro programa não foi executado.
- Testes: engine 1516, interface `--lib` 372, aprovados. Interface `it`: as 5 falhas conhecidas de `transitions_ui`; o resto aprovado. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. Não executado: `xtask wasm`.

## 2026-12-30 — Visual novo, feito com o Codex (ramo `custom/visual`)
- A pedido do usuário, a interface foi redesenhada pelo Codex (`gpt-6.3-astra`, esforço máximo): paleta própria (`appearance/palette.rs`), escuro com um destaque verde-azulado, abas em pílula, barras finas, cores de clipe só na exibição, Exportar reorganizado. Nenhuma função mudou.
- O programa abria claro mesmo com "escuro" nas preferências: a seleção salva seguia o Windows. Agora passa para escuro uma única vez; escolhas posteriores valem.
- O Codex parou no limite de uso da conta. Revisado e terminado depois: a barra de zoom fina voltou a só mover quando curta, com área de pegar de 40 pontos, e pegar exatamente no centro não perde mais o começo do movimento (`app/timeline_travel.rs`).
- Testes: interface `--lib` 375 aprovados; `it` com as 5 falhas conhecidas de `transitions_ui` e o resto aprovado; `plays_every_frame_in_order_from_the_start` falhou uma vez com o PC ocupado e passou 5 de 5 sozinho. Clippy, formatação, `xtask layers` e `xtask assets` sem erros. O engine não mudou. Não executado: `xtask wasm`.
