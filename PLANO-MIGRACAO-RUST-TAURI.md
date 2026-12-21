> O projeto agora se chama **Cascavel** (comando `cascavel`, pacotes `cascavel-*`).
> Este plano foi escrito quando ainda se chamava Oversteer.

# Plano de migração: Oversteer → Rust + Tauri

Fork pessoal, sem intenção de voltar ao projeto original. Licença: **GPL-3.0** (o fork herda e continua GPL-3.0).

## 1. Como o código atual está dividido

Cerca de 3.400 linhas de Python e 3.700 linhas de XML da interface (GTK3/Glade).

| Camada | Arquivo | Linhas | O que faz | Destino no Rust |
|---|---|---|---|---|
| **Dispositivo** | `wheel_ids.py` | 50 | IDs USB dos volantes suportados | `core::ids` (tabela) |
| | `device_manager.py` | 151 | Lista volantes via udev e acompanha a conexão e a remoção deles (hotplug) | `core::manager` (crate `udev`) |
| | `device.py` | 494 | Lê e escreve sysfs (range, gain, autocenter, spring, damper, friction, LEDs, modos), force feedback via evdev e normalização dos eixos por modelo | `core::device` + `core::normalize` (crate `evdev`) |
| **Estado** | `model.py` | 308 | Configurações atuais, perfis em INI e "salvo / não salvo" | `core::profile` (serde + INI, compatível com os perfis atuais) |
| **Testes de FFB** | `test.py` | 259 | Três testes (torque mínimo, linearidade, degrau) com efeitos constantes | `core::bench` |
| | `signal.py`, `linear_chart.py`, `performance_chart.py` | 272 | Matemática dos testes (derivada, filtro de média, latência, SNR) com numpy e scipy | `core::bench::analysis` (Rust puro, sem dependências pesadas) |
| | `combined_chart.py` | 99 | Gráfico com matplotlib | Frontend (gráfico em JS) |
| **Controle** | `application.py` | 138 | CLI (`--range`, `--ff-gain`, `--profile`, `--list`, modo "companheiro de comando") | `oversteer-cli` (crate `clap`) |
| | `gui.py` | 601 | Orquestra tudo: thread de leitura de eventos, botões do volante para mudar o range, gravação do mapa de botões, perfis, testes, instalação de udev via pkexec | Dividido entre `core` (lógica) e `app` (comandos Tauri) |
| **Interface** | `gtk_ui.py`, `gtk_handlers.py`, `main.ui`, `main.css` | ~4.800 | Janelas GTK, overlays e diálogos | **Reescrever** em HTML/CSS/JS no Tauri |
| **Traduções** | `po/*.po` | ~230 strings | gettext (ca, de, es, fi, gl, hu, pl…) | i18n no frontend (pt-BR primeiro) |

**Conclusão:** a camada de dispositivo e de estado é pequena (cerca de 1.000 linhas) e passa bem para Rust. O grosso do volume é interface, que será reescrita de qualquer forma.

## 2. Funcionalidades: o que entra e quando

| Funcionalidade | Fase | Observação |
|---|---|---|
| Detecção do volante e hotplug | 1 | Base de tudo |
| Tela de teste ao vivo (volante, pedais, botões, hat) | 1 | Em SVG, muito mais bonita que a atual |
| Ganho global e autocentragem (evdev) | 1 | **Já validado no SideWinder** |
| Perfis (salvar, carregar, importar, exportar) | 2 | Mantém o formato INI, para abrir perfis antigos |
| CLI | 2 | Usa o mesmo `core` |
| Range, modos, combinar pedais, spring, damper, friction e LEDs (sysfs) | 3 | Só para Logitech, Thrustmaster e Fanatec. O SideWinder não tem |
| Overlay de range e FFBmeter | 3 | Janela transparente sempre visível. Atenção ao Wayland (ver riscos) |
| Botões do volante para mudar o range | 3 | Depende do range, então não se aplica ao SideWinder |
| Testes de desempenho de FFB e gráficos | 4 | O mais trabalhoso. Também roda no SideWinder |
| Modo companheiro (`oversteer -- comando`) | 4 | Aplica o perfil, roda o jogo e restaura ao sair |
| Instalação das regras udev via pkexec | 2 | Necessária só para volantes com arquivos sysfs |

## 3. Arquitetura proposta

```
oversteer-rs/                    (workspace Cargo)
├── crates/
│   ├── core/                    biblioteca Rust: nada de UI aqui
│   │   ├── ids.rs               tabela de volantes: ID, nome, max_range, perfil de eixos
│   │   ├── manager.rs           udev: listar volantes e acompanhar hotplug
│   │   ├── device.rs            trait Wheel: gain, autocenter, range…
│   │   ├── backends/
│   │   │   ├── evdev_ff.rs      FF genérico (SideWinder, OpenFFBoard, qualquer PID)
│   │   │   └── sysfs.rs         Logitech/Thrustmaster/Fanatec
│   │   ├── normalize.rs         conversão dos eixos por modelo (inclui SideWinder)
│   │   ├── profile.rs           perfis INI
│   │   └── bench/               testes de FFB e análise
│   └── cli/                     binário `oversteer` (clap)
└── app/                         Tauri 2
    ├── src-tauri/               comandos (#[tauri::command]) chamando o core
    └── ui/                      frontend (Svelte ou Vue + Vite, ou HTML puro)
```

**Fluxo de eventos:** uma thread no `core` lê o evdev e normaliza os eixos. O Tauri manda os eventos ao frontend com `app.emit("input", …)`, limitados a uns 60 por segundo para não travar a WebView. Os ajustes seguem o caminho inverso, frontend → `invoke("set_ff_gain", …)` → `core`.

**Por que separar o `core`:** o CLI, o app e testes automáticos usam o mesmo código. A interface pode mudar à vontade sem mexer no que conversa com o volante.

### Crates principais

| Necessidade | Crate |
|---|---|
| Ler eventos e enviar efeitos de FF | `evdev` (tem `upload_ff_effect`, ganho e autocenter) |
| Hotplug e lista de dispositivos | `udev` |
| Perfis INI | `rust-ini` ou `serde_ini` |
| Pastas de config (`~/.config/oversteer`) | `directories` |
| CLI | `clap` |
| Logs | `tracing` |
| App | `tauri` 2 |

## 4. Fases

### Fase 0: repositório (meio dia)
- Criar o repositório seu no GitHub e manter o Oversteer em Python como referência, num branch ou pasta `legacy/`.
- Fazer o commit do suporte ao SideWinder já pronto no código Python.
- Configurar o workspace Cargo, o `cargo tauri init` e um CI simples (build + `cargo test`).

### Fase 1: MVP com o seu volante (2 a 4 dias)
- `core`: ids, manager, evdev_ff e normalize.
- App: seletor de dispositivo, tela de teste ao vivo e sliders de ganho e autocentragem.
- **Critério de pronto:** o SideWinder aparece e mostra volante e pedais em tempo real, e os ajustes de ganho e autocentragem mexem o volante, igual ao teste de hoje.

### Fase 2: perfis e CLI (2 a 3 dias)
- Perfis compatíveis com `~/.config/oversteer/profiles/*.ini`.
- CLI com as mesmas opções do original.
- Aplicar o perfil automaticamente quando o volante é conectado.

### Fase 3: volantes com sysfs, overlays e botões (3 a 5 dias)
- Backend sysfs e regras udev para Logitech, Thrustmaster e Fanatec.
- Overlay de range e FFBmeter.
- Botões do volante para mudar o range.
- Exige testar com volantes que você não tem. Dá para deixar para depois ou pedir ajuda da comunidade.

**Fase 3 feita sem hardware:** backend sysfs (`core::sysfs`), troca de modo que
reencontra o volante pela porta USB, sobreposição de ângulo e medidor de FFB numa
janela própria, e ângulo pelos botões do volante (`core::buttons`, formato do
`config.ini` do Python). Nada disso foi testado em volantes Logitech, Thrustmaster
ou Fanatec; o modo `CASCAVEL_SIMULATE=1` imita o driver com arquivos falsos para
testar no SideWinder.

### Fase 4: testes de desempenho e modo companheiro (3 a 5 dias)
- Portar a matemática de `signal.py` e dos `*_chart.py` sem numpy (são só derivadas, médias móveis e buscas de zero).
- Gráficos no frontend com uPlot ou Chart.js.
- Modo `oversteer -- comando` para usar como opção de lançamento na Steam.

**Feito:** `core::bench` (sinal, análise, CSV compatível com o app Python, os três
testes com efeitos FF do evdev). As métricas batem com as do Python em um CSV
sintético (teste `bench_python_parity`) e numa medição real do SideWinder. Os
gráficos acabaram em SVG próprio, sem biblioteca. No CLI: `--bench`, `--analyze`,
`--export` e `-- comando`.

## 5. Riscos e decisões

- **Overlay no Wayland:** janela "sempre no topo" e transparente funciona no X11. No Wayland depende do compositor, e o KDE costuma aceitar. Se falhar, uma alternativa é mostrar o range por notificação.
- **WebKitGTK:** o Tauri usa a WebView do sistema (no seu sistema, WebKitGTK 2.54). É leve, mas o CSS precisa ser testado nela, não só no Chrome.
- **Acesso ao volante:** com o evdev, o seu usuário já tem leitura e escrita via `uaccess`. Só os backends sysfs precisam das regras udev.
- **Ambiente Rust:** o `cargo` existe no sistema, mas o `rustc --version` não respondeu. Confira o toolchain (por exemplo `rustup default stable`) antes da fase 0.
- **Framework do frontend:** Svelte gera o pacote menor e combina com a proposta de leveza. Vue e React também servem. Decidir na fase 0.

## 6. O que já está pronto e é reaproveitado

- O ID `045e:0034` com 240° e a conversão dos eixos do SideWinder:
  - volante de −512..511 para 0..65535;
  - pedais Y = acelerador e Rz = freio, de 0..63 para 0..255, com 255 = solto, a convenção do Oversteer.
- A confirmação de que o SideWinder aceita, pelo evdev, `FF_GAIN`, `FF_AUTOCENTER`, constante, mola, amortecimento, atrito, inércia e periódicos. Direção 0x4000 = esquerda e 0xC000 = direita.
