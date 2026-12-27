@AGENTS.md

# PhotoMesa

Versão personalizada do FilmCraft, com nome e ícone próprios (branch `custom/main`; `upstream` = repositório original, somente leitura para nós). Fale com o usuário em português brasileiro.

Antes de começar, leia nesta ordem: `ROADMAP_CUSTOM.md` (fase atual e decisões), `ARCHITECTURE_CUSTOM.md` (onde cada coisa fica), `TODO_CUSTOM.md`, `KNOWN_ISSUES.md`. Ao terminar, atualize-os e acrescente uma entrada em `DEVELOPMENT_LOG.md`.

- Trabalhe uma fase por vez. No fim de cada fase: testes, versão executável, avisar o usuário e parar até ele testar.
- Código novo em módulos próprios sempre que possível; toque o mínimo em arquivos do original, para facilitar o merge de `upstream/main`.
- Toda função nova é um comando do engine. O painel, a CLI e a IA usam o mesmo comando.
- Não aumente `SCHEMA_VERSION` (fica no craft-libs, do upstream). Dados novos no projeto são campos opcionais com `#[serde(default, skip_serializing_if = ...)]`.
- Textos da interface: chave em inglês mais tradução em `crates/ui-egui/src/i18n/pt-br.tsv`.
- O usuário tem o FilmCraft oficial instalado. Teste a versão personalizada sempre com `FILMCRAFT_DATA_DIR` próprio, para não alterar as preferências dele.
- Só marque algo como concluído depois de testar. Diferencie implementado, parcial e planejado.
- Push só para o fork do usuário, nunca para `upstream`.
