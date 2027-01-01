## Why

After a restart (every install of a new version needs one) the tabs and folders come back, but each pane is an empty shell. Getting the conversations back means going pane by pane with `claude -c`, which only finds the latest conversation of the folder: with two sessions in the same repository, one of them has to be searched for by hand.

## What Changes

- `session.json` also stores, per pane, the Claude Code conversation that was open and whether it ran in `bypassPermissions`.
- On launch, those panes get `claude --resume <id>` already typed at the prompt, without pressing Enter. Enter resumes; Ctrl+C discards.
- The command includes `--dangerously-skip-permissions` when the session ran that way, because Claude Code does not restore that mode by itself.

## Capabilities

### New Capabilities

### Modified Capabilities
- `session-restore`: saves each pane's conversation and offers to resume it on launch.

## Impact

`src/status.rs` (`Hook` gains the permission mode), `src/session_file.rs` (optional field on a pane), `src/main.rs` (remember it per pane, type it through the existing `startup` queue), README. Files from older versions still load. Best after `unread-sessions`, so that resuming does not mark sessions as unread.
