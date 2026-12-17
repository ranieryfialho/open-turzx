# open-turzx

Repositório: https://github.com/ranieryfialho/open-turzx

Aplicativo open-source para displays USB de monitoramento TURZX / Turing Smart Screen
(3,5", USB `1a86:5722`), para Linux e Windows. Escrito em Rust, com interface em Slint.

> Estado: **em desenvolvimento**. Sensores reais, painel desenhado ao vivo no display
> (brilho e orientação inclusos), uso das IAs, bateria dos periféricos, temas com editor e
> pacotes para Linux e Windows.

![Painel do open-turzx](docs/img/painel-retrato.png)

## Instalar

| Sistema | Pacote |
|---|---|
| Debian, Ubuntu, Mint, Pop!_OS | `sudo apt install ./open-turzx_*_amd64.deb` |
| Fedora, openSUSE, RHEL | `sudo dnf install ./open-turzx-*.x86_64.rpm` |
| Fedora Atomic, Bazzite, Silverblue | `rpm-ostree install ./open-turzx-*.x86_64.rpm` (reinicie), ou Flatpak/AppImage |
| Qualquer distro | AppImage (`chmod +x` e abrir) ou `.tar.gz` com `./instalar.sh` |
| Flatpak | `flatpak install --user open-turzx.flatpak` |
| Windows 10/11 | `open-turzx-*-windows-x64-setup.exe` ou o `.zip` portátil |
| macOS 11+ (Intel e Apple Silicon) | `open-turzx-*-macos-universal.dmg` → arraste para Aplicativos |

O `.deb` e o `.rpm` instalam a regra udev `60-open-turzx.rules`, que libera a porta do display
para o usuário logado e impede o ModemManager de sondá-la. No AppImage, Flatpak e `.tar.gz`
instale a regra uma vez (sem ela, use o grupo `dialout`/`uucp`):

```bash
sudo install -Dm644 packaging/linux/60-open-turzx.rules /etc/udev/rules.d/60-open-turzx.rules
sudo udevadm control --reload-rules && sudo udevadm trigger --subsystem-match=tty
```

Se faltar permissão, a página Dispositivo do app avisa.

**macOS**: o app não é assinado por uma conta de desenvolvedor Apple. Na primeira vez, clique
com o botão direito em open-turzx → Abrir (ou rode
`xattr -dr com.apple.quarantine /Applications/open-turzx.app`). O display funciona sem driver.
Por enquanto o macOS mostra uso de CPU, memória, disco e rede; temperatura da CPU, GPU,
periféricos e FPS ainda não.

### Gerar os pacotes

- **Linux**: `packaging/build-linux.sh` gera `.deb`, `.rpm`, AppImage e `.tar.gz` em `dist/`.
  Compila num contêiner Ubuntu 22.04 (podman ou docker) para o binário rodar em distros antigas;
  precisa de `cargo install cargo-deb cargo-generate-rpm`.
- **Flatpak**: veja o cabeçalho de `packaging/flatpak/dev.rafi.openturzx.yml`.
- **Windows**: `cargo build --release -p open-turzx-gui` e depois
  `iscc packaging\windows\open-turzx.iss` (Inno Setup 6).
- **CI no GitHub** (`.github/workflows/`):
  - `ci.yml`: clippy e testes (Linux, Windows e macOS) a cada push na `main` e em pull requests.
  - `build.yml`: gera `.deb`, `.rpm`, AppImage, `.tar.gz`, Flatpak, instalador e `.zip` do
    Windows e `.dmg` universal do macOS (`packaging/build-macos.sh`). Numa tag `v*` cada job anexa os próprios arquivos na Release da tag; pelo
    "Run workflow" (sem tag) eles ficam como artefatos da execução por 7 dias.
  - Nova versão: suba `version` no `Cargo.toml` e a `<release>` do metainfo, depois
    `git tag v0.2.0 && git push --tags`.

## Estrutura

```
crates/core       leituras, paletas e compositor do framebuffer (sem I/O)
crates/display    protocolo rev A e porta serial do display (atualização parcial)
crates/sensors    CPU, GPU, memória, temperatura, disco e rede
crates/ai-usage   uso das assinaturas de IA: janelas de limite e horário de reset
crates/peripherals bateria de mouse, teclado, headset, controle (UPower / Windows)
crates/gui        interface Slint (binário `open-turzx`)
```

## Rodar

Requer o Rust (https://rustup.rs).

```bash
cargo run -p open-turzx-gui      # abre a interface
cargo test -p open-turzx-core    # testes do núcleo
```

Capturas de tela da própria janela (sem depender do compositor do desktop):

```bash
cargo run -p open-turzx-gui -- --snapshot painel.png [--paisagem] [--tema 0-5] [--pagina 0-5] [--demo]
```

`--demo` mostra contas de IA e periféricos fictícios, sem acessar a rede nem o cofre de senhas.

## Sensores

| Leitura | Linux | Windows |
|---|---|---|
| Uso e frequência da CPU, memória, rede | `sysinfo` | `sysinfo` |
| Temperatura da CPU | hwmon (k10temp, zenpower, coretemp) | ainda não |
| GPU NVIDIA (uso, temperatura, VRAM) | NVML | NVML |
| GPU AMD | sysfs do amdgpu | ainda não |
| Disco (leitura + escrita) | `/proc/diskstats`, por disco físico | `sysinfo` |

O hardware é identificado sozinho (modelo da CPU e da GPU, RAM, placa-mãe, discos com
modelo/tamanho/tipo, rede, sistema) e aparece nos rótulos do display, nos cartões do Painel
e em **Configurações → Meu computador**.

![Configurações](docs/img/configuracoes.png)

A rede usada é a da rota padrão (sem VPN, loopback ou pontes de contêiner). Disco e rede
têm escala automática pelo pico recente. Para ver as leituras brutas:
`cargo run -p open-turzx-sensors --example ler`. Com `--demo`, o app usa valores simulados.

## Display

Protocolo levantado por análise estática do `usbmonitor.exe` original (com o
[REA](https://github.com/morluto/rea)) e compatível com o protocolo público "rev A":
porta serial 115200 8N1 com DTR/RTS, pacotes de 6 bytes (coordenadas de 10 bits + comando)
e imagens em RGB565 little-endian (comando 197).

- **Páginas**: Sistema, Minhas IAs e Periféricos, com troca automática (15 s a 5 min, padrão 30 s) e bolinhas
  de paginação no rodapé. Páginas sem dados (nenhuma conta, nenhum periférico) são puladas.
  As setas do preview trocam na hora; o **cadeado** ao lado delas trava o display na página
  atual (aparece um cadeadinho junto às bolinhas). A página Dispositivo liga/desliga cada uma.
- **Paisagem**: CPU grande à esquerda; placa de vídeo e memória à direita com disco e rede
  embaixo; faixa no rodapé com FPS e frame time (sem jogo, o histórico da CPU).
- Só os blocos de 40×40 que mudaram são reenviados: ~55 KB em ~220 ms por atualização,
  contra 1,2 s da tela inteira.
- O app encontra o display pelo USB `1a86:5722`, reconecta sozinho e fica com
  `--sem-display` quando não deve tocar no hardware.
- Revisar o layout em PNG: `cargo run -p open-turzx-core --example quadro_png -- saida.png [--paisagem] [--ias | --perifericos]`.
- Teste rápido sem a interface: `cargo run -p open-turzx-display --example primeiro_quadro [--paisagem]`.
- Linux: o usuário precisa de acesso à porta (grupo `dialout` ou `uucp`, conforme a distro).
- `OPEN_TURZX_DEBUG=1` mostra o tamanho e o tempo de cada envio.

### FPS dos jogos

Com um jogo aberto, o rodapé da página Sistema mostra o FPS e o **gráfico de frame time** dos
últimos ~5 s (cada coluna é o pior quadro do trecho: engasgo vira pico). O Linux não tem um
FPS "do sistema": só a camada que desenha os quadros do jogo sabe. O open-turzx usa o
**MangoHud** para isso, sem nada visível na tela:

- Em Dispositivo, ligue **"Mostrar FPS na página Sistema"**. O app acrescenta um bloco
  marcado ao `~/.config/MangoHud/MangoHud.conf` (log por quadro, overlay transparente) e
  `MANGOHUD=1` em `~/.config/environment.d/`. Vale para jogos Vulkan, o que inclui
  praticamente todos via Proton, **a partir do próximo login**. Desligar desfaz tudo.
- Quem já usa o MangoHud com configuração própria continua vendo o overlay como antes; se
  já tiver um `output_folder`, o app lê de lá.
- Jogos nativos em OpenGL: Steam → Propriedades → Opções de inicialização →
  `mangohud %command%`. O mesmo comando serve para qualquer jogo antes do próximo login.
- Se um jogo do Steam estiver aberto sem o MangoHud, o app e o display avisam, com um botão
  **"Copiar comando"** na janela (a detecção só lê o `/proc`; Linux, fora do Flatpak).
- Com `no_display` o MangoHud não grava o log; por isso o overlay fica transparente
  (`alpha=0`) em vez de escondido.

O MangoHud grava uma linha por quadro (`log_interval=0`, ~50 MB por hora de jogo) em
`~/.cache/open-turzx/mangohud`; o app lê só o trecho novo a cada segundo e apaga o log
2 minutos depois que o jogo fecha. A pasta fica na pasta pessoal porque os jogos do Proton
rodam num contêiner que não enxerga o `/run/user` nem o `/tmp` do sistema.
Teste rápido: `cargo run -p open-turzx-sensors --example fps`. No Windows ainda não há FPS.

## Segundo plano

Fechar a janela não para o monitoramento: o app fica na bandeja do sistema (barra do KDE,
área de notificação do Windows, barra de menus do macOS) com o display atualizando. Clique no
ícone para abrir; o menu tem próxima página, travar página e **Sair**. Em Configurações dá para
desligar "Continuar em segundo plano" (aí fechar encerra o app).

No macOS, reabra a janela pelo ícone da barra de menus (clicar no ícone do Dock ainda não
reabre). No GNOME é preciso a extensão *AppIndicator and KStatusNotifierItem Support*; sem uma bandeja,
fechar a janela apenas a minimiza.

## Temas e preferências

![Editor de temas](docs/img/editor.png)

- **Editor**: oito cores por tema (dois tons de fundo, trilho dos medidores, três
  destaques, texto e texto secundário), com matiz/saturação/brilho, código `#rrggbb` e
  amostras. Enquanto a página está aberta, a prévia e o display mostram o rascunho.
- "Salvar como novo" cria um tema personalizado; temas personalizados podem ser
  regravados, renomeados e excluídos. Os incluídos nunca mudam.
- Os temas ficam em `temas/*.tema` (texto `chave=#rrggbb`) e as preferências em
  `preferencias.conf`, ambos na pasta de configuração: `~/.config/open-turzx/` no Linux e
  `%APPDATA%\rafi\open-turzx\config\` no Windows. Tema, brilho, orientação, páginas e
  tempo de troca voltam como estavam ao abrir o app.

## Minhas IAs

![Minhas IAs](docs/img/minhas-ias.png)

- **Claude Code**: cole o token gerado por `claude setup-token`. O app faz uma requisição
  de 1 token e lê os headers `anthropic-ratelimit-unified-{5h,7d}-*` (uso e horário de reset).
  Cada consulta conta um pouco no seu limite; o intervalo automático é de 5 minutos. Se o
  modelo da consulta for aposentado, troque com `OPEN_TURZX_CLAUDE_MODELO=<id>`.
- **Google Antigravity**: sem login e sem token. Clique em "Usar este computador". O app mostra
  as cotas de 5 horas e de 7 dias (Gemini e Claude/GPT), lidas do servidor local do Antigravity.
  Com tudo fechado, pergunta ao `agy` (`agy -p /usage`, que não chama o modelo); sem o `agy`
  instalado, é preciso deixar o Antigravity aberto. Uma cota sem uso fica oculta até ser usada.
- Tokens ficam no cofre do sistema (Secret Service/KWallet no Linux, Gerenciador de
  Credenciais no Windows). Sem cofre, vão para um arquivo local com permissão 0600.
- Nenhum dos dois dados vem de API documentada: podem mudar sem aviso. Quando isso
  acontecer, o app mostra o erro em vez de números errados.

## Periféricos

![Periféricos](docs/img/perifericos.png)

A bateria dos periféricos sem fio aparece no cabeçalho (passe o mouse para ver o nome) e na
página Dispositivo.

- **Linux**: UPower pelo D-Bus do sistema, a cada 10 s. Cobre Bluetooth (BlueZ), receptores
  Logitech Unifying/Bolt/Lightspeed e controles Xbox/PlayStation que o kernel reconhece.
  Controles que o sistema vê como joystick mas que não informam bateria (ex.: 8BitDo no
  modo Xbox pelo receptor 2,4 GHz) aparecem como "ligado", e somem quando são desligados.
- **Windows**: carga Bluetooth que o sistema mostra em Configurações, e controles Xbox.
  Receptores proprietários (Logitech, headsets 2,4 GHz) ainda não.
- Headsets 2,4 GHz que só funcionam como placa de som USB (ex.: Havit Fuxi-H3) não
  informam a bateria ao computador e não aparecem.
- Para ver o que o sistema enxerga: `cargo run -p open-turzx-peripherals --example listar`.

No Linux a fontconfig é carregada em tempo de execução, então o build não precisa do
pacote `fontconfig-devel`.

Para editar a interface com preview ao vivo, instale a extensão **Slint** no VS Code e abra
os arquivos em `crates/gui/ui/`.

## Licença

GPL-3.0-or-later. Veja [LICENSE](LICENSE).
Este projeto não inclui temas, imagens ou código do aplicativo original do fabricante.
