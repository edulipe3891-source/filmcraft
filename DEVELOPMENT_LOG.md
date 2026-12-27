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
