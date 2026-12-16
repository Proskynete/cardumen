## 1. Config and message

- [x] 1.1 `NotifyConfig { telegram_token, telegram_chat, after, done }` in `[notify]`, validated by format; parse tests
- [x] 1.2 `src/notify.rs`: `message(tab, ask) -> (title, body)` keeping only the tool name; `sendMessage` through `curl --config -` off-thread (token never in the arguments); tests for the message and the curl config text

## 2. Trigger

- [x] 2.1 On waiting (and done, if enabled) transitions start the delay thread → `UserEvent::NotifyDue(pane, since)`
- [x] 2.2 On `NotifyDue`, push only if the pane is in the same state (same `since`) and the window is unfocused

## 3. Docs and verify

- [x] 3.1 README and `config.example.toml`: Telegram setup (BotFather, chat id) and `chmod 600`
- [ ] 3.2 `cargo test`, `cargo clippy`; by hand with a real bot: push after the delay, none when answered in time or when focused
