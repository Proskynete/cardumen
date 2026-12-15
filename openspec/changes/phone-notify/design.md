## Context

`UserEvent::Status` updates `pane.claude` with a `since: Instant` when the state changes, and already bounces the Dock on waiting when the window is unfocused.

## Goals / Non-Goals

**Goals:** opt-in, one request per waiting episode, no secrets in the push.

**Non-Goals:** actions from the phone (approve/deny), other services (Telegram, Pushover), message history.

## Decisions

- **ntfy protocol.** ntfy takes a plain `POST <url>` with the body as the message and headers `Title` and `Tags`. It's free without sign-up on ntfy.sh and self-hostable. Any compatible server works because the URL is the whole configuration.
- **`curl`, not an HTTP crate.** macOS ships `curl`. One `curl -fsS -m 10 -H "Title: …" -H "Tags: …" --data-binary @- <url>` per push, with the message on stdin and run off the UI thread, keeps the binary and dependency tree unchanged. Alternative: `ureq`/`reqwest`, which adds TLS crates for a single request.
- **Telegram through the Bot API.** `sendMessage` with `chat_id` and `text`. The token is part of the URL path, so `curl` reads its options from stdin (`--config -`) instead of the command line, where `ps` would show the token. Telegram delivers through its own app on iOS, which is more reliable than the ntfy app's relay (seen in testing: one of three ntfy pushes never arrived).
- **Timer by thread + event.** On the waiting transition a short thread sleeps `after` seconds and sends `UserEvent::NotifyDue(pane, since)`. The handler checks that the pane's state is still the same one (same `since`) and that the window is unfocused, then spawns the `curl`. Comparing `since` makes "at most one push per state" free.
- **No argument in the body.** `pane.ask` is "Bash · git push …". Only the part before " · " is sent.

## Risks / Trade-offs

- [ntfy.sh topics are public: anyone who guesses the name can read them] → the README says to pick a long random topic or self-host. The body carries only the tab name and tool.
- [The bot token is a secret stored in the config file] → the README says to keep the file private (`chmod 600`). A leaked token only lets someone use that bot, and it can be revoked in @BotFather.
- [The tab name can reveal a project name] → acceptable. It's the user's own topic, and documented.
