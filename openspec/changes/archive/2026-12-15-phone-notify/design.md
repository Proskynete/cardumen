## Context

`UserEvent::Status` updates `pane.claude` with a `since: Instant` when the state changes, and already bounces the Dock on waiting when the window is unfocused.

## Goals / Non-Goals

**Goals:** opt-in, one message per waiting episode, no secrets in the message.

**Non-Goals:** other services, message history, a server or webhook (Cardumen only polls).

## Decisions

- **Telegram Bot API.** `sendMessage` with `chat_id` and `text`. A bot is free, needs no server, and Telegram's own app delivers reliably on iPhone.
- **`curl`, not an HTTP crate.** macOS ships `curl`. One call per push, run off the UI thread with a 10-second timeout, keeps the binary and dependency tree unchanged. Alternative: `ureq`/`reqwest`, which adds TLS crates for a single request.
- **Token off the command line.** The token is part of the URL path, so `curl` reads its options from stdin (`--config -`). `ps` never shows the token.
- **Timer by thread + event.** On the waiting transition a short thread sleeps `after` seconds and sends `UserEvent::NotifyDue(pane, since)`. The handler checks that the pane's state is still the same one (same `since`) and that the window is unfocused, then spawns the `curl`. Comparing `since` makes "at most one push per state" free.
- **Replies by long polling, only after a push.** A `telegram-poll` thread calls `getUpdates` with a 25-second long poll while a push is less than 30 minutes old, then exits. No webhook, no server, nothing in between. Updates older than the polling start (like the `/start` the user sent when creating the bot) are skipped by date.
- **Which pane.** `sendMessage` returns the message id; the main thread keeps `message id → (pane, since)`. Buttons carry only "a"/"r", and the pane and the waiting state come from the message they are attached to. A text goes to the message it replies to, or the last push.
- **Typing into Claude Code.** Approve sends "1", the first option of the permission prompt. Reject sends Esc. A text while waiting sends Esc, then after 600 ms the text as a paste plus Enter: Claude Code then reads it as the instruction after a rejected tool. Otherwise it is a paste plus Enter, which Claude Code queues while working.
- **Short answers approve.** From a phone, "ok" or "sí" means yes. A fixed list (ok, okay, sí, si, yes, dale, 👍 / no, 👎) maps to the buttons, and only while the pane waits on the push's own request. Longer texts stay instructions.
- **Never act on a request the user has not seen.** A reply can land while the pane already waits on a newer request (the push for it was still in its delay). Then Cardumen types nothing and pushes the new request at once. A set of (pane, state) already pushed keeps the delayed timer from sending it twice.
- **Conversation mode.** A reply from the chat marks the user as away and answering by phone: for 30 minutes pushes skip the `after` delay.
- **App Nap.** `NSAppSleepDisabled` in the Info.plist. Without it macOS suspends the timer of a covered Cardumen, the due event runs only when the user comes back, and the window is focused by then, so the push is dropped (seen in testing).
- **No argument in the body.** `pane.ask` is "Bash · git push …". Only the part before " · " is sent.

## Risks / Trade-offs

- [The bot token is a secret stored in the config file] → the README says to keep the file private (`chmod 600`). A leaked token only lets someone use that bot, and it can be revoked in @BotFather.
- [The tab name can reveal a project name] → acceptable: it goes to the user's own chat.
- [Approving from the phone: whoever controls the user's Telegram account or the bot token can approve commands] → only the configured chat is obeyed, buttons only act on the exact waiting state they were sent for, and polling stops 30 minutes after the last push. The user chose this trade-off.
- [Claude Code changes the keys of its permission prompt] → approve/reject would type the wrong key. The prompt has kept "1" = yes and Esc = no; if it changes, only these two constants change.
