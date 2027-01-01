Needs `unread-sessions` merged first.

## 1. Data

- [x] 1.1 `Pr.failed` with the name and link of each failed check, from `statusCheckRollup` (check runs and status contexts); tests with fixtures of both
- [x] 1.2 `ci.rs`: `job_of(url)` (run and job ids, digits only), `clean(log)`, `prompt(pr, checks, logs)` with its limits; tests: colours, prefix, end-of-paste sequence, cut, check without a log
- [x] 1.3 Worker: follow hidden panes (one lookup 2 minutes after a turn, then while CI runs) without the 5-second git refresh; extend the test `polls_only_visible_panes`

## 2. Interface

- [x] 2.1 "✗ CI" in the sidebar row, and mark the session unread on the change to failed
- [x] 2.2 "Enviar a Claude ›" on the card, its "Buscando el log…" and its notice; its hit-box goes before the card's own link
- [x] 2.3 Fetch in a thread with a 20-second timeout, and an event that checks the session's state and sends with `type_prompt`

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand: a test PR with a failing job, seen from another tab, sent to Claude; also with another job of the run still in progress
- [x] 3.2 Count the `gh` processes with a hidden pane and CI finished: none
- [x] 3.3 README
