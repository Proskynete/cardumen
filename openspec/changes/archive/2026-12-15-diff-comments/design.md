## Context

`DiffView` holds the repo, the loaded `diff::Diff`, the selected file and the scroll. Rows are drawn from `diff::visible` with a fixed row height, so a click maps to a row index. The pane cards are hidden while the viewer is open. Text goes to a pane with `send_paste(id, text, bracketed)`.

## Goals / Non-Goals

**Goals:** one prompt with all comments, and nothing lost by closing the viewer by mistake.

**Non-Goals:** inline multi-line comment boxes between diff rows, editing a saved comment, posting comments to GitHub/GitLab, and comments on other people's PRs.

## Decisions

- **Selection by row index within the selected file.** Shift+click across files is ignored and starts a new selection. A hunk header or "no newline" row can't be selected.
- **Comments in `State`, keyed by repo path.** `comments: HashMap<PathBuf, Vec<Comment>>`, with `Comment { path, lines: Vec<diff::Line>, text }`. The viewer reads and writes the entry for its repo. Keeping them in `DiffView` was the alternative, but closing it would lose them.
- **Target pane fixed at open.** `DiffView.pane` is the focused pane when the viewer opened. Sending to "whatever is focused" after browsing tabs would surprise.
- **Prompt format** (built by a pure `review::prompt` with tests):
  ```
  Comentarios de revisión sobre el diff:

  src/main.rs:120-124
  > + let x = …
  extrae esto a una función
  ```
  Paste is bracketed so the multi-line text arrives as one message in Claude Code, followed by `\r` to submit.
- **Field.** The comment field reuses `input::edit_line`, and IME commits go to it like the rename field.

## Risks / Trade-offs

- [The diff is recomputed ("r") and line numbers move] → comments keep their own copy of the quoted lines and numbers. They describe what the user saw.
- [Very long prompt] → at most 6 quoted lines per comment.
