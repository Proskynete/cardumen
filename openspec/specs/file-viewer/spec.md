# file-viewer Specification

## Purpose
Let the user read any text file that Claude or the shell mentions, at the mentioned line, without leaving Cardumen or opening an editor.
## Requirements
### Requirement: Open a file from a path
Cmd+click on a token in a pane that names an existing regular file SHALL open it in the file viewer. The token can be relative to the pane's working directory, start with `~/`, or be absolute, and can end in `:line` or `:line:col`. Markdown files SHALL keep opening in the Markdown viewer, and images keep their preview. While Cmd is held over such a token, the pointer SHALL be a hand. In the diff viewer, "v" SHALL open the selected file's working-tree version.

#### Scenario: Claude names a line
- **WHEN** Claude's output contains `src/main.rs:120` and the user Cmd+clicks it in a pane whose directory is the repo
- **THEN** the viewer opens `src/main.rs` with line 120 highlighted and in view

#### Scenario: Not a file
- **WHEN** the token names a directory or nothing that exists
- **THEN** nothing opens

### Requirement: Read-only view
The viewer SHALL cover the pane area with the path in its header, show the file in the monospace font with line numbers in a muted gutter, and highlight comments (`//`, `#`, `--`, `/* … */` on one line) in the muted colour and quoted strings in green. Long lines SHALL be cut with `…`. Only visible lines SHALL be drawn. A file over 1 MiB, or with a NUL byte in its first 8 KiB, SHALL show "Archivo demasiado grande" or "Archivo binario" instead. It SHALL scroll with trackpad and wheel, `j`/`k` and arrows by a line, Space/PageDown and Shift+Space/PageUp by a page, Home/End to the ends. Esc SHALL close it, and while open keystrokes other than Esc and Cmd shortcuts SHALL NOT reach any shell. The file SHALL never be modified.

#### Scenario: Rust file
- **WHEN** the viewer shows a line `let x = "hola"; // saludo`
- **THEN** `"hola"` is green and `// saludo` is muted

#### Scenario: Binary
- **WHEN** the user Cmd+clicks `target/release/cardumen`
- **THEN** the viewer shows "Archivo binario"

