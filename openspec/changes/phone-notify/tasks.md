## 1. Config and message

- [x] 1.1 `NotifyConfig { url, after, done }` in `[notify]`; parse tests
- [x] 1.2 `src/notify.rs`: `message(tab, ask, done) -> (title, body)` keeping only the tool name; `send(url, title, body)` with `curl` off-thread; tests for the message

## 2. Trigger

- [x] 2.1 On waiting (and done, if enabled) transitions start the delay thread → `UserEvent::NotifyDue(pane, since)`
- [x] 2.2 On `NotifyDue`, push only if the pane is in the same state (same `since`) and the window is unfocused

## 3. Docs and verify

- [x] 3.1 README: `[notify]` example and the public-topic warning
- [ ] 3.2 `cargo test`, `cargo clippy`; by hand with a real topic: push after the delay, none when answered in time or when focused
