# Cardumen

Mi ADE personal para macOS: una terminal liviana, escrita en Rust, pensada para trabajar con varias sesiones de Claude Code en paralelo y saber en segundos en qué va cada una.

![Cardumen en uso: qué sesión de Claude Code te espera, en qué quedó, qué cambió y tu uso](docs/demo.gif)

Un cardumen es un grupo de peces que nadan juntos. Así trabajo: 4 o 5 proyectos a la vez, cada uno con su sesión de Claude Code. Cardumen no trae IA propia; es el lugar donde esas sesiones viven.

## Por qué

Usé Warp durante años, pero cada vez pesaba más (cerca de 1 GB de RAM), traía telemetría y una IA que no necesito, porque Claude Code hace ese trabajo. Probé Orca y me gustó, pero quería algo hecho a la medida de cómo trabajo. Sí, es reinventar la rueda; pero es mi rueda.

## Qué hace

- **Terminal rápida**: render por GPU (Metal vía wgpu), emulación VT completa (`alacritty_terminal`), Nerd Fonts, tu `zsh` tal cual (`.zshrc`, prompt y plugins). Copiar al seleccionar.
- **Pestañas y paneles**: pestañas que se arrastran como en Warp, se renombran (también desde el título del panel) y se cierran con `×`; paneles divididos que se anidan y cambian de tamaño arrastrando el espacio entre ellos. Al reabrir, la ventana vuelve al mismo lugar.
- **Barra de menús nativa**: Archivo, Edición, Ver, Ventana y Ayuda con cada acción y su atajo al lado, búsqueda de Ayuda incluida; *Acerca de Cardumen* muestra la versión y *Ajustes…* abre tu `config.toml`.
- **Sesiones de Claude Code a la vista**: un sidebar agrupa los paneles por proyecto y muestra si cada sesión está *trabajando*, *te espera*, está *lista sin leer* (terminó y no la has visto) o *lista*, desde hace cuánto y cuánto contexto lleva usado. El ícono del Dock muestra cuántas te esperan o están sin leer, y rebota si una te espera mientras estás en otra app.
- **También con Codex**: una sesión de Codex se sigue igual que una de Claude Code: estado, *Resumen*, contexto, límites, avisos al teléfono y `codex resume` al reabrir. El panel de *Uso* es solo de Claude Code.
- **Límites de tu plan a la vista**: el panel *Resumen* muestra cuánto llevas usado de la ventana de 5 horas y de la de 7 días. Desde el 80% dice a qué hora se reinicia y avisa también al pie del sidebar. Es lo que informa cada agente: sin consultas a la red ni credenciales.
- **Retomar una sesión en segundos**: el panel *Resumen* muestra en qué paso va (Spec → Tareas → PR → Review → Merge, leído de OpenSpec y del PR/MR), qué te pidió Claude o su último mensaje (clic para verlo completo), el contexto usado (con aviso y un clic para compactar desde el 80%) y los tokens generados, el PR/MR y qué cambió en el código.
- **CI en rojo, directo a Claude**: sigue el CI también en las pestañas que no estás viendo. Si falla, la sesión muestra *✗ CI* y vuelve a quedar sin leer. *Enviar a Claude ›*, en la tarjeta del PR, le manda el final del log de los jobs que fallaron (el log, solo en GitHub Actions).
- **PRs y MRs de GitHub y GitLab juntos** (Cmd+E): *Míos*, *Por revisar* y *Este repo*, con CI, revisores, comentarios y descripción. Filtro por fecha (7 días, 30 días, 90 días, 1 año), clic para abrir y checkout en un worktree. Usa `gh` y `glab`.
- **Diff completo con comentarios para Claude** (Cmd+G): eliges líneas, las comentas y Cardumen le manda todos los comentarios a la sesión de Claude como un solo prompt.
- **Visor de archivos**: Cmd+clic en cualquier ruta, también `src/main.rs:120`, abre el archivo en esa línea, con números de línea y resaltado básico.
- **Avisos al teléfono por Telegram**: si una sesión te espera y no estás en el Mac, te llega un mensaje con la pestaña y lo que Claude quiere hacer. Lo apruebas, lo rechazas o le contestas desde el mismo chat. También te avisa cuando un límite del plan llega al 80%.
- **Uso de Claude Code**: tokens, tareas, tiempo de agente, tokens por día, cuándo trabajas y desglose por modelo y proyecto, leído de los transcripts locales.

  ![Panel de uso de Claude Code](docs/uso.png)
- **Vuelve donde lo dejaste**: al abrirla recupera pestañas, nombres, paneles y carpetas. Donde tenías una sesión de Claude Code, deja escrito `claude --resume` con esa conversación: Enter la retoma, Ctrl+C la descarta.
- **Bienvenida con Tiburoncín** y la información de tu Mac.

## Liviana y privada

- ~50 MB de memoria con 5 pestañas y 6 paneles, menos de 0.5% de CPU en reposo y el primer frame en ~280 ms (Apple M1). A eso se suman las imágenes de la ventana, que dependen de la pantalla: ~34 MB en una Retina.
- `scripts/budget.sh` lo comprueba: abre Cardumen con 5 pestañas de prueba (sin tocar tu sesión) y falla si el primer frame pasa de 300 ms, la memoria de la app de 60 MB o la CPU en reposo de 0.5%, también con la ventana oculta. Las imágenes de la ventana las muestra aparte.
- Sin telemetría. Lo único que sale de tu máquina son las consultas de PR/MR que hace `gh`/`glab` (cada 2 minutos por rama, al terminar un turno de Claude, al volver a la ventana, al abrir el dashboard, al abrir Cmd+P en un repo con worktrees y al enviar a Claude el log de un CI fallido) y, si los configuras, los avisos a tu bot de Telegram.
- El trabajo pesado (git, transcripts, PRs) corre en threads aparte; el panel de uso lee 3.6 GB de transcripts la primera vez (~5 s) y después solo lo nuevo (~30 ms).

## Instalación

Requiere macOS, Rust estable y, para la fuente por defecto, `FiraCode Nerd Font Mono` (si no está, usa Menlo).

```sh
brew install rustup gh            # glab en vez de (o además de) gh para GitLab
rustup default stable
git clone git@github.com:Proskynete/cardumen.git && cd cardumen
scripts/bundle.sh --install       # compila Cardumen.app y la instala en /Applications
scripts/install-hooks.py          # hooks de Claude Code y de Codex, y status line: estados y límites
gh auth login                     # o: glab auth login
```

`install-hooks.py` agrega hooks a `~/.claude/settings.json` y, si usas Codex, a `~/.codex/hooks.json` (con respaldo, sin tocar los que ya tengas). Fuera de Cardumen no hacen nada. Codex te pide aprobarlos la primera vez que lo abras.

También envuelve tu status line de Claude Code: le pasa a Cardumen los límites de tu plan y después ejecuta la que ya tenías, que se sigue viendo igual. Si otra herramienta reemplaza la status line, los límites dejan de actualizarse y desaparecen; vuelve a correr el script.

La primera instalación también crea `~/.config/cardumen/config.toml` con todas las opciones comentadas, y cada instalación, nueva o actualización, deja al lado `config.example.toml` con la lista completa y al día (ver [Configuración](#configuración)).

Para desarrollo: `cargo run --release`.

### Versiones

Los releases se cortan con [release-please](https://github.com/googleapis/release-please): en cada merge a `main` mantiene abierto un PR "chore(main): release X.Y.Z" con la versión en `Cargo.toml` y el [CHANGELOG](CHANGELOG.md), armados a partir de los títulos de los PRs (`feat` sube el minor, `fix` el patch). Al mergear ese PR nace el tag `vX.Y.Z` y el [release](https://github.com/Proskynete/cardumen/releases). Por eso el título de un PR va sin emoji y en formato convencional, `feat(menu): …`; los commits de la rama pueden llevarlo.

## Atajos

Las mismas acciones están en la barra de menús de macOS, con su atajo al lado.

| Teclas | Acción |
|--------|--------|
| Cmd+T / Cmd+W | nueva pestaña / cerrar panel |
| Cmd+D / Cmd+Shift+D | dividir a la derecha / hacia abajo |
| Cmd+Option+Flechas | mover el foco entre paneles |
| Cmd+1…8, Cmd+9 | ir a la pestaña 1–8, a la última |
| Cmd+Shift+[ / ], Ctrl+Tab | pestaña anterior / siguiente |
| Arrastrar, Cmd+Shift+←/→ | mover la pestaña |
| Doble clic (pestaña o título del panel), Cmd+Shift+R | renombrar la pestaña |
| Cmd+J | ir a la sesión que te espera y, después, a las que terminaron y no has visto (otra vez: la siguiente) |
| Cmd+P | ir a una pestaña escribiendo parte de su nombre o proyecto; *Limpiar · rama* borra, previa confirmación, un worktree cuyo PR de GitHub ya se mergeó |
| Cmd+B | mostrar / ocultar el sidebar de sesiones |
| Cmd+I | mostrar / ocultar el panel Resumen |
| Cmd+G | ver el diff completo (clic elige líneas, c comenta, s envía los comentarios a Claude, v ver el archivo) |
| Cmd+E | PRs/MRs de GitHub y GitLab: míos, por revisar, este repo (clic o ⏎ abre, y copia URL, c checkout en worktree, f filtra por fecha, Tab cambia de sección) |
| Cmd+F | buscar en el panel (Enter: anterior, Shift+Enter: siguiente, Esc cierra) |
| Tab, ↓/↑, Enter, Esc | completar carpetas al escribir `cd `, y también archivos con `ls`, `code` u `open` (Tab: el primero; ↓ elige, Esc cierra) |
| Cmd+clic, Cmd+hover | abrir un link / previsualizar una imagen / ver un archivo (también `ruta:línea`) |
| Cmd+U | panel de uso (Esc cierra) |
| Clic en la tarjeta de Claude | ver su último mensaje completo |
| Cmd+C / Cmd+V | copiar / pegar (seleccionar también copia) |
| Cmd+= / Cmd+- / Cmd+0 | tamaño de fuente |
| Cmd+, | abrir `config.toml` |
| Option+←/→, Cmd+←/→, Cmd+⌫ | palabra, inicio/fin de línea, borrar línea |

## Configuración

Opcional, en `~/.config/cardumen/config.toml`. [`config.example.toml`](config.example.toml) lista todas las opciones, comentadas y con su valor por defecto: fuente, scrollback, bienvenida, tecla Meta, ventana de contexto y avisos. `scripts/bundle.sh --install` la copia ahí la primera vez, si no tienes un archivo, y nunca pisa uno existente. En cada instalación, también al actualizar, deja la plantilla completa en `~/.config/cardumen/config.example.toml`, así las opciones nuevas quedan documentadas junto a tu archivo aunque sea antiguo. Descomenta lo que quieras cambiar y reinicia Cardumen.

### Avisos al teléfono (Telegram)

Cuando una sesión te espera y Cardumen no está al frente (o está al frente pero no tocaste teclado ni mouse en todo ese rato), después de `after` segundos (60 por defecto) te llega un mensaje con la pestaña, la herramienta y la descripción que escribió Claude, por ejemplo "Te espera: Bash" / "Corre los tests". Si Claude te hace una pregunta (AskUserQuestion), llega la pregunta con sus opciones. Nunca lleva el comando, que puede tener secretos. Con `done = true` también avisa cuando termina un turno, con el último mensaje de Claude debajo.

Desde el chat puedes:

- tocar **✅ Aprobar** o **❌ Rechazar**, o escribir "ok", "sí", "yes" o "dale" para aprobar y "no" para rechazar;
- escribir cualquier otra cosa: Cardumen se la pasa a Claude en esa pestaña. Si estaba esperando permiso, rechaza el pedido y tu texto pasa a ser la instrucción; si había terminado, es un prompt nuevo.

Solo obedece a tu chat y solo actúa sobre el pedido que viste: si la pestaña ya espera otro, no escribe nada y te manda ese aviso al tiro. Revisa respuestas durante 30 minutos después de cada aviso, y mientras le estés contestando desde Telegram los avisos salen sin esperar `after`.

Para activarlos:

1. En Telegram, crea un bot con [@BotFather](https://t.me/BotFather) (`/newbot`) y escríbele cualquier mensaje.
2. Abre `https://api.telegram.org/bot<TOKEN>/getUpdates` y copia el `chat.id`.
3. Pon el token y el chat en `telegram_token` y `telegram_chat`, dentro de `[notify]`, y reinicia Cardumen.

El token es un secreto: deja el archivo solo para ti (`chmod 600 ~/.config/cardumen/config.toml`). Si algo no llega, `~/Library/Logs/Cardumen/notify.log` registra cada paso (sin el token ni tus textos).

## Cómo está hecho

Rust, `winit` + `wgpu` (Metal) con un renderer propio, `alacritty_terminal` para la emulación, `cosmic-text` para las fuentes y `muda` para la barra de menús. Sin webview.

Lo construí con Claude Code y spec-driven development: cada funcionalidad empezó como un change de [OpenSpec](https://github.com/Fission-AI/OpenSpec) (propuesta, diseño, specs y tareas) antes de escribir código. Las specs vigentes están en [`openspec/specs`](openspec/specs) y la historia de cada cambio en [`openspec/changes/archive`](openspec/changes/archive).
