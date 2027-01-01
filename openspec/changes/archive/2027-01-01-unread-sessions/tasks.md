## 1. State

- [x] 1.1 `Pane::unread()`: done and not seen; the Dock count uses waiting-not-seen plus unread
- [x] 1.2 In the `Status` handler, `hook.start` keeps `seen` and schedules no push
- [x] 1.3 `status::next_waiting` takes waiting and unread panes and orders waiting first; extend its test with mixed lists and with an unread pane that leaves the list

## 2. Interface

- [x] 2.1 Sidebar row: "lista sin leer" in green, "lista" in muted
- [x] 2.2 Summary: "N sin leer" pill, zero pills hidden, wrap to a second line
- [x] 2.3 Green dot on tabs with an unread session and none waiting
- [x] 2.4 Cmd+J through both groups; README (features and shortcut table) and the menu item's text if it names only waiting sessions

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand: finish turns in two hidden tabs, walk them with Cmd+J, check the Dock count; start `claude` in a pane without focus and check there is no mark and no push
