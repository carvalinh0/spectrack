# Spectrack: plano

## Context
`task.md` pede um monitor de desempenho no estilo HWiNFO/Afterburner, mais simples, com interface de terminal (ratatui + backend próprio) sobreposta aos jogos. A pasta hoje tem só `task.md`, um `AGENTS.md` herdado de outro projeto, `.claude/claude.md` e duas imagens de referência (`infos.png`: sobreposição; `configurações.png`: menu). Não há código nem git. O `task.md` pede: adaptar o `AGENTS.md` primeiro e, ao começar a programar, sobrescrever o `task.md` com o que foi decidido aqui.

## Para quem continuar

Estado em 2026-12-13: passo 0 feito (`AGENTS.md` adaptado, repositório criado no GitHub com o primeiro commit). Passo 1 na branch `feat/step-1-environment`: Rust 1.100.0 (fixado em `rust-toolchain.toml`) e MSVC Build Tools 2022 já instalados; workspace com os oito crates vazios (pacotes `spectrack-*`, porque `core` colide com o crate `core` do Rust); CI em `windows-latest` com fmt, clippy (complexidade cognitiva ≤ 10 em `clippy.toml`) e testes. O repositório está em `D:\spectrack`, disco Windows, então não é preciso `CARGO_TARGET_DIR`. Licença GPL-3.0 (Felipe Carvalho; era MIT até 2026-12-14).

Passo 2a feito na branch `feat/step-2a-visual-proof` (sobre a do passo 1), aprovado com a Terminus Bold: `cargo run -p spectrack` abre a sobreposição com dados fixos (pt-BR), Esc fecha, arrastar move. Decidido: métricas do Spectrack no estilo de `infos.png`; o "(N)" verde ao lado do FPS grande é o FPS com frame generation (só aparece quando ligado; o número grande é o FPS real); dica "F10 config" em fonte menor; fonte Terminus Bold 11x22 e 8x16 (`ter-u22b`, `ter-u16b`, SIL OFL, sem modificação, em `crates/render/assets/terminus/`; o instalador do passo 8 precisa levar o `OFL.TXT`); célula 11x24 (2 px embaixo para a linha fina); FPS grande é a mesma fonte em escala 2; `render` desenha na CPU um buffer RGBA, a janela mostra com `UpdateLayeredWindow`. Pendente para o passo 3: DPI acima de 100% (a janela ainda não declara reconhecimento de DPI). Injeção de DLL descartada em 2026-12-13 (pedido seu: só a janela por cima, sem risco de banimento ou detecção por anti-cheat); a branch `refactor/drop-injection` (sobre `ci/release-pr`) remove os crates `hook` e `ipc` e o `apps/testbed`, e a branch local `feat/step-2b-injection` (injetor e hook DX11/DX12 já funcionando) fica só como histórico, fora da `main`. Próximo: passo 3. Responder ao usuário em português. Máquina de teste: Windows 11 Pro, Ryzen 7 9800X3D, RTX 4070 SUPER; edição pelo WSL2.

Passo 4a na branch local `feat/step-4a-frames` (sem push até o app estar inteiro): os quadros vêm do Intel PresentMon 2.6.1 (MIT, `PresentMon.exe` ao lado do `spectrack.exe`; o instalador do passo 8 leva o exe e a licença), rodando escondido como processo filho num Job object que o encerra junto com o Spectrack. O stdout dele sai em UTF-16 com BOM. `core` lê o CSV pelo nome das colunas e guarda os quadros por processo; a sobreposição mostra o programa da janela em foco. Seis métricas novas, desligadas por padrão: latência até a tela, latência do clique, latência do PC (Reflex), GPU Busy, modo de apresentação e quadros descartados em 30 s. Ao abrir sem administrador, o app pede elevação pelo UAC e reabre elevado (pedido seu, 2026-12-13); se a pessoa recusar, ele segue sem os quadros, que saem da sobreposição e ficam marcados no menu como "precisa de administrador". Se a opção "sempre iniciar como administrador" da aba Geral continua existindo fica para o passo 7. Conferido elevado com uma janela WPF animada: 240 e 234 fps na sobreposição contra 236 fps de média no PresentMon; 1% e 0,1% low 214 e 46 contra p99 216 e p99,9 49. Limites: o PresentMon não marca os quadros gerados pelo DLSS (só Intel XeFG e AMD AFMF/FSR FG); a API gráfica vem só como DXGI, D3D9 ou Other; a versão do arquivo do jogo ainda não é lida.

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
| Sobreposição | Sempre a janela transparente por cima do jogo. Sem injeção de DLL (decisão de 2026-12-13: evita banimento e detecção por anti-cheat; a branch local `feat/step-2b-injection` fica só como histórico) |
| Anti-cheat | Nada é injetado nem lido do processo do jogo, então o comportamento é o mesmo com ou sem anti-cheat |
| Interface | Janela gráfica própria: ratatui monta a grade de caracteres, nosso backend desenha com fonte pixelada |
| Fonte | Padrão: Terminus Bold embutida. Opções na aba Geral: Terminus normal embutida ou uma fonte monoespaçada instalada no Windows (rasterizada no app com `fontdue`, sai suavizada). Decisão de 2026-12-13 |
| Sensores | Driver PawnIO para os sensores de CPU, memória e placa-mãe. O app só roda como administrador: pede o UAC ao abrir e, se a pessoa recusar, avisa e fecha (decisão de 2026-12-14, que substitui a opção "sempre iniciar como administrador" de 2026-12-13). Ao iniciar, verifica o que consegue ler; o que não dá (driver PawnIO ausente, hardware sem o sensor) fica desabilitado nas configurações, marcado "não suportado" ou com o que falta |
| Padrão na tela | FPS, tempo de quadro com gráfico, 1% e 0,1% low, uso e temperatura de CPU e GPU, RAM, VRAM |
| Detecção | Sem detecção de jogo (decisão de 2026-12-14, que substitui a automática com lista): a sobreposição fica sempre ligada (a tecla de ocultar a tira) e a posição é medida a partir da janela em foco, que ela acompanha, ou do monitor (Geral > "Fixar em"). Janela menor que a sobreposição, como a barra de tarefas, não é seguida |
| Atalhos | F10 configurações, F9 ocultar; ambos configuráveis |
| Segundo plano | Ícone na bandeja |
| Perfis | Sem perfil por jogo nem aba Jogo (decisão de 2026-12-14). Aba **Perfis**: cada perfil guarda o que a sobreposição mostra (blocos, métricas e formato), não a posição. Começa com Compacto, Detalhado (o de `infos.png`, em uso) e Completo (tudo ligado), que podem ser renomeados, mudados e apagados; o que se muda com um perfil em uso fica nele; `[ + ]` cria um perfil do que está na tela. Sem limite de FPS: ele exigia a injeção |
| Temas | Lista de estilos: a pessoa escolhe qual usar e importa outros por arquivo ou link; o importado é baixado e fica guardado localmente. Campo incompatível é ignorado; mensagem clara com a versão do tema e os campos ignorados |
| Idiomas | Projeto em inglês (código, testes, README e guias). Só os textos do app são traduzidos: en, pt-BR, zh-CN e zh-TW. Na primeira vez segue o idioma do Windows (português ou chinês), senão inglês; o menu tem "automático". Chinês com a GNU Unifont embutida (bitmap, SIL OFL 1.1), só os caracteres usados. Decisão de 2026-12-13 |
| Entrega | Instalador; versão única com tudo; git + GitHub com CI em Windows |
| Versões | `ANO.FEAT.FIX` (ex.: 2026.3.1): feat ou mudança incompatível sobe o meio, fix sobe o fim, ano novo zera os dois. A cada push na `main` o CI abre ou atualiza o PR "chore(release): vX" (branch `release/next`) com a versão e o CHANGELOG, e guarda o zip como artefato; o usuário decide quando aprovar. Ao aprovar, o CI cria a tag e a release com o zip. Mesmo fluxo do spacejunk, regra de versão do leaf (`.github/workflows/release.yml`) |
| Regra 5 | "Goal-Driven Execution" removida do `AGENTS.md` |

## Suposições (corrija se discordar)
- A janela por cima não depende da API gráfica do jogo. Tela cheia exclusiva a cobre: nesses jogos, usar janela sem borda.
- FPS e tempo de quadro vêm de ETW, lidos pelo PresentMon (decisão de 2026-12-13); a sessão ETW exige administrador.
- Arrastar para um canto funciona com o menu aberto; com ele fechado a sobreposição não captura o mouse.
- A dica do atalho ("F10 config") fica sempre visível na sobreposição; F9 oculta tudo.
- Tema define só aparência (cores, opacidade, escala, bordas), é baixado por HTTPS com limite de tamanho, e link `github.com/.../blob/...` é convertido para o arquivo bruto.

## Arquitetura
```
crates/core      puro: métricas, 1%/0,1% low, config, temas, i18n, perfis
crates/ui        ratatui + backend próprio (grade de células), telas e navegação
crates/render    desenha a grade numa imagem RGBA (fonte embutida ou do sistema)
crates/platform  Windows: sensores, PawnIO, ETW, detecção, atalhos, bandeja, janela por cima
apps/spectrack   executável: junta tudo
```
Nada roda dentro do jogo: sem injeção de DLL, sem hook, sem leitura do processo do jogo (decisão de 2026-12-13, para não haver risco de banimento nem detecção por anti-cheat). A sobreposição é sempre a janela transparente por cima, e o FPS vem de ETW.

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
- Fora da v1: CPUs ARM. Ventoinhas e sensores de placa-mãe entraram em 2026-12-13, a seu pedido (ver catálogo).

## Catálogo de métricas (pedido de 2026-12-13)
Tudo o que foi pedido, com a fonte, o acesso e se dá para obter. Métricas "do jogo" vêm das listas do sistema (contadores do Windows, lista de processos, ETW), nunca abrindo o processo do jogo; por isso `GetProcessMemoryInfo` e afins ficam de fora.

**Acesso:** **U** usuário comum; **A** administrador (sessão ETW; para o provedor DxgKrnl também serve o grupo "Performance Log Users"); **P** administrador e driver PawnIO.
**Situação:** ✓ possível com API documentada; ~ parcial (motivo ao lado); ? a confirmar no passo 4, no hardware ou porque depende de chamada não documentada; ✗ não dá (motivo ao lado).

Sem o acesso, a métrica mostra "—" e a aba Info diz o que faltou. As linhas da GPU são da NVIDIA (NVML); ADLX (AMD) e IGCL (Intel) seguem a mesma lista, sem teste em hardware real.

**GPU**
| Métrica | Fonte | Acesso | Situação |
|---|---|---|---|
| Temperatura | NVML | U | ✓ |
| Hotspot | NVAPI, chamada não documentada | U | ? O NVML não expõe; a NVIDIA tirou o hotspot dos drivers da série RTX 50 |
| Uso da GPU | NVML | U | ✓ |
| Uso do frame buffer (FB) | NVML, utilização da memória | U | ✓ |
| Uso de vídeo (VID) | NVML, codificador e decodificador | U | ✓ (separados) |
| Uso do barramento (BUS) | NVML, vazão PCIe | U | ✓ (MB/s; a % é a vazão sobre o máximo do link) |
| Clock do núcleo e da memória | NVML | U | ✓ |
| VRAM em uso | NVML | U | ✓ |
| VRAM do jogo | contadores "GPU Process Memory" do Windows | U | ✓ (o NVML não dá VRAM por processo no Windows) |
| Consumo (W) e % do limite | NVML | U | ✓ |
| Tensão | NVAPI, chamada não documentada | U | ? |
| Ventoinhas: % e RPM, cada uma | NVML | U | % ✓; RPM ✓ no driver 621.40 (função recente do NVML; driver antigo mostra —) |
| Limitadores | NVML, motivos de redução de clock | U | ~ energia, temperatura e ociosidade ✓; tensão e "OV max" só por NVAPI não documentada ? |
| Uso por engine (3D, Compute, Copy, Decode, Encode), total e do jogo | contadores "GPU Engine" do Windows, D3DKMT | U | ✓ |
| Orçamento de VRAM e vazamento para a RAM | contadores "GPU Process Memory" (dedicada e compartilhada do jogo) | U | ~ o vazamento (memória compartilhada do jogo) ✓; o orçamento que o Windows deu ao jogo ✗: `QueryVideoMemoryInfo` só informa o do processo que chama |
| Temperatura da VRAM (junction) e do VRM | NVAPI, chamada não documentada | U | ? (o NVML só expõe em placas de datacenter) |
| Consumo por conector e pelo slot | NVAPI, chamada não documentada (fora do SDK público) | U | ? |
| Link PCIe atual e máximo, replays | NVML | U | ✓ |
| Erros ECC | NVML | U | ✗ na RTX 4070 SUPER e GeForce em geral (não reportam ECC); ✓ só em placas com ECC |

**CPU**
| Métrica | Fonte | Acesso | Situação |
|---|---|---|---|
| Temperatura do pacote (Tctl/Tdie) | PawnIO, módulos AMD e Intel | P | ✓ (9800X3D confirmado em 2026-12-14) |
| Temperatura por núcleo | Intel: MSR de cada núcleo. AMD: o oficial é por CCD; por núcleo só pela tabela do SMU, não documentada | P | Intel ✓; AMD por CCD ✓, por núcleo ? |
| Temperaturas de SoC e controlador de memória | AMD: tabela do SMU; Intel: sensores DTS | P | AMD ?; Intel ✓ |
| Uso total e por thread | Windows | U | ✓ |
| Clock por núcleo | estimativa pelo contador "% Processor Performance" (U); clock efetivo por APERF/MPERF (P) | U / P | ✓ |
| Consumo (W) | RAPL (MSR), AMD e Intel | P | ✓ |
| PPT, TDC e EDC | AMD: tabela do SMU, não documentada e muda com a BIOS. O Ryzen Master SDK fica de fora: precisa do driver da AMD, e a regra é só o PawnIO | P | ? |
| Tensão real (SVI3) | AMD: tabela do SMU | P | ? |
| FCLK e UCLK | AMD: tabela do SMU; Intel: MSR de uncore | P | AMD ?; Intel ✓ |
| IPC, cache miss, branch miss | contadores de desempenho (PMU) por ETW | A | ? custoso, e disputa os contadores com outras ferramentas |
| Núcleos estacionados, P/E-cores, CCD com 3D V-Cache | `GetSystemCpuSetInformation`, `GetLogicalProcessorInformationEx` (o CCD com V-Cache é o de L3 maior) | U | ✓ |

**Memória, disco, rede e kernel**
| Métrica | Fonte | Acesso | Situação |
|---|---|---|---|
| RAM em uso | Windows | U | ✓ |
| RAM do jogo (privada) | lista de processos do sistema (`NtQuerySystemInformation`) | U | ✓ |
| Commit charge e arquivo de paginação | `GetPerformanceInfo` | U | ✓ |
| Temperatura por pente | SPD hub por SMBus (PawnIO), só leitura | P | ~ DDR5 ✓ (a confirmar nos seus pentes); DDR4 só pentes com sensor |
| Tensão por pente | PMIC do DDR5 por SMBus | P | ? |
| Largura de banda real da RAM | contadores do Data Fabric (AMD, não documentados) e de uncore (Intel) | P | ? |
| Hard page faults do jogo | ETW de kernel | A | ✓ |
| Leitura e escrita em disco do jogo, latência da fila | ETW de kernel | A | ✓ (se dá para separar o DirectStorage: ?) |
| Latência de DPC e ISR por driver | ETW de kernel | A | ✓ |
| Tráfego de rede do jogo (envio e recepção) | ETW de kernel | A | ✓ |
| Ping, jitter e perda do jogo | `GetPerTcpConnectionEStats` | A | ~ só conexões TCP. A maioria dos jogos online usa UDP, e o ping por UDP não dá para medir sem capturar pacotes: ✗ |
| Temperatura de SSD e HD (SMART, NVMe) | `IOCTL_STORAGE_QUERY_PROPERTY`: o log SMART do NVMe e, nos demais, a temperatura que o driver dá | U | ✓ (os dois NVMe daqui confirmados em 2026-12-14; o Kingston SFYRS1000G só responde pelo log do NVMe) |
| Placa-mãe: VRM, chipset, bomba, ventoinhas do gabinete, sensores externos | chips Super I/O pelo PawnIO: só ITE; Nuvoton fica de fora (cada modelo organiza os registradores de um jeito e nenhum dá para testar aqui) | P | ✓ leitura; o nome de cada sensor depende da placa: ? |
| Bateria de mouse e headset sem fio | propriedade de bateria que a pilha Bluetooth do Windows preenche (Battery Service do LE e mensagens hands-free de headsets), lida pelo Configuration Manager em vez de WinRT, sem crate novo | U | ~ Bluetooth padrão (confirmado em 2026-12-14 com um teclado LE e um fone); receptores próprios (Logitech, Razer etc.) usam protocolo de cada fabricante: ✗ |
| Contadores do Windows (como o PerfCounter) | PDH, lista fixa escolhida por nós em vez de caminhos digitados (decisão de 2026-12-14): trocas de contexto, fila do processador, % DPC, % interrupções, paginação e memória em standby | U | ✓ |
| Ponte com HWiNFO e AIDA64 | memória compartilhada deles | U | ✓ opcional, só com eles abertos e com essa opção ligada neles |

**Quadros e latência**
| Métrica | Fonte | Acesso | Situação |
|---|---|---|---|
| FPS e tempo de quadro (gráfico) | ETW | A | ✓ |
| FPS médio, mínimo e máximo da sessão | ETW + `core` | A | ✓ (a sessão começa e termina por atalho) |
| 1% e 0,1% low | ETW + `core` | A | ✓ As duas formas, à escolha: percentil (padrão) e média dos piores quadros, como no Afterburner (decisão de 2026-12-13) |
| API gráfica (D3D11, D3D12, Vulkan, OpenGL) | ETW de carregamento de DLLs pelo jogo | A | ~ dedução: um jogo pode carregar mais de uma |
| GPU Busy | ETW, como o PresentMon 2 | A | ✓ |
| Latência até a tela | ETW | A | ✓ |
| Latência do clique até a tela | ETW, marcadores PC Latency do NVIDIA Reflex | A | ~ só em jogos com Reflex; nos demais "—" |
| Modo de apresentação (Independent Flip, Composed) | ETW | A | ✓ |
| Quadros descartados | ETW | A | ✓ |
| FPS real e gerado | ETW | A | ? depende de o frame generation do jogo emitir marcadores (o PresentMon reconhece alguns) |

## Exibição configurável (pedido de 2026-12-13)
Como no Afterburner, com o visual de `infos.png`:
- **Nomes:** cada componente (cada GPU, CPU, pente, disco, ventoinha) tem o nome detectado, como "GeForce RTX 4070 SUPER" ou "Ryzen 7 9800X3D". Por componente, a pessoa escolhe mostrar o nome, um rótulo curto editável ("GPU1") ou nada. Vários do mesmo tipo aparecem separados.
- **Blocos:** a sobreposição é uma lista de blocos, um por componente, mais o de quadros. As métricas de um bloco ficam juntas, uma embaixo da outra (uso e consumo da CPU nunca separados por métrica de outro componente). A ordem dos blocos e a das métricas dentro de cada bloco são configuráveis.
- **Categorias próprias (pedido de 2026-12-13):** `[ + ]` > Enter > nome > Enter cria uma categoria; dentro dela, `[ + ]` lista as métricas para adicionar. Uma categoria pode misturar componentes, e a métrica adicionada aparece nela e continua no bloco de origem. Qualquer bloco pode ser apagado, inclusive os padrão; suas métricas continuam na lista do `[ + ]`.
- **Busca no `[ + ]` (pedido de 2026-12-14):** com a lista do `[ + ]` aberta, digitar filtra pelo nome da métrica e do componente, sem diferenciar maiúsculas nem acentos; Backspace apaga, Esc limpa a busca e, vazia, volta. Uma letra que não deixaria nada na lista é recusada.
- **Por métrica:** ligada ou desligada; formato texto, barra, gráfico ou texto e gráfico ao mesmo tempo; cor do texto e do gráfico; tamanho normal ou grande; rótulo editável; mínimo e máximo do gráfico. A largura e a altura da sobreposição se ajustam ao que está ligado.
- **Por núcleo e por thread:** em grade compacta, várias por linha, para 16 threads não virarem 16 linhas. A forma é aprovada por você lado a lado com `infos.png`.
- **Privilégio e suporte:** ao iniciar, o app verifica o que consegue ler. Na aba Estatísticas, o que não dá fica desabilitado: "não suportado" quando o hardware ou o driver não oferece, ou o acesso que falta ("requer executar como administrador", "requer administrador e o driver PawnIO"). As de chamada não documentada dizem também "pode parar de funcionar após atualização do driver". As novas começam desligadas; o padrão na tela continua o mesmo. A meta é mostrar o maior número possível de informações.
- **Informações de programa:** também são métricas: o programa em foco (nome personalizado, nome do executável, versão do arquivo, API gráfica) e o próprio Spectrack (versão). A versão vem do arquivo do executável, sem abrir o processo.

## Desenho fiel às imagens
O ratatui não desenha nada: ele só preenche uma grade de células (caractere e cores). Quem transforma a grade em pixels é o nosso backend (`render`), sempre no app. Só a grade não reproduz `infos.png`, por isso o desenho tem duas camadas:
- **Texto:** a grade do ratatui. Padrão: Terminus Bold 11x22 embutida (SIL OFL; o mesmo tamanho e peso medidos em `infos.png`), com a Terminus Bold 8x16 para textos menores como a dica do atalho. Opções: Terminus normal embutida ou uma fonte monoespaçada instalada no Windows (só monoespaçadas cabem na grade; o `platform` lista e lê o arquivo, o `render` rasteriza com `fontdue`).
- **Pixels:** os widgets reservam a área na grade e entregam primitivas que o `render` desenha direto: gráfico de tempo de quadro (barras de ~2 px com 1 px de espaço), linhas coloridas finas sob cada item, barra segmentada de VRAM e o número de FPS em tamanho maior.

O app desenha a imagem e a janela por cima a mostra.

## Telas
- **Geral:** idioma, tema (lista, arquivo ou link), fonte, atalhos, iniciar com o Windows, opacidade, escala, intervalo de atualização.
- **Estatísticas:** ligar/desligar cada métrica, ordem, formato (texto, barra, gráfico, porcentagem), posição; detalhes em "Exibição configurável".
- **Info:** sistema e programa em foco, com copiar linha e copiar tudo.
- **Perfis:** os perfis, cada um com Usar, Nome e Apagar, e `[ + ]` para criar outro. A aba Jogo foi cancelada em 2026-12-14.

Navegação por setas + Enter e mouse; Esc fecha; rodapé com os atalhos, como em `configurações.png`. Enter numa opção mostra `< valor >`: ←/→ escolhem e Enter confirma; sem opção aberta, ←/→ trocam de página. O ponteiro do mouse move o foco sem clicar. Opacidade do texto e dos gráficos são separadas, e uma cor pode ser digitada em hexadecimal (pedidos de 2026-12-13).

## Passos de implementação
Todos entram na mesma versão.

0. **Documentos.** Reescrever `AGENTS.md`: manter as regras gerais (pensar antes, simplicidade, mudanças cirúrgicas, complexidade ≤ 10, TDD, lições, branches); trocar tudo de LoL/Riot por limites deste projeto (só injetar com liberação, sem evasão de anti-cheat, não ler memória do jogo além do necessário para desenhar, `unsafe` restrito a `platform`, `render`, `ipc`, `hook`); manter o atlas como memória (decisão de 2026-12-13); remover a regra 5 ("Goal-Driven Execution"); corrigir o caminho `docs/task.md` para `task.md`. Sobrescrever `task.md` com este plano. `git init`; perguntar antes de criar o repositório remoto. `AGENTS.md` e `.claude/` ficam fora do git (`.git/info/exclude`).
1. **Ambiente.** Instalar Rust e MSVC Build Tools no Windows (não encontrei `cargo` lá). Editar no WSL, compilar com `cargo.exe` e `CARGO_TARGET_DIR` em disco Windows. Workspace e CI.
2. **Duas provas, antes do resto.** (a) Visual: reproduzir `infos.png` com dados fixos numa janela nossa; você compara lado a lado e aprova. (b) Injeção: cancelada em 2026-12-13 (sem injeção de DLL).
3. **core + ui + render**, com testes, e a janela transparente por cima.
3b. **Exibição configurável**, com dados fixos: blocos por componente, nomes, formato, cor e tamanho por métrica, grade por núcleo e marcas de privilégio. Vem antes dos sensores para as métricas novas já entrarem no formato final.
4. **Sensores e FPS**, em partes, primeiro o seu hardware (ver "Catálogo de métricas"):
   - 4a. Quadros e latência por ETW.
   - 4b. GPU NVIDIA (NVML) e contadores de GPU do Windows. O NVML vem da cópia do driver em System32 e é lido numa thread própria (uma amostra leva ~40 ms, pela vazão PCIe); os contadores nomeiam a GPU pelo LUID do adaptador, ligado ao endereço PCI que o NVML dá.
   - 4c. CPU e memória: Windows e PawnIO AMD. Lidos numa thread própria: contadores "Processor Information" do Windows, o módulo oficial `AMDFamily17.bin` ao lado do executável (fora do repositório; vai no instalador com o aviso da LGPL), com o mutex `Global\Access_PCI` em volta das leituras SMN, e a lista de processos do sistema para a RAM do jogo.
   - 4d. Kernel, disco, rede, SMART, placa-mãe (Super I/O), pentes (SMBus), bateria, contadores do Windows, ponte HWiNFO e AIDA64. Discos pelas consultas de armazenamento do Windows; uma sessão ETW de kernel nossa ("Spectrack Kernel") para faltas de página, disco e rede do jogo e DPC/ISR; `GetPerTcpConnectionEStats` para ping, jitter e perda; os módulos oficiais `LpcIO.bin` (chip ITE na porta 0x2E, mutex `Global\Access_ISABUS.HTP.Method`) e `SmbusPIIX4.bin` (hub SPD5118 de cada pente DDR5, só leitura nos endereços 0x50–0x57, mutex `Global\Access_SMBUS.HTP.Method`) ao lado do executável; seis contadores PDH fixos; a memória compartilhada do HWiNFO e do AIDA64, cujos sensores o [ + ] de qualquer bloco oferece; e a propriedade de bateria dos dispositivos Bluetooth pareados.
   - 4e. Chamadas não documentadas (NVAPI da NVIDIA, tabela do SMU da AMD), só com a sua aprovação.
   - 4f. CPU Intel, ADLX e IGCL, não testados em hardware real. CPU Intel pelo módulo oficial `IntelMSR.bin` ao lado do executável (temperatura do pacote, consumo e clocks; temperatura por núcleo e clock do uncore ficam para depois). GPU AMD pelo `amdadlx64.dll` e GPU Intel pelo `ControlLib.dll`, os dois carregados só de System32. O ADLX liga a GPU ao adaptador do Windows pelo fabricante e dispositivo, o IGCL pelo endereço PCI. O IGCL não dá a VRAM usada (fica `—`); consumo e uso vêm da diferença entre duas leituras.
5. **Comportamento:** arquivo de configuração, bandeja, atalhos, âncora (janela em foco ou monitor), perfis. Detecção de jogo e perfil por jogo cancelados em 2026-12-14. Feito em 2026-12-14 na branch `feat/step-5-behaviour`, falta conferir na tela: as configurações ficam em `%APPDATA%\Spectrack\config.json` (gravado ao fechar o menu, ao soltar a sobreposição e ao sair; arquivo ilegível vira `config.json.bak` com aviso); as duas teclas vêm das configurações e valem na hora; o app não tem console, e o ícone da bandeja abre o menu (clique esquerdo) ou oferece Configurações, Mostrar ou ocultar sobreposição e Sair (clique direito), e volta quando o Explorer reinicia.
6. **Cancelado** (era a integração da injeção). A numeração dos demais passos fica como está.
7. **Temas por JSON, idiomas, escolha de fonte (Terminus normal e fontes monoespaçadas do sistema), aba Info.** Feito em 2026-12-14 na branch `feat/step-7-themes`, falta conferir na tela: temas importados de arquivo ou link https; tema e fonte na aba Geral (Terminus Bold, Terminus ou uma fonte monoespaçada instalada, listada do registro, HKCU e HKLM, pelo `isFixedPitch` da tabela `post`, só `.ttf` e `.otf`, rasterizada com `fontdue`; fonte que sumiu volta para a Terminus Bold); F9 oculta a sobreposição por padrão; aba **Info** com o sistema (componentes detectados e seus nomes, RAM) e o programa em foco (executável, versão do arquivo, API, versão do Spectrack): Enter copia a linha e "Copiar tudo" leva também a lista do que não foi lido, que não aparece na tela (decisão sua, 2026-12-14).
8. **Instalador** (NSIS via `cargo packager`), com o instalador oficial do PawnIO (conferir licença antes de empacotar). Sem início com o Windows (decisão sua, 2026-12-14). README em inglês. Feito em 2026-12-14 na branch `feat/step-8-installer`, falta instalar e desinstalar de verdade: `.github/scripts/package.ps1` baixa PresentMon, os cinco módulos do PawnIO, o setup oficial do PawnIO 2.2.0 (redistribuível sem modificação, GPL-2+ com exceção) e as licenças, cada um conferido por sha256, e gera o instalador para todos os usuários (en, pt-BR, zh-CN, zh-TW); o setup do PawnIO roda antes da cópia quando o PawnIO não está instalado e fica quando o Spectrack sai; as releases levam o instalador no lugar do zip; logo sua (pássaro e velocímetro).

## Verificação
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` no Windows e no CI.
- Testes de `core` e `ui` com dados fixos (low de 1%, tema incompatível, navegação).
- Manual, por você: a janela por cima sobre jogos em janela sem borda e em tela cheia, sem roubar o foco do jogo; conferir temperaturas contra o HWiNFO e FPS contra o PresentMon; arrastar para os quatro cantos; instalar e desinstalar.

## Riscos
- Tela cheia exclusiva (comum em jogos antigos) cobre a janela por cima, e o jogo pode minimizar quando o menu (F10) pega o foco; nesses jogos, usar janela sem borda.
- O PawnIO lê o 9800X3D (confirmado em 2026-12-14). Os endereços dos CCDs dos outros Ryzen vêm da tabela do driver `k10temp` do Linux, sem teste em hardware real.
- Chamadas não documentadas (NVAPI, tabela do SMU) podem quebrar com um driver ou uma BIOS nova, e a NVIDIA já tirou sensores de séries novas.
- SMBus: escrever no endereço errado pode corromper o SPD dos pentes; o Spectrack só lê, e só endereços conhecidos.
- Cada provedor ETW de kernel ligado custa CPU; medir o custo do próprio Spectrack no passo 4.
