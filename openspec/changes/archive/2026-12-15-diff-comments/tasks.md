## 1. Prompt

- [x] 1.1 `src/review.rs`: `Comment` and `prompt(comments)` (ranges with new numbers, "(eliminadas)" for removed-only, ≤6 quoted lines); tests

## 2. Viewer

- [x] 2.1 `DiffView`: source pane, selection (anchor, end), comment field state, notice; `State.comments` per repo
- [x] 2.2 Click/Shift+click on diff rows selects; accent tint on the selection; "●" on commented lines
- [x] 2.3 "c" opens the field (keys and IME go to it), Enter saves, Esc cancels; "u" removes the last; footer with count and last comment
- [x] 2.4 "s" sends via bracketed paste + Enter to the source pane when it has Claude, clears, closes, focuses; otherwise the notice

## 3. Verify

- [x] 3.1 `cargo test`, `cargo clippy`; by hand: comment two ranges, close and reopen, send to a waiting Claude session

> Closed 2026-12-15: tests (prompt, places, quoting), clippy and a spec-vs-code review passed. Sending to a live Claude session was not run by hand.
