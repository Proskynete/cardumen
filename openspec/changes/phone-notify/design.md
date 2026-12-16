## Context

`UserEvent::Status` updates `pane.claude` with a `since: Instant` when the state changes, and already bounces the Dock on waiting when the window is unfocused.

## Goals / Non-Goals

**Goals:** opt-in, one message per waiting episode, no secrets in the message.

**Non-Goals:** actions from the phone (approve/deny), other services, message history.

## Decisions

- **Telegram Bot API.** `sendMessage` with `chat_id` and `text`. A bot is free, needs no server, and Telegram's own app delivers reliably on iPhone.
- **`curl`, not an HTTP crate.** macOS ships `curl`. One call per push, run off the UI thread with a 10-second timeout, keeps the binary and dependency tree unchanged. Alternative: `ureq`/`reqwest`, which adds TLS crates for a single request.
- **Token off the command line.** The token is part of the URL path, so `curl` reads its options from stdin (`--config -`). `ps` never shows the token.
- **Timer by thread + event.** On the waiting transition a short thread sleeps `after` seconds and sends `UserEvent::NotifyDue(pane, since)`. The handler checks that the pane's state is still the same one (same `since`) and that the window is unfocused, then spawns the `curl`. Comparing `since` makes "at most one push per state" free.
- **No argument in the body.** `pane.ask` is "Bash · git push …". Only the part before " · " is sent.

## Risks / Trade-offs

- [The bot token is a secret stored in the config file] → the README says to keep the file private (`chmod 600`). A leaked token only lets someone use that bot, and it can be revoked in @BotFather.
- [The tab name can reveal a project name] → acceptable: it goes to the user's own chat.
