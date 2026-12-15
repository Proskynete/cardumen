## 1. Data

- [x] 1.1 `last_context_in(tail)`; `Transcript.context`; tests
- [x] 1.2 Incremental output sum per transcript in the worker (offset, id dedupe, shrink → restart); `Transcript.generated`; tests
- [x] 1.3 `context_window: Option<u64>` in the config; window choice and `tokens_short` formatting; tests

## 2. UI

- [x] 2.1 Panel line + bar under the model (warm ≥ 80%)
- [x] 2.2 Sidebar status line "· <pct>%"

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand: numbers move after a turn; compare with Claude Code's `/context`
