## Why

When a session needs me (a permission request), the Dock bounces, but only if I'm at the Mac. Away from it, sessions sit waiting. A Telegram message to the phone fixes that with one HTTP request, through a bot that is free to create.

## What Changes

- New optional `[notify]` config: `telegram_token` and `telegram_chat` (a Telegram bot and the chat it writes to), `after` (seconds a session must keep waiting before the push, default 60), and `done` (also push when a turn ends, default false).
- When a pane starts waiting, a timer starts. If the pane is still waiting after `after` seconds and the Cardumen window is not focused, Cardumen sends one message with the tab name and the tool asked for. The tool's argument is not sent, because commands can carry secrets.
- The push carries the description Claude gives for the tool call (or the file it touches) and two buttons, "✅ Aprobar" and "❌ Rechazar". Replying with text sends that text to the tab: as Claude's instruction instead of the request, or as a new prompt when the session is done. Only the configured chat is obeyed, and only for 30 minutes after a push.
- The bundle opts out of App Nap, so the delay also runs while Cardumen is in the background.
- Off unless the bot and the chat are set. No other network traffic.

## Capabilities

### New Capabilities
- `notify`: pushes to the phone when a Claude session waits (and optionally when it finishes).

### Modified Capabilities

## Impact

`src/config.rs` (`NotifyConfig`), a new small `src/notify.rs` (message building, tested, and a `curl` call off the UI thread), and `src/main.rs` (timer on the waiting transition). It uses the system `curl`. No new crates.
