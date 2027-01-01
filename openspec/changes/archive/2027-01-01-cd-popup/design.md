## Context

Cardumen has no line editor: `input::encode` turns each key into bytes for the PTY and zsh edits the line. `alacritty_terminal` has no OSC 133 (prompt marks) and `Session` runs alacritty's own event loop, so Cardumen cannot see escapes zsh might send. What it can see is the grid (`Term::grid`, `bounds_to_string`), the cursor, `TermMode::ALT_SCREEN`, and the shell's real directory (`Session::cwd`, via `proc_pidinfo`). The quick switcher (`Switcher`, `switcher_chrome`, `switcher_key`) is the pattern for a box drawn over the panes with its own keys; `fuzzy::score` ranks; `input::shell_escape` escapes paths.

## Goals / Non-Goals

**Goals:** a Warp-like folder list for `cd` that needs no change to the user's `.zshrc`; visible folders by default, hidden ones on demand; never steals a key from zsh unless the user has clearly entered the list; zero cost when nobody is typing a `cd` (the perf budget: 0% idle CPU).

**Non-Goals (v1):** paths for other commands (`ls`, `code`, `open`), files, command or option completion, zsh's own completions (`compadd`), history or frecency ranking, shell integration marks, bash/fish.

**Anti-goals:** a popup inside vim, Claude Code or any running program; a popup that eats Enter or ↑ when the user did not ask for it; polling the grid or the process tree while idle.

## Approaches

1. **Read the grid (chosen).** On each redraw of the focused pane, read the cursor row up to the cursor and parse the last two words. No shell changes, ~0 cost when the line is not a `cd`. Limit: a command wrapped over several rows or a `cd` inside quotes can confuse it.
2. **Shell integration.** Inject a zsh snippet that emits prompt marks and read the PTY with Cardumen's own thread to catch them before alacritty. Exact, but replaces alacritty's event loop and needs every user's zsh to source the snippet.
3. **Own line editor (Warp).** Rejected: breaks zsh-autosuggestions, zsh-syntax-highlighting and zsh's editing.

## Decisions

- **Trigger.** After each `Event::Wakeup` redraw of the focused pane, with the pane scrolled to the bottom (`display_offset == 0`), and only if: the pane is not in `ALT_SCREEN`; the pane has no Claude session (`Pane::claude` is `None`); the shell owns the terminal foreground: `proc_pidinfo(PROC_PIDTBSDINFO)` on `Session::pid` reports `pbi_pgid == e_tpgid` (called only once the text matches, see below). "No child processes" was rejected: Powerlevel10k keeps `gitstatusd` as a child of every idle zsh, and background or stopped jobs would also block the popup forever. Text = the cursor row's cells from column 0 to the cursor, trimmed on the right only. Split on whitespace: the popup opens when the second-to-last word is `cd`, `z` or `pushd` and the cursor sits right after the last word, or right after the command plus one space (empty partial). Anything else closes the popup. The prompt itself (p10k's `❯`, `~`, git segment) is simply earlier words and is ignored.
- **The partial word.** `dir part` = everything up to and including the last `/` (may be empty, `~/…` expands to `$HOME`, an absolute path stands alone, a relative one is joined to `Session::cwd()`); `prefix` = the rest. Entries are the directories of `dir part` (symlinks to directories count), ranked by `fuzzy::score(prefix, name)` then by name; an empty prefix lists them all in name order. Hidden (`.`-leading) entries are included only when `prefix` starts with `.`. At most 8 rows (same as the switcher). No rows → no popup. The listing runs on the UI thread with `read_dir`: a home folder with a few hundred entries is well under a frame. shortcut: no cache, every redraw relists; add a `(dir, mtime)` cache if a large folder makes typing lag.
- **Keys.** The popup has a selection `Option<usize>`, starting at `None`. With no selection, only Tab is consumed (fills in row 0); every other key goes to zsh, Esc included (zsh vi-mode and Meta bindings need it), so until the user presses ↓ the popup is display only. ↓ with no selection selects row 0 and is consumed; thereafter ↑/↓ move (↑ from row 0 clears the selection), Enter and Tab fill in the selected row, Esc clears the selection and closes the popup until the partial word changes. Any key that changes the line resets the selection to `None`. Keys route to the popup after `switcher`/`search` in the key handler, before the pane.
- **Filling in.** Cardumen types into the PTY: one `\x7f` (Backspace) per char of `prefix`, then `shell_escape(name)` followed by `/`. Typing instead of editing the grid keeps zsh (and its plugins) the source of truth; backspacing the prefix lets a fuzzy match replace it. The popup then reopens for the new folder on the next redraw, which gives Warp's descend-into-subfolder flow for free.
- **Drawing.** One `Chrome` box anchored at the start column of the partial word on the row below the cursor (above it if fewer than 8 rows fit below), rows of `row_h = 28 px × scale`: a Nerd Font folder glyph, the name, and a dim `/`. Selected row uses `SELECTED`, like the switcher. The box clips to the pane's rect. Mouse: click on a row fills it in; clicks elsewhere behave as today.
- **Module split.** `src/complete.rs` holds the pure parts with tests: `parse_line(text_up_to_cursor) -> Option<Request { dir_part, prefix }>`, `candidates(dir, prefix, hidden) -> Vec<String>` over an injected listing, `type_bytes(prefix, name) -> Vec<u8>`. `main.rs` holds the state (`Option<Popup { request, items, sel, rows: Vec<Rect>, dismissed_for: Option<String> }>`), the trigger, keys and chrome. `session.rs` gains `has_children(pid) -> bool` next to `cwd_of`.

## Risks / Trade-offs

- [A wrapped command line] → only the cursor row is read; a `cd` whose argument starts on the previous row gets no popup. Acceptable for v1; reading back over `WRAPLINE` rows is the upgrade.
- [`cd` typed inside a program that keeps the shell in the foreground group, e.g. a function reading input] → the popup would show, but every key still reaches the program until the user presses ↓ or Tab.
- [`proc_pidinfo` cost per keystroke] → called only when the row already parses as a `cd`; one syscall.
- [`read_dir` on a slow mount (`/Volumes/...`, an iCloud folder not downloaded)] → the window stalls while the line reads `cd` there. shortcut: accepted for v1; move the listing to a thread if it bites.
- [Hidden folders via `.` only] → matches the request ("visibles por defecto, ocultos si pido"); no config key.
- [Tab no longer reaches zsh while the popup shows rows] → with no rows Tab passes through, so zsh completion stays available for everything else.
