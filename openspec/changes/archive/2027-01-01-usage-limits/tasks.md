## 1. Report

- [x] 1.1 First, by hand: a temporary status line that writes `$CARDUMEN_PANE` and `rate_limits` to a file, in a Cardumen pane. If the variable or the field is missing, stop and review the design
- [x] 1.2 `install-hooks.py`: wrap `statusLine.command`, idempotent and with the backup; test with a temporary HOME: none before, one before, second run
- [x] 1.3 `status.rs`: parse `limits` apart from the state events, so it never changes a pane's state; tests: complete, one window missing, malformed

## 2. Show

- [x] 2.1 `Limits` in `State`, with the merge rule and expiry; tests for later, same and earlier reset times
- [x] 2.2 Line above "Uso", warm at 80% with the reset time

## 3. Verify

- [x] 3.1 `cargo test`, `cargo clippy`; by hand: compare with `/usage` in Claude Code; open Claude in another terminal and check its status line
- [x] 3.2 README: what is installed, and what to do if another tool replaces the status line
