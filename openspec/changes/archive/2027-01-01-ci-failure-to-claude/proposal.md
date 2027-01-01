## Why

Cardumen knows when CI fails, but only shows "✗ CI" on the PR card, and only for the tab on screen. Finding out and passing the error to Claude is manual: 58 `gh` commands to look at CI in the last 45 days.

## What Changes

- Cardumen keeps following CI in tabs that are not on screen until it finishes.
- When CI fails, the session's sidebar row shows "✗ CI" and the session becomes unread, so the Dock count and Cmd+J lead to it.
- The PR card gets "Enviar a Claude ›": it fetches the log of the failed jobs and sends it to the pane's session as one prompt.

## Capabilities

### New Capabilities

### Modified Capabilities
- `session-context`: follows CI to the end, signals a failure and sends its log to Claude.

## Impact

`src/context.rs` (failed checks on `Pr`, polling of hidden panes, log fetch), a small `src/ci.rs` (clean the log, build the prompt), `src/main.rs` (card link, sidebar mark, send), README. Needs `unread-sessions` first. The log is GitHub only.
