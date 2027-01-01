## 1. Data

- [x] 1.1 `Hook` carries `permission_mode`; `Pane` keeps the transcript path and the bypass flag, set from any hook that brings them, reset by a different transcript and by `end`
- [x] 1.2 `SavedNode::Pane` gains an optional `claude` (`transcript`, `bypass`); `capture` and `rebuild` carry it, and the shape comparison includes it so a change schedules a save; tests: round trip and a file without the field
- [x] 1.3 `resume_command(transcript, bypass) -> Option<String>` with the UUID check; tests: normal, bypass, not a UUID

## 2. Launch

- [x] 2.1 `restore_session` queues the command in `startup` without `\r`, when the transcript exists and the pane starts in its saved directory; new-change tabs keep their `\r`

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand with `CARDUMEN_SESSION` pointing to a throwaway file: two conversations in one folder, one in bypass, one with `/exit`
- [x] 3.2 `scripts/budget.sh` still passes: the first frame does not wait for this
- [x] 3.3 README ("Vuelve donde lo dejaste")
