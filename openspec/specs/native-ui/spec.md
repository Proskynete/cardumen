# native-ui Specification

## Purpose
Keep the interface around the terminals looking native to macOS: typography, shapes, sidebar rows and the Resumen panel.
## Requirements
### Requirement: Interface typography
All interface text (tabs, sidebar, panel, pane headers) SHALL use the system font (SF Pro) with a size hierarchy: panel title 16 pt bold, row titles 13 pt semibold, body 12–12.5 pt, metadata 11–11.5 pt, uppercase group/section labels 11 pt semibold. Terminal text and file paths SHALL stay in the configured monospace font. Text that does not fit SHALL end in `…`.

#### Scenario: Long tab title
- **WHEN** a tab title is wider than its pill
- **THEN** it is cut with `…` inside the pill

### Requirement: Shapes
The renderer SHALL draw anti-aliased rounded rectangles and circles. Tabs SHALL be 8-pt rounded pills (active: lighter fill). Panes SHALL be 12-pt rounded cards on a darker gutter, each with a 26-pt header showing its title, branch and a close button; when a tab has more than one pane, the focused pane SHALL have a 1.5-pt accent ring. Badges SHALL be 6-pt rounded pills tinted with their colour.

#### Scenario: Split tab
- **WHEN** a tab has two panes and the right one is focused
- **THEN** the right card has an accent ring and the left does not

#### Scenario: Close from header
- **WHEN** the user clicks × in a pane header
- **THEN** that pane closes as with Cmd+W

### Requirement: Sidebar rows
Session rows SHALL be 10-pt rounded, with a coloured status dot, the title and a step badge on the first line, the state and elapsed time on the second, and the branch and PR/MR on the third. The summary SHALL be two tinted pills ("N te espera", "N trabajando").

#### Scenario: Waiting session
- **WHEN** a session is waiting
- **THEN** its dot, state text and summary pill use the warm colour

### Requirement: Resumen panel
The panel SHALL have a title and a Resumen / Cambios switch. Resumen SHALL draw the step pipeline as a rail with circles (done: filled green; current: accent ring with halo; future: hollow), and show Claude's ask or last message and the PR/MR in rounded cards, plus a change summary with coloured counts. Cambios SHALL list every changed file (up to 30) with its counts.

The title and the switch SHALL stay at the top of the panel and the context and limits at the bottom; what is between them SHALL scroll with the wheel or the trackpad when it does not fit, and SHALL NOT take clicks where it is covered. Changing the pane or the tab of the panel SHALL go back to the top. The wheel over the panel SHALL NOT scroll a terminal.

#### Scenario: Window too short for the panel
- **WHEN** the summary is taller than the room between the switch and the footer, and the user scrolls over the panel
- **THEN** the summary moves until its end is above the footer, and the title, the switch and the footer stay in place

#### Scenario: Switch to Cambios
- **WHEN** the user clicks "Cambios"
- **THEN** the panel lists the changed files instead of the summary


### Requirement: Menu bar
The app SHALL install a macOS menu bar with the menus Cardumen, Archivo, Edición, Ver, Ventana and Ayuda. Every action that has a Cmd shortcut listed in the README's Atajos table, except tab numbers, tab moving, pane focus and Ctrl+Tab, SHALL appear as a menu item with that shortcut shown next to it, and SHALL run the same code as the key. "Acerca de Cardumen" SHALL show the crate version. Ventana SHALL be the system windows menu and Ayuda the system help menu (with the Help search field). Copiar, Pegar and Salir SHALL be the app's own items, not AppKit's, so pasting respects the open view and quitting saves the session.

#### Scenario: Menu item while a view is open
- **WHEN** the search box is open and the user picks Edición ▸ Pegar (or presses Cmd+V)
- **THEN** the clipboard's first line goes into the search query, not the shell

#### Scenario: Quit from the menu
- **WHEN** the user picks Cardumen ▸ Salir de Cardumen
- **THEN** the session file is saved before the app exits, as with Cmd+Q
