## Why

Almost every session runs in `bypassPermissions`, so Claude rarely asks for permission and "te espera", the warm dot and Cmd+J rarely apply. The signal that matters is "it finished and I have not looked at it". Cardumen already tracks it (`Pane.seen`) but only the Dock badge uses it: in the sidebar a session that finished a minute ago looks the same as one already read.

## What Changes

- A finished session the user has not looked at shows as "lista sin leer · 5m" in green; once looked at, "lista · 5m" in muted.
- The sidebar summary adds a "N sin leer" pill, and hides the pills that are at zero.
- A tab with an unread session and none waiting shows a green dot.
- Cmd+J goes through the waiting sessions first, then the unread ones.
- A session that only started (`SessionStart`) no longer counts as finished: no unread mark, no Dock count, no "Lista" push.

## Capabilities

### New Capabilities

### Modified Capabilities
- `session-sidebar`: Sidebar, Attention signals and Jump to a waiting session cover unread sessions.

## Impact

`src/main.rs` (sidebar rows and pills, tab dot, Cmd+J, the `Status` handler), `src/status.rs` (`next_waiting`), README. No new dependencies, no change to the hooks.
