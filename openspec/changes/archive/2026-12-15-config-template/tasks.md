## 1. Template

- [x] 1.1 `config.example.toml` with every option commented out and explained
- [x] 1.2 Test: the uncommented template parses, and every field name is in it

## 2. Install and docs

- [x] 2.1 `bundle.sh --install` copies the template when `~/.config/cardumen/config.toml` is missing
- [x] 2.2 README points to the template
- [x] 2.3 Template in English; every install refreshes `~/.config/cardumen/config.example.toml`

## 3. Verify

- [x] 3.1 `cargo test`; `bundle.sh --install` with and without an existing config
