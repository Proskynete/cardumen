## Why

The Uso panel says what was spent, not how much is left. The 5-hour limit shows up when it is already reached, with several sessions stopped halfway.

## What Changes

- The bottom of the sidebar shows how much of the 5-hour and 7-day limits is used ("5 h 62% · 7 d 40%"), with the reset time when one is at 80% or more.
- `scripts/install-hooks.py` also installs a status line that reports those numbers to Cardumen and then runs the status line that was there before.

## Capabilities

### New Capabilities
- `usage-limits`: how much of the Claude plan's limits is used, live.

### Modified Capabilities

## Impact

`scripts/install-hooks.py` (`statusLine` in `~/.claude/settings.json`, with the usual backup), `src/status.rs` (new `limits` line), `src/main.rs` (sidebar footer), README. No network requests and no credentials read.
