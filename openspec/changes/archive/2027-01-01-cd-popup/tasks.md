# cd popup Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Warp-like folder list under the cursor when the command line reads `cd <partial>`, filled in by typing into the PTY.

**Architecture:** `src/complete.rs` holds the pure parts (parse the cursor row, rank folders, the bytes to type) with tests. `src/main.rs` adds a `Popup` next to `Switcher`: refreshed on each redraw of the focused pane from the grid, drawn as `Chrome` after the switcher, and consulted in the key and mouse handlers before the key reaches the pane. `src/session.rs` adds the foreground-group check.

**Tech Stack:** Rust 2024, `alacritty_terminal` 0.26 (grid, `TermMode`), `libc::proc_pidinfo`, existing `fuzzy::score`, `input::shell_escape`, `Chrome`.

**Spec:** `openspec/changes/cd-popup/design.md`, `proposal.md`, `specs/cd-popup/spec.md`.

## Global Constraints

- No new dependencies, threads or polling: the popup is computed only inside the redraw the PTY already requested; `scripts/budget.sh` (0.5% idle CPU, 60 MB) must still pass.
- Commands that trigger: exactly `cd`, `z`, `pushd`. At most 8 rows. Hidden entries only when the prefix starts with `.`.
- No key is consumed while `sel == None` except Tab (and only when the popup has rows).
- Rust: `cargo test`, `cargo clippy` clean; comments explain the why only; commit messages in English with the project's emoji conventional style (`✨ feat(scope): …`).

## Review Focus

1. A partial word containing a space escaped with `\` (`cd My\ Fo`): the prefix is `My\ Fo`; the backspace count must be the on-screen char count (`6`), not the unescaped length. Pinned in Task 1 (`type_bytes` test) and Task 2 (`parse_line` keeps the backslash).
2. A wide character in the partial word (`cd 日本`): the grid has a spacer cell after each; the row reader must skip `WIDE_CHAR_SPACER` so the prefix is `日本` and 2 backspaces are typed. Pinned in Task 3's row-reader test.
3. The cursor row is a wrapped continuation (`WRAPLINE` on the previous row's last cell) and the `cd` sits on the previous row: v1 shows nothing. Pinned in Task 2: `parse_line("Desktop")` is `None`.
4. A row that reads `cd` at the very start with no prompt (a plain `sh -c` or a stripped prompt): still triggers. Pinned in Task 2.
5. A folder name that is only a symlink to a directory, and a broken symlink: the first is listed, the second is not. Pinned in Task 1 (`candidates` over an injected listing takes `is_dir` from the caller; Task 4 feeds `metadata().is_dir()`, which follows links).

---

### Task 1: Pure ranking and typing (`src/complete.rs`)

**Files:**
- Create: `src/complete.rs`
- Modify: `src/main.rs:1-19` (add `mod complete;`)

**Interfaces:**
- Produces:
  - `pub fn candidates(prefix: &str, entries: impl IntoIterator<Item = String>) -> Vec<String>`: directory names only (caller filters), hidden ones dropped unless `prefix.starts_with('.')`, ranked by `fuzzy::score(prefix, name)` descending then name ascending; empty prefix keeps every (non-hidden) name in name order; at most `ROWS` (= 8).
  - `pub const ROWS: usize = 8;`
  - `pub fn type_bytes(prefix: &str, name: &str) -> Vec<u8>`: `prefix.chars().count()` times `0x7f`, then `input::shell_escape(name)` and `/`.

- [x] **Step 1: Write the failing tests** at the bottom of `src/complete.rs` (`#[cfg(test)] mod tests`):

```rust
fn names(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

#[test]
fn empty_prefix_lists_visible_in_order() {
    let got = candidates("", names(&["Music", ".ssh", "Desktop", "Applications"]));
    assert_eq!(got, names(&["Applications", "Desktop", "Music"]));
}

#[test]
fn dot_prefix_lists_only_hidden() {
    let got = candidates(".c", names(&["Claude", ".config", ".cache", ".ssh"]));
    assert_eq!(got, names(&[".cache", ".config"]));
}

#[test]
fn fuzzy_ranks_prefix_first_and_caps_rows() {
    let all: Vec<String> = (0..12).map(|i| format!("dir{i}")).chain(names(&["Desktop", "dsk-notes"])).collect();
    let got = candidates("dsk", all);
    assert_eq!(got[0], "dsk-notes");
    assert_eq!(got[1], "Desktop");
    assert_eq!(got.len(), 2);
    assert_eq!(candidates("", (0..12).map(|i| format!("d{i:02}"))).len(), ROWS);
}

#[test]
fn type_bytes_backspaces_prefix_chars_and_escapes() {
    assert_eq!(type_bytes("dsk", "Desktop"), b"\x7f\x7f\x7fDesktop/".to_vec());
    assert_eq!(type_bytes("My\\ Fo", "My Folder"), b"\x7f\x7f\x7f\x7f\x7f\x7fMy\\ Folder/".to_vec());
    assert_eq!(type_bytes("日本", "日本語"), "\u{7f}\u{7f}日本語/".as_bytes().to_vec());
    assert_eq!(type_bytes("", "a"), b"a/".to_vec());
}
```

- [x] **Step 2: Run to verify they fail**

Run: `cargo test complete:: 2>&1 | tail -5`
Expected: compile error, `candidates` and `type_bytes` not found.

- [x] **Step 3: Implement `ROWS`, `candidates`, `type_bytes` in `src/complete.rs`** with a module doc line (`//! Folder completion for cd: …`). Note `fuzzy::score("", _)` returns a score for every name; ranking with an empty prefix must still be name order, so sort by `(Reverse(score), name)` only when the prefix is non-empty.

- [x] **Step 4: Run tests**

Run: `cargo test complete:: 2>&1 | tail -5`
Expected: `test result: ok. 4 passed`

- [x] **Step 5: Commit**

```bash
git add src/complete.rs src/main.rs
git commit -m "✨ feat(complete): rank folders and the bytes that fill one in"
```

### Task 2: Parse the cursor row (`src/complete.rs`)

**Files:**
- Modify: `src/complete.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, PartialEq, Eq, Debug)] pub struct Request { pub dir: String, pub prefix: String, pub start_col: usize }`: `dir` is the typed directory part up to and including the last `/` (may be empty), `prefix` the rest, `start_col` the column where `prefix` starts (chars from the row start).
  - `pub fn parse_line(row: &str) -> Option<Request>`: `row` is the cursor row from column 0 to the cursor, already stripped of wide-char spacers. Rules: trailing spaces are kept (they decide the empty-partial case); split on spaces; if the row ends with a space, the last word must be one of `cd`/`z`/`pushd` and the request is `{dir: "", prefix: "", start_col: row.chars().count()}`; else the second-to-last word must be one of those, and the last word is the partial (`dir`/`prefix` split at its last `/`). A `\ ` inside the partial keeps the word together (walk backwards: a space preceded by `\` does not end the word).
  - `pub fn resolve(dir: &str, cwd: &std::path::Path, home: &std::path::Path) -> std::path::PathBuf`: `""` → `cwd`; `~` or `~/…` → `home` joined; absolute stays; relative joins `cwd`.

- [x] **Step 1: Write the failing tests**

```rust
#[test]
fn parse_cd_with_prompt() {
    let r = parse_line("~ ❯ cd Des").unwrap();
    assert_eq!(r, Request { dir: "".into(), prefix: "Des".into(), start_col: 7 });
    assert_eq!(parse_line("~ ❯ cd ").unwrap(), Request { dir: "".into(), prefix: "".into(), start_col: 7 });
    assert_eq!(parse_line("cd src/re").unwrap(), Request { dir: "src/".into(), prefix: "re".into(), start_col: 7 });
    assert_eq!(parse_line("❯ z ~/pro").unwrap(), Request { dir: "~/".into(), prefix: "pro".into(), start_col: 6 });
    assert_eq!(parse_line("pushd /usr/lo").unwrap().dir, "/usr/");
}

#[test]
fn parse_rejects_other_lines() {
    assert!(parse_line("~ ❯ ls Des").is_none());
    assert!(parse_line("~ ❯ cd").is_none());
    assert!(parse_line("~ ❯ cd a b").is_none());
    assert!(parse_line("Desktop").is_none());
    assert!(parse_line("").is_none());
    assert!(parse_line("echo cd ").is_some_and(|r| r.prefix.is_empty()), "the word before the space decides");
}

#[test]
fn parse_keeps_escaped_spaces() {
    let r = parse_line("cd My\\ Fo").unwrap();
    assert_eq!(r.prefix, "My\\ Fo");
    assert_eq!(r.start_col, 3);
}

#[test]
fn resolve_dirs() {
    use std::path::{Path, PathBuf};
    let (cwd, home) = (Path::new("/w"), Path::new("/Users/me"));
    assert_eq!(resolve("", cwd, home), PathBuf::from("/w"));
    assert_eq!(resolve("src/", cwd, home), PathBuf::from("/w/src/"));
    assert_eq!(resolve("~/", cwd, home), PathBuf::from("/Users/me/"));
    assert_eq!(resolve("/usr/", cwd, home), PathBuf::from("/usr/"));
}
```

- [x] **Step 2: Run to verify they fail**

Run: `cargo test complete:: 2>&1 | tail -5`
Expected: compile error, `parse_line`/`Request`/`resolve` not found.

- [x] **Step 3: Implement `Request`, `parse_line`, `resolve`** in `src/complete.rs`. `parse_line` works on `Vec<char>` so `start_col` counts chars, not bytes.

- [x] **Step 4: Run tests**

Run: `cargo test complete:: 2>&1 | tail -5`
Expected: `8 passed`

- [x] **Step 5: Commit**

```bash
git add src/complete.rs
git commit -m "✨ feat(complete): read the cd request from the cursor row"
```

### Task 3: Foreground check and row reader

**Files:**
- Modify: `src/session.rs` (after `cwd_of`, line ~170)
- Modify: `src/complete.rs`

**Interfaces:**
- Produces:
  - `pub fn in_foreground(pid: u32) -> bool` in `src/session.rs`: `proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &mut libc::proc_bsdinfo, size)`; true iff the call fills `size` bytes and `info.pbi_pgid == info.e_tpgid`. Same SAFETY comment style as `cwd_of`.
  - `pub fn cursor_row<L: alacritty_terminal::event::EventListener>(term: &alacritty_terminal::Term<L>) -> Option<String>` in `src/complete.rs`: `None` if `term.mode()` contains `TermMode::ALT_SCREEN` or `term.grid().display_offset() != 0`; else the chars of `grid[cursor.point.line]` from column 0 to `cursor.point.column` (exclusive), skipping cells flagged `WIDE_CHAR_SPACER | LEADING_WIDE_CHAR_SPACER`.

- [x] **Step 1: Write the failing tests**

In `src/session.rs` tests (they already spawn real shells; use the `start`/`ready`/`wait` helpers):

```rust
#[test]
fn foreground_follows_the_shell() {
    let (s, _rx) = start(80);
    ready(&s);
    assert!(in_foreground(s.pid()), "idle shell owns the tty");
    s.write(b"cat\n".to_vec());
    wait("cat in foreground", 5, || !in_foreground(s.pid()));
    s.write(vec![0x03]);
    wait("shell back", 5, || in_foreground(s.pid()));
}
```

In `src/complete.rs` tests, with two local helpers: `term_with(text) -> Term<VoidListener>` builds a `Term::new` of 40×5 (`alacritty_terminal::event::VoidListener`, a `Dimensions` impl like `GridSize` in `session.rs`) and `advance(term, bytes)` runs `ansi::Processor::<ansi::StdSyncHandler>::new().advance(term, bytes)` as `session.rs:126` does for the banner:

```rust
#[test]
fn cursor_row_reads_up_to_the_cursor_skipping_spacers() {
    let mut term = term_with("~ ❯ cd 日本");  // helper: advance bytes into a fresh Term
    assert_eq!(cursor_row(&term).as_deref(), Some("~ ❯ cd 日本"));
    advance(&mut term, b"\x1b[?1049h");  // alternate screen
    assert_eq!(cursor_row(&term), None);
}
```

- [x] **Step 2: Run to verify they fail**

Run: `cargo test in_foreground cursor_row 2>&1 | tail -5`
Expected: compile errors for the two missing functions.

- [x] **Step 3: Implement `in_foreground` and `cursor_row`.**

- [x] **Step 4: Run tests**

Run: `cargo test session:: complete:: 2>&1 | tail -5`
Expected: all pass (the session tests take a few seconds).

- [x] **Step 5: Commit**

```bash
git add src/session.rs src/complete.rs
git commit -m "✨ feat(complete): foreground check and cursor-row reader"
```

### Task 4: Popup state, refresh on redraw, fill-in (`src/main.rs`)

**Files:**
- Modify: `src/main.rs` (struct `App` near `switcher: Option<Switcher>` at ~233; `RedrawRequested` at ~3036; new methods next to `toggle_switcher` ~1553)

**Interfaces:**
- Consumes: `complete::{parse_line, resolve, candidates, cursor_row, type_bytes, Request, ROWS}`, `session::in_foreground`, `Session::cwd`.
- Produces:
  - `struct Popup { request: Request, items: Vec<String>, sel: Option<usize>, rows: Vec<Rect>, anchor: (usize, usize) }` with `anchor` = (start_col, cursor line in the viewport). Field `popup: Option<Popup>` on `App`.
  - `popup_dismissed: Option<String>` on `App`: the prefix for which Esc hid the popup.
  - `fn refresh_popup(&mut self)`: called at the top of the non-usage `RedrawRequested` branch (before `chrome()`), only for the focused pane. Computes the new `Option<Popup>`: `None` unless the pane has `claude.is_none()`, `cursor_row` is `Some`, `parse_line` is `Some`, `popup_dismissed != Some(prefix)`, `in_foreground(pid)`, and `candidates` over `read_dir(resolve(dir, cwd, home))` entries whose `metadata().is_dir()` is non-empty. Keeps `sel` and `rows` when the new `request` equals the old one. Clears `popup_dismissed` when the prefix changes.
  - `fn popup_fill(&mut self, i: usize)`: writes `type_bytes(&request.prefix, &items[i])` to the focused session, sets `popup = None`, `reset_blink`, `request_redraw`.

- [x] **Step 1: Add the state and `refresh_popup`**, and call `st.refresh_popup();` as the first line of the non-usage `RedrawRequested` branch, before `let chrome = st.chrome();`.

- [x] **Step 2: Add `popup_fill`.**

- [ ] **Step 3: Check by hand**

Run: `cargo run` then in a pane type `cd ` and, in a debug print or the next task's chrome, confirm `popup.items` lists visible folders; type `.` and confirm hidden ones. Run `vim`, type `cd `, confirm `popup` stays `None`. (If Task 5 is done in the same session, verify visually instead.)

- [x] **Step 4: Commit**

```bash
git add src/main.rs
git commit -m "✨ feat(nav): cd popup state refreshed from the cursor row"
```

### Task 5: Draw the popup and route keys and clicks

**Files:**
- Modify: `src/main.rs` (`switcher_chrome` neighbourhood ~1676; key handler ~2736 just before `st.shortcut(...)`; `MouseInput` ~2808 after the switcher block; `RedrawRequested` ~3036 where `overlay` is built)
- Modify: `README.md:50-70` (shortcut table)

**Interfaces:**
- Consumes: `Popup`, `popup_fill`, `label`, `Chrome`, `theme::{FOREGROUND, MUTED}`, `PANEL`, `HAIRLINE`, `SELECTED`, `grid_origin`, `fonts.cell_w/cell_h`, `fonts.run`.
- Produces:
  - `fn popup_chrome(&mut self) -> Vec<Chrome>`: empty when `popup` is `None` or an overlay/usage view is open. Box at `x = origin.x + anchor.0 * cell_w`, `y = origin.y + (anchor.1 + 1) * cell_h`, `row_h = 28 * s`, `h = rows * row_h + 8 * s`, `w = max(140 * s, widest name run + 56 * s)`, clamped so the box stays inside the pane rect (shift left; place above the cursor row when it does not fit below). Each row: folder glyph `""` (nf-fa-folder) in `Face::Mono` at `x + 10 * s`, the name at `x + 30 * s` in `Face::Sans` 13 px, then `/` in `MUTED`. Selected row gets a `Chrome::Round` in `SELECTED`. Stores the row rects in `popup.rows`.
  - `fn popup_key(&mut self, key: &Key) -> bool`: returns true when consumed. Table: `sel == None`: Tab → `popup_fill(0)`, true; ↓ → `sel = Some(0)`, true; else false. `sel == Some(i)`: ↑ → `Some(i-1)` or `None` at 0; ↓ → `min(i+1, n-1)`; Enter/Tab → `popup_fill(i)`; Esc → `popup_dismissed = Some(prefix)`, `popup = None`; any other key → `sel = None` and false (the key goes on to the shell). Every true path calls `request_redraw`.

- [x] **Step 1: Write the failing test** for the key table as a pure function so it is testable without a window: factor the table into `complete::next_sel(sel: Option<usize>, n: usize, key: PopupKey) -> SelStep` with `#[derive(Clone, Copy, PartialEq, Eq, Debug)] enum PopupKey { Up, Down, Enter, Tab, Esc, Other }` and `#[derive(PartialEq, Eq, Debug)] enum SelStep { Select(Option<usize>), Fill(usize), Dismiss, Pass }`:

```rust
#[test]
fn key_table() {
    use PopupKey::*; use SelStep::*;
    assert_eq!(next_sel(None, 3, Tab), Fill(0));
    assert_eq!(next_sel(None, 3, Down), Select(Some(0)));
    assert_eq!(next_sel(None, 3, Enter), Pass);
    assert_eq!(next_sel(None, 3, Esc), Pass);
    assert_eq!(next_sel(Some(0), 3, Up), Select(None));
    assert_eq!(next_sel(Some(2), 3, Down), Select(Some(2)));
    assert_eq!(next_sel(Some(1), 3, Enter), Fill(1));
    assert_eq!(next_sel(Some(1), 3, Esc), Dismiss);
    assert_eq!(next_sel(Some(1), 3, Other), Pass);
}
```

- [x] **Step 2: Run to verify it fails**

Run: `cargo test key_table 2>&1 | tail -3`
Expected: compile error.

- [x] **Step 3: Implement `next_sel`** in `src/complete.rs`; `popup_key` in `main.rs` maps `Key` → `PopupKey` (Tab, ArrowUp, ArrowDown, Enter, Escape, else Other; any key with Cmd held is `Other` so shortcuts keep working) and applies the `SelStep` (`Pass` with `Other` also sets `sel = None`).

- [x] **Step 4: Run test**

Run: `cargo test key_table 2>&1 | tail -3`
Expected: `1 passed`

- [x] **Step 5: Wire it.** In the key handler, after the `st.overlay()` block and before `st.shortcut(...)`: `if st.popup.is_some() && st.popup_key(&event.logical_key) { return; }`. In `MouseInput`, after the switcher block: if pressed and a `popup.rows` rect contains `(x, y)`, `popup_fill(i)` and return. In `RedrawRequested`: `let mut overlay = st.switcher_chrome(); overlay.extend(st.popup_chrome());`.

- [ ] **Step 6: Check by hand** (`cargo run`, a pane in `~`):
  - `cd ` → box lists visible folders under the cursor; `.` → hidden ones; `dsk` → `Desktop/` first.
  - Tab → line reads `cd Desktop/` and the box shows Desktop's folders.
  - `cd pro` then Enter with no selection → the shell runs it.
  - ↓ ↓ Enter → third row filled in. ↓ then Esc → box hidden; type a char → box back.
  - `cd ` at a wrapped long prompt row near the bottom of the pane → box opens above the cursor.
  - In `vim` or Claude Code, type `cd ` → no box.
  - `scripts/budget.sh` passes.

- [x] **Step 7: README** shortcut table, one row: `| Tab, ↓/↑, Enter, Esc | completar carpetas al escribir \`cd \` (Tab: la primera; ↓ elige, Esc cierra) |`.

- [x] **Step 8: Commit**

```bash
git add src/main.rs src/complete.rs README.md
git commit -m "✨ feat(nav): folder popup under the cursor for cd"
```

### Task 6: Verify and finish

- [x] `cargo test 2>&1 | tail -3` → all pass; `cargo clippy 2>&1 | tail -3` → no warnings.
- [x] `scripts/budget.sh` → passes.
- [x] Mark the boxes in this file, then follow `openspec-archive-change` when merged.
