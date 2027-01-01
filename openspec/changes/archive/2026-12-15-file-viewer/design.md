## Context

`DocView { title, text, scroll, wrapped }` shows Markdown over the pane area. `links::path_at` finds a path token with one of a list of extensions. `State::file_at(pane, finder)` resolves it against the pane's cwd and checks it is a file.

## Goals / Non-Goals

**Goals:** reuse the overlay, scrolling and key gating, and keep highlighting cheap and dependency-free.

**Non-Goals:** editing, search inside the file, real syntax grammars (tree-sitter, syntect), wrapping long lines.

## Decisions

- **`DocView` gets a `code: Option<Code>` mode** (lines, target line) instead of a new overlay type. Scrolling, Esc and the header are shared. In code mode, rows are fixed-height monospace lines, not wrapped Markdown.
- **Any extension, then check the file.** `links::any_path_at(line, col) -> Option<(String, Option<u32>)>` takes the token and strips a trailing `:line[:col]`. `file_at` then requires an existing regular file. Markdown and images are still routed first by their extension.
- **Highlighting by a tiny per-line tokenizer** (`code::spans(line, lang)`): string literals `"…"`, `'…'` and `` `…` `` with escapes, and a comment marker chosen by extension (`//` for C-like/Rust/JS/Go/Swift…, `#` for shell/Python/TOML/YAML/Ruby, `--` for SQL/Lua). Block comments only within one line. Alternative: syntect, which is several MB of grammars against the 60 MB budget.
- **Target line.** It's highlighted with a subtle accent band, and the scroll is set so it sits a third of the way down.

## Risks / Trade-offs

- [A Cmd+click on any word that happens to be a file name opens it] → only when the token resolves to an existing regular file, same rule as Markdown today.
- [Multi-line strings/comments are not tracked] → accepted for "basic" highlighting. A line inside a block comment may show as code.
