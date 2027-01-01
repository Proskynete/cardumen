## 1. Data

- [x] 1.1 `Hook` carries `context_window.context_window_size`; `Pane` keeps the last one and drops it when the session ends
- [x] 1.2 `context_window(used, configured, reported)` with the 400k rule and the link to the documentation; tests with the cases of the spec and without a reported size

## 2. Interface

- [x] 2.1 Sidebar: the percentage as its own piece of text, warm at 80% or more
- [x] 2.2 Panel: "Cerca de compactarse" and "Compactar ahora ›", only while done; check the state again on the click

## 3. Verify

- [ ] 3.1 `cargo test`, `cargo clippy`; by hand: compare with `/context` in a real session, and compact from the link
- [x] 3.2 `config.example.toml` and README
