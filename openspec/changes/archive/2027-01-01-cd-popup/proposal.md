## Why

Typing `cd ` in Cardumen and pressing Tab shows zsh's native column listing: with `GLOB_DOTS` on it lists every hidden entry too, and the list is text in the scrollback, not something you pick from. Warp shows a floating list of the visible folders under the cursor, filtered as you type, and fills the name in. That is the one thing from Warp the terminal still lacks.

## What Changes

- **A folder popup under the cursor.** While the shell is at its prompt and the command line reads `cd <partial>` (also `z` and `pushd`), Cardumen shows a floating list of the matching directories, filtered as you type. Hidden folders appear only when the partial name starts with `.`.
- **Pick with the keyboard.** Tab fills in the first match; ↓ selects a row, ↑/↓ move, Enter or Tab fill in the selected row; Esc drops the selection and hides the popup until the word changes. Until a row is selected, every other key still goes to zsh (Enter runs the command, ↑ is history, Esc is zsh's).
- **Nothing changes in zsh.** Cardumen reads the command line from the pane's grid and types the completion into the PTY, so autosuggestions, syntax highlighting and `alias cd=z` keep working.

## Capabilities

### New Capabilities
- `cd-popup`: the folder list under the cursor for `cd`, `z` and `pushd`.

## Impact

`src/main.rs` (one overlay drawn with `Chrome`, like the switcher; keys routed to it only while it has a selection), one new module for the pure parts (reading the command line from a row, listing and ranking folders, the bytes to type). Reuses `fuzzy::score`, `input::shell_escape`, `Session::cwd`. No new dependencies or threads; one `proc_pidinfo` call when the line looks like a `cd`. The README shortcut table gains the popup keys.
