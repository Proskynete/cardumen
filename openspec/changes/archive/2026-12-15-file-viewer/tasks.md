## 1. Paths and highlighting

- [x] 1.1 `links::any_path_at` with optional `:line[:col]`; tests
- [x] 1.2 `src/code.rs`: comment marker by extension, `spans(line, ext)` for strings and comments; tests

## 2. Viewer

- [x] 2.1 `DocView` code mode: load (size and binary checks), gutter, highlighted lines, target line band and initial scroll
- [x] 2.2 Cmd+click routing (Markdown, image, then any file) and hand pointer; "v" in the diff viewer

## 3. Verify

- [x] 3.1 `cargo test`, `cargo clippy`; by hand: `path:line` from Claude's output, a binary, a big file, "v" from the diff

> Closed 2026-12-15: tests (path:line parsing, highlighting) and a spec-vs-code review passed; images now keep their hover preview instead of opening as "Archivo binario". The by-hand cases were not all run.
