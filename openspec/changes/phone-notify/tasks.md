## 1. Config and message

- [x] 1.1 `NotifyConfig { telegram_token, telegram_chat, after, done }` in `[notify]`, validated by format; parse tests
- [x] 1.2 `src/notify.rs`: `message(tab, ask) -> (title, body)` keeping only the tool name; `sendMessage` through `curl --config -` off-thread (token never in the arguments); tests for the message and the curl config text

## 2. Trigger

- [x] 2.1 On waiting (and done, if enabled) transitions start the delay thread → `UserEvent::NotifyDue(pane, since)`
- [x] 2.2 On `NotifyDue`, push only if the pane is in the same state (same `since`) and the window is unfocused

## 3. Description, buttons and replies

- [x] 3.1 Hook: Claude's `description` or the file name of the tool call; in the message, never the command; tests
- [x] 3.2 `sendMessage` with the buttons; message id back to the main thread (`message id → pane, since`)
- [x] 3.3 `telegram-poll`: `getUpdates` long polling for 30 minutes after a push, only the configured chat, updates after the start; parser tests
- [x] 3.4 Actions: approve "1", reject Esc, text (Esc + paste + Enter while waiting, else paste + Enter); stale buttons; confirmation and buttons removed
- [x] 3.5 `NSAppSleepDisabled` in the bundle; log lines without token or texts

## 4. Short answers and conversation mode

- [x] 4.1 `notify::quick`: short answers to Approve/Reject, tests
- [x] 4.2 A reply for a pane waiting on an unseen request types nothing and pushes that request now; no double push from the delayed timer
- [x] 4.3 After a reply, pushes skip `after` for 30 minutes; README and template

## 5. Docs and verify

- [x] 5.1 README and `config.example.toml`: Telegram setup (BotFather, chat id) and `chmod 600`
- [ ] 5.2 `cargo test`, `cargo clippy`; by hand with a real bot: push after the delay, none when answered in time or when focused
