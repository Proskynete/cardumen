## Why

Claude constantly names files as `path:line` ("see `src/main.rs:120`"). Today Cmd+click only opens Markdown files and previews images. Opening any text file read-only, at that line, avoids switching to an editor just to look.

## What Changes

- Cmd+click on a path to an existing text file in a pane opens it read-only over the pane area. The path can be relative to the pane's directory, `~/` or absolute, with an optional `:line` or `:line:col`. Markdown keeps its rendered viewer.
- The viewer is monospace, with line numbers and basic highlighting: comments muted, strings green. It scrolls with the trackpad, j/k, arrows and Space/PageUp/PageDown, and Esc closes it.
- When a line is given, it is highlighted and scrolled into view.
- In the diff viewer, "v" opens the selected file's current version in this viewer.
- Files over 1 MiB or that look binary show a notice instead.

## Capabilities

### New Capabilities
- `file-viewer`: read-only view of text files opened from paths in the terminal or from the diff viewer.

### Modified Capabilities

## Impact

`src/links.rs` (a path at the cursor with an optional `:line`), a new small `src/code.rs` (line tokenizer for highlighting, tested), and `src/main.rs` (`DocView` gains a code mode, the Cmd+click routing, and "v" in the diff viewer). No new dependencies.
