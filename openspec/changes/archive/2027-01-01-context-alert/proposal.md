## Why

The context percentage is measured against the wrong size. Current models have a 1M window, but Claude Code compacts them near 400k by default (at about 367k). Cardumen assumes 200k and then jumps to 1M: at 180k it shows a false 90%, and at 367k, just before compacting, a calm 37%. Of the 61 automatic compactions in the last 45 days, 31 happened near 370k, and the 80% mark could not announce them.

## What Changes

- The percentage is measured against the size at which Claude Code compacts, using the window size its hooks report.
- From 80% on, the sidebar shows the percentage in warm, and the panel says that compaction is near, with "Compactar ahora ›".

## Capabilities

### New Capabilities

### Modified Capabilities
- `session-context`: new reference size, and the warning before compaction.
- `config`: what `context_window` means.

## Impact

`src/context.rs` (`context_window`), `src/status.rs` (`Hook` gains the window size), `src/main.rs` (sidebar and panel), `config.example.toml`, README. No change to the hooks.
