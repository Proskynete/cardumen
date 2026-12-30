# Barra de menús nativa de macOS

Fecha: 2026-12-29

## Intención

Cardumen abre sin menú: la barra de macOS muestra solo Apple y "Cardumen". Se quiere la barra típica de una app Mac, con los menús estándar (Acerca de con la versión, Ventana, Ayuda) y menús propios que muestren las acciones y sus atajos. El menú es la forma Mac de descubrir atajos; hoy solo están en el README.

## Objetivos

- Menús: Cardumen, Archivo, Edición, Ver, Ventana, Ayuda, en español como el resto de la UI.
- Cada ítem con atajo dispara exactamente la misma acción que hoy dispara la tecla.
- "Acerca de Cardumen" muestra la versión del crate.

## No objetivos

- Menús contextuales (clic derecho).
- Ítems dinámicos (lista de pestañas, sesiones).
- Cmd+1…9, Cmd+Option+flechas, Cmd+Shift+[ ]: siguen solo como teclas; no van al menú.
- Linux o Windows: el menú se compila solo en macOS, como `dock.rs`.

## Restricciones

- En macOS, un ítem de menú con atajo captura la tecla antes de que winit la vea (`performKeyEquivalent` del menú principal corre antes de `keyDown`). Por eso cada atajo que aparezca en el menú debe enrutarse al mismo código que `shortcut()`.
- Los ítems predefinidos Copiar/Pegar de AppKit mandan `copy:`/`paste:` al first responder; la vista de winit no los implementa. Copiar y Pegar son ítems propios enrutados a `copy()`/`paste()`.
- Salir es un ítem propio enrutado a `event_loop.exit()`, para que `exiting()` siga guardando la sesión.
- El proyecto ya usa Option como Meta (`with_option_as_alt`): ningún ítem lleva Option en su atajo.

## Enfoques considerados

1. **`muda` (elegido).** Crate de Tauri sobre el mismo `objc2` que ya linkea el proyecto. Trae ítems predefinidos (Acerca de, Ocultar, Servicios, Minimizar, Zoom) y entrega los clics por un handler global que reenviamos al event loop con `EventLoopProxy`.
2. **`NSMenu` directo con `objc2-app-kit`.** Sin dependencia nueva, pero cada ítem necesita un target/selector, es decir una clase Objective-C propia con `define_class!`. Más código y más frágil que lo que ahorra.
3. **Menú mínimo sin atajos** (Cardumen, Ventana, Ayuda). Evita el refactor, pero deja la mayoría de las acciones fuera del menú, que es justamente lo que se pide.

## Diseño

**Dependencia:** `muda = "0.22"` en `Cargo.toml`.

**Acciones.** `shortcut()` en `src/main.rs` hoy mezcla la lectura de la tecla con la acción. Se parte en dos: un `enum Action` (NewTab, ClosePane, SplitRight, SplitDown, Rename, Copy, Paste, Find, Switcher, JumpWaiting, Sidebar, Panel, Diff, Prs, Usage, FontBigger, FontSmaller, FontReset, Settings, Quit) y `fn act(&mut self, action: Action, event_loop: &ActiveEventLoop)` con el cuerpo del `match` actual. `shortcut()` queda como mapa tecla→`Action` y llama a `act`. Las teclas que no van al menú (tabs numeradas, mover pestaña, foco entre paneles, Ctrl+Tab) siguen en `shortcut()` tal cual.

**Módulo `src/menu.rs`.** `pub fn install()` construye el menú y llama a `init_for_nsapp()`; se llama en `resumed`, cuando NSApp ya existe. Cada ítem propio tiene como `MenuId` el nombre de su `Action`; `Action::from_id(&str) -> Option<Action>` vive junto al enum. En `main()`, después de `create_proxy()`, `MenuEvent::set_event_handler` reenvía cada evento como `UserEvent::Menu(MenuId)`; `user_event` lo convierte con `from_id` y llama a `act`.

**Menús e ítems:**

- **Cardumen:** Acerca de Cardumen (predefinido, con `AboutMetadata`: nombre, versión `CARGO_PKG_VERSION`, sitio `CARGO_PKG_REPOSITORY`) · Ajustes… ⌘, (abre `~/.config/cardumen/config.toml` con `open -t`; si no existe, abre la carpeta) · Servicios · Ocultar Cardumen ⌘H · Ocultar otros · Mostrar todo · Salir ⌘Q.
- **Archivo:** Nueva pestaña ⌘T · Cerrar panel ⌘W · Dividir a la derecha ⌘D · Dividir hacia abajo ⇧⌘D · Renombrar pestaña ⇧⌘R.
- **Edición:** Copiar ⌘C · Pegar ⌘V · Buscar en el panel ⌘F.
- **Ver:** Sidebar de sesiones ⌘B · Panel Resumen ⌘I · Diff ⌘G · PRs y MRs ⌘E · Uso ⌘U · Ir a la sesión que espera ⌘J · Ir a una pestaña… ⌘P · Aumentar fuente ⌘= · Reducir fuente ⌘- · Tamaño original ⌘0.
- **Ventana:** Minimizar ⌘M · Zoom (predefinidos).
- **Ayuda:** Atajos de teclado (README, sección de atajos) · Cardumen en GitHub · Reportar un problema (`issues/new`). Todos vía `links::open`.

**Prueba.** Un test unitario de ida y vuelta: todo `Action` sobrevive `from_id(id())`. Lo demás se verifica a mano en el bundle: cada ítem del menú hace lo mismo que su tecla.

## Queda al constructor

Nombres exactos de los ítems en español y el orden dentro de cada menú si algo no cabe; la firma exacta de `act` si `event_loop` solo lo necesita Salir y Cerrar panel.
