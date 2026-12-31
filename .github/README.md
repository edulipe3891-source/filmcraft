<p align="center"><img src="../assets/app-icon/photomesa-256.png" width="128" alt="Ícone do PhotoMesa: uma coruja em fundo verde-azulado"></p>

<h1 align="center">PhotoMesa</h1>

<p align="center"><b>Editor de vídeo para Windows, com menus em português.</b></p>

<p align="center"><a href="https://github.com/edulipe3891-source/filmcraft/releases/latest"><b>Baixar o PhotoMesa</b></a></p>

## O que é

O PhotoMesa é uma versão modificada e **não oficial** do [FilmCraft](https://github.com/storytold/filmcraft), um editor de vídeo de código aberto feito pela equipe do ArtCraft. A base do editor é deles. Aqui ficam as mudanças feitas por cima. É por isso que este repositório ainda se chama `filmcraft`.

## Como instalar

Precisa de Windows 10 ou 11 de 64 bits.

1. Abra a [página de downloads](https://github.com/edulipe3891-source/filmcraft/releases/latest).
2. Baixe o **PhotoMesa-Instalador.exe**, abra e siga os passos.
3. Se aparecer um aviso azul do Windows, clique em **Mais informações** e depois em **Executar assim mesmo**. Ele aparece porque o programa não tem assinatura digital.

Não quer instalar? Baixe o **PhotoMesa.zip**, extraia a pasta e abra o `PhotoMesa.exe`.

## O que muda em relação ao FilmCraft

| Novidade | Para que serve |
|---|---|
| **Painel Movimento** | Deixa as animações mais naturais, com 17 curvas prontas, como salto, elástico e mola. Dá para criar as suas. |
| **Trajetos curvos** | O objeto pode andar em curva ou arco, e não só em linha reta. |
| **Motion Blur** | Borra o que se move, como em uma câmera de verdade. |
| **Rastreamento** | Segue algo que se move no vídeo. Serve para prender uma imagem ou texto nele, ou para censurar com mosaico ou desfoque. |
| **Assistente IA (Gemini)** | Responde dúvidas sobre a edição e, se você deixar, edita o projeto. Vem desligado. |
| **Visual novo** | Tema escuro com destaque verde-azulado. |
| **Linha do tempo** | Mover a tela não muda mais o zoom sem querer, e o Espaço toca o vídeo mesmo depois de um clique. |

### Sobre o assistente IA

- Precisa da sua conta do Google e do Antigravity CLI instalado.
- Ele recebe a estrutura da edição, os textos do vídeo e os nomes dos arquivos. **Não vê a imagem nem ouve o som.**
- Só edita se você ligar **Deixar o Gemini editar**. Tudo o que ele faz pode ser desfeito.

## O que ainda não funciona bem

- O rastreamento não acompanha objetos que giram em profundidade, e para se o objeto sumir por mais de 1,5 segundo.
- O programa não se atualiza sozinho. Para atualizar, baixe a versão nova.
- Se você salvar um projeto no FilmCraft oficial, as curvas e os rastreamentos do PhotoMesa se perdem.

A lista completa está em [Problemas conhecidos](../KNOWN_ISSUES.md), e o que vem depois está no [plano do projeto](../ROADMAP_CUSTOM.md).

## Como este repositório é organizado

O GitHub guarda versões do código em paralelo, chamadas de *branches*:

| Branch | O que tem |
|---|---|
| `custom/visual` | **A versão mais nova do PhotoMesa**, com o visual escuro. É a que abre primeiro. |
| `custom/main` | O PhotoMesa antes do visual novo. |
| `main` | O FilmCraft original, sem mudanças. |

Para quem programa: [arquitetura das mudanças](../ARCHITECTURE_CUSTOM.md), [registro de desenvolvimento](../DEVELOPMENT_LOG.md) e [README original do FilmCraft](../README.md), em inglês.

## Licença e créditos

O FilmCraft é da equipe do ArtCraft e usa as licenças [MIT](../LICENSE-MIT) ou [Apache 2.0](../LICENSE-APACHE). Os créditos estão em [ATTRIBUTION.md](../ATTRIBUTION.md) e [NOTICE](../NOTICE). O PhotoMesa não é feito nem apoiado por eles.
