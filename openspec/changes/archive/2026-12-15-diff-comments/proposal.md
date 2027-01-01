## Why

Reviewing Claude's work happens in the diff viewer, but asking for changes means retyping file names and line numbers into the session. Commenting on the lines themselves and sending all the comments as one prompt closes that loop without leaving Cardumen.

## What Changes

- In the diff viewer:
  - A click on a line selects it, and Shift+click extends the selection to a range.
  - "c" opens a one-line comment field for the selection. Enter saves and Esc cancels.
  - Commented lines get a mark in the gutter. The footer counts the comments and shows the last one.
  - "u" removes the last comment.
  - "s" sends all comments as one prompt to the pane the diff was opened from, then closes the viewer and focuses that pane. It is refused, with a notice, when that pane has no Claude session.
- Comments are kept per repository until they are sent, so closing the viewer does not lose them.

## Capabilities

### New Capabilities

### Modified Capabilities
- `diff-viewer`: adds line selection, comments and sending them to Claude.

## Impact

`src/main.rs` (diff viewer state, drawing, keys, clicks and IME text), plus a pure prompt builder with tests (`src/review.rs`). No new dependencies. Nothing leaves the machine except what the pane's Claude session sends.
