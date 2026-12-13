# Spectrack: plano

## Context
`task.md` pede um monitor de desempenho no estilo HWiNFO/Afterburner, mais simples, com interface de terminal (ratatui + backend próprio) sobreposta aos jogos. A pasta hoje tem só `task.md`, um `AGENTS.md` herdado de outro projeto, `.claude/claude.md` e duas imagens de referência (`infos.png`: sobreposição; `configurações.png`: menu). Não há código nem git. O `task.md` pede: adaptar o `AGENTS.md` primeiro e, ao começar a programar, sobrescrever o `task.md` com o que foi decidido aqui.

## Para quem continuar

Estado em 2026-12-13: passo 0 feito (`AGENTS.md` adaptado, repositório criado no GitHub com o primeiro commit). Passo 1 na branch `feat/step-1-environment`: Rust 1.100.0 (fixado em `rust-toolchain.toml`) e MSVC Build Tools 2022 já instalados; workspace com os oito crates vazios (pacotes `spectrack-*`, porque `core` colide com o crate `core` do Rust); CI em `windows-latest` com fmt, clippy (complexidade cognitiva ≤ 10 em `clippy.toml`) e testes. O repositório está em `D:\spectrack`, disco Windows, então não é preciso `CARGO_TARGET_DIR`. Licença MIT (Felipe Carvalho).

Passo 2a feito na branch `feat/step-2a-visual-proof` (sobre a do passo 1), aprovado com a Terminus Bold: `cargo run -p spectrack` abre a sobreposição com dados fixos (pt-BR), Esc fecha, arrastar move. Decidido: métricas do Spectrack no estilo de `infos.png`; o "(N)" verde ao lado do FPS grande é o FPS com frame generation (só aparece quando ligado; o número grande é o FPS real); dica "F10 config" em fonte menor; fonte Terminus Bold 11x22 e 8x16 (`ter-u22b`, `ter-u16b`, SIL OFL, sem modificação, em `crates/render/assets/terminus/`; o instalador do passo 8 precisa levar o `OFL.TXT`); célula 11x24 (2 px embaixo para a linha fina); FPS grande é a mesma fonte em escala 2; `render` desenha na CPU um buffer RGBA, a janela mostra com `UpdateLayeredWindow`. Pendente para o passo 3: DPI acima de 100% (a janela ainda não declara reconhecimento de DPI). Próximo: passo 2b (injeção DX11) em branch própria. Responder ao usuário em português. Máquina de teste: Windows 11 Pro, Ryzen 7 9800X3D, RTX 4070 SUPER; edição pelo WSL2.

## Pedido original
- Programa como HWiNFO ou Afterburner, mais simples, em TUI (ratatui + backend de terminal próprio).
- Inicia minimizado, detecta qualquer jogo e mostra as estatísticas sobre a janela com uma configuração padrão.
- Tecla de atalho padrão para abrir as configurações, sempre exibida. Abas: **Geral** (linguagem, tema e demais), **Estatísticas** (o que ver e como: texto, barras, gráfico, porcentagem etc.), **Info** (sistema, programa e jogo, com cópia).
- Regras: navegar por setas + Enter e por mouse; reposicionar a visualização num canto arrastando com o mouse; estilo por `.json`, inclusive por link (ex.: `https://github.com/carvalinh0/mycoonfig/myconfig.json`), ignorando o incompatível com erro claro de que o tema é de outra versão; aba **Jogo** se o jogo for compatível.
- Visual guiado por `infos.png` (sobreposição) e `configurações.png` (menu), na raiz.

## Decisões
| Tema | Decisão |
|---|---|
| Plataforma | v1 só Windows. Linux depois, quando houver onde testar; o código já isola a plataforma |
| Sobreposição | Injeção no jogo, com hooks próprios (sem hudhook) |
| Anti-cheat | Só injeta em jogos liberados um a um. Os demais usam janela transparente por cima. Nenhuma técnica para esconder a injeção |
| Interface | Janela gráfica própria: ratatui monta a grade de caracteres, nosso backend desenha com fonte pixelada |
| Fonte | Padrão: Terminus Bold embutida. Opções na aba Geral: Terminus normal embutida ou uma fonte monoespaçada instalada no Windows (rasterizada no app com `fontdue`, sai suavizada). Decisão de 2026-12-13 |
| Sensores | Driver PawnIO obrigatório; app roda como administrador |
| Padrão na tela | FPS, tempo de quadro com gráfico, 1% e 0,1% low, uso e temperatura de CPU e GPU, RAM, VRAM |
| Detecção | Automática (3D em tela cheia, Steam/Epic) + lista; dá para marcar "não é jogo" |
| Atalhos | F10 configurações, F9 ocultar; ambos configuráveis |
| Segundo plano | Ícone na bandeja |
| Aba Jogo | Limite de FPS e perfil (estatísticas e posição) por jogo; só em jogo injetado |
| Temas | Campo incompatível é ignorado; mensagem clara com a versão do tema e os campos ignorados |
| Idiomas | pt-BR e en |
| Entrega | Instalador; versão única com tudo; git + GitHub com CI em Windows |
| Versões | `ANO.FEAT.FIX` (ex.: 2026.3.1): feat ou mudança incompatível sobe o meio, fix sobe o fim, ano novo zera os dois. A cada push na `main` o CI abre ou atualiza o PR "chore(release): vX" (branch `release/next`) com a versão e o CHANGELOG, e guarda o zip como artefato; o usuário decide quando aprovar. Ao aprovar, o CI cria a tag e a release com o zip. Mesmo fluxo do spacejunk, regra de versão do leaf (`.github/workflows/release.yml`) |
| Regra 5 | "Goal-Driven Execution" removida do `AGENTS.md` |

## Suposições (corrija se discordar)
- APIs gráficas na v1: DirectX 11, DirectX 12, Vulkan e OpenGL, só jogos 64 bits. DirectX 9 e 32 bits ficam de fora e usam a janela por cima.
- "Hooks próprios" não inclui reescrever o motor de detour: usamos uma biblioteca pequena (MinHook ou `retour`). Vulkan usa uma camada (layer) oficial em vez de hook.
- FPS vem do hook em jogo injetado e de ETW (como o PresentMon) nos demais.
- Arrastar para um canto funciona com o menu aberto; com ele fechado a sobreposição não captura o mouse.
- A dica do atalho ("F10 config") fica sempre visível na sobreposição; F9 oculta tudo.
- Tema define só aparência (cores, opacidade, escala, bordas), é baixado por HTTPS com limite de tamanho, e link `github.com/.../blob/...` é convertido para o arquivo bruto.

## Arquitetura
```
crates/core      puro: métricas, 1%/0,1% low, config, temas, i18n, perfis
crates/ui        ratatui + backend próprio (grade de células), telas e navegação
crates/render    desenha a grade numa imagem RGBA (fonte embutida ou do sistema), só no app
crates/platform  Windows: sensores, PawnIO, ETW, detecção, atalhos, bandeja
crates/ipc       memória compartilhada app <-> DLL (imagem RGBA pronta, quadros, entrada)
crates/hook      DLL injetada e camada Vulkan: desenha a imagem recebida, mede quadros, limita FPS
apps/spectrack   executável: junta tudo, janela por cima, injetor
apps/testbed     programas mínimos DX11/DX12/Vulkan/OpenGL para testar a injeção
```
A DLL é fina: o app faz toda a lógica e desenha a imagem pronta (RGBA); a DLL só a envia como textura e devolve tempos de quadro e entrada. Assim a DLL não carrega fontes, ratatui nem o `render`. Uma falha nossa fica menos provável de derrubar o jogo.

## Sensores: vários processadores e placas (tudo em Rust)
| Hardware | Fonte |
|---|---|
| GPU NVIDIA | NVML |
| GPU AMD | ADLX |
| GPU Intel | IGCL (Intel Graphics Control Library) |
| CPU AMD Ryzen | módulos oficiais do PawnIO para AMD |
| CPU Intel Core | módulos oficiais do PawnIO para Intel (MSR) |
| Uso, RAM, VRAM, disco, rede | APIs do Windows, iguais para todos |

- Cada fonte implementa a mesma interface em `crates/platform`; o app escolhe pelo hardware detectado, inclusive mais de uma GPU (a aba Estatísticas permite escolher qual mostrar).
- Sensor que não existe ou CPU não reconhecida aparece como "—", nunca como valor inventado nem erro fatal. A aba Info diz o que não foi lido, e "copiar tudo" serve como diagnóstico.
- Só o 9800X3D e a RTX 4070 SUPER podem ser testados aqui. Os demais saem marcados no README como **não testados em hardware real**, com testes unitários da conversão dos valores brutos.
- Fora da v1: CPUs ARM, ventoinhas e sensores de placa-mãe.

## Desenho fiel às imagens
O ratatui não desenha nada: ele só preenche uma grade de células (caractere e cores). Quem transforma a grade em pixels é o nosso backend (`render`), sempre no app. Só a grade não reproduz `infos.png`, por isso o desenho tem duas camadas:
- **Texto:** a grade do ratatui. Padrão: Terminus Bold 11x22 embutida (SIL OFL; o mesmo tamanho e peso medidos em `infos.png`), com a Terminus Bold 8x16 para textos menores como a dica do atalho. Opções: Terminus normal embutida ou uma fonte monoespaçada instalada no Windows (só monoespaçadas cabem na grade; o `platform` lista e lê o arquivo, o `render` rasteriza com `fontdue`).
- **Pixels:** os widgets reservam a área na grade e entregam primitivas que o `render` desenha direto: gráfico de tempo de quadro (barras de ~2 px com 1 px de espaço), linhas coloridas finas sob cada item, barra segmentada de VRAM e o número de FPS em tamanho maior.

O app desenha uma vez; a janela por cima mostra a imagem e a DLL a recebe pela `ipc`, então o visual é igual nos dois modos.

## Telas
- **Geral:** idioma, tema (lista, arquivo ou link), fonte, atalhos, iniciar com o Windows, opacidade, escala, intervalo de atualização.
- **Estatísticas:** ligar/desligar cada métrica, ordem, formato (texto, barra, gráfico, porcentagem), posição.
- **Info:** sistema, programa e jogo atual, com copiar linha e copiar tudo.
- **Jogo:** só aparece com jogo compatível; liberar injeção (com aviso, reforçado se detectar anti-cheat), limite de FPS, perfil.

Navegação por setas + Enter e mouse; Esc fecha; rodapé com os atalhos, como em `configurações.png`.

## Passos de implementação
Todos entram na mesma versão. A injeção é validada cedo por ser o maior risco.

0. **Documentos.** Reescrever `AGENTS.md`: manter as regras gerais (pensar antes, simplicidade, mudanças cirúrgicas, complexidade ≤ 10, TDD, lições, branches); trocar tudo de LoL/Riot por limites deste projeto (só injetar com liberação, sem evasão de anti-cheat, não ler memória do jogo além do necessário para desenhar, `unsafe` restrito a `platform`, `render`, `ipc`, `hook`); manter o atlas como memória (decisão de 2026-12-13); remover a regra 5 ("Goal-Driven Execution"); corrigir o caminho `docs/task.md` para `task.md`. Sobrescrever `task.md` com este plano. `git init`; perguntar antes de criar o repositório remoto. `AGENTS.md` e `.claude/` ficam fora do git (`.git/info/exclude`).
1. **Ambiente.** Instalar Rust e MSVC Build Tools no Windows (não encontrei `cargo` lá). Editar no WSL, compilar com `cargo.exe` e `CARGO_TARGET_DIR` em disco Windows. Workspace e CI.
2. **Duas provas, antes do resto.** (a) Visual: reproduzir `infos.png` com dados fixos numa janela nossa; você compara lado a lado e aprova. (b) Injeção: `testbed` DX11 + DLL que desenha uma imagem RGBA (textura). Depois DX12, Vulkan, OpenGL.
3. **core + ui + render**, com testes, e a janela transparente por cima.
4. **Sensores e FPS:** primeiro o seu hardware (Windows, NVML, PawnIO AMD) e ETW; depois CPU Intel, ADLX e IGCL.
5. **Comportamento:** bandeja, atalhos, detecção, lista de jogos, perfis.
6. **Integração da injeção:** IPC, menu dentro do jogo, mouse e teclado, limite de FPS.
7. **Temas por JSON, idiomas, escolha de fonte (Terminus normal e fontes monoespaçadas do sistema), aba Info.**
8. **Instalador** (NSIS via `cargo packager`), com o instalador oficial do PawnIO (conferir licença antes de empacotar) e início com o Windows por tarefa agendada elevada. README em en e pt-BR.

## Verificação
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` no Windows e no CI.
- Testes de `core` e `ui` com dados fixos (low de 1%, tema incompatível, navegação).
- Cada API no `testbed`: desenha, redimensiona, alterna tela cheia, desinjeta sem travar.
- Manual, por você: um jogo sem anti-cheat de cada API; conferir temperaturas contra o HWiNFO e FPS contra o PresentMon; arrastar para os quatro cantos; instalar e desinstalar. Nada de testar injeção em jogo online com anti-cheat.

## Riscos
- Hooks próprios de quatro APIs são a parte mais longa e instável; DX12 e Vulkan principalmente.
- Antivírus pode marcar o injetor como suspeito, ainda mais sem assinatura de código.
- Suporte do PawnIO ao 9800X3D precisa ser confirmado no passo 4.
