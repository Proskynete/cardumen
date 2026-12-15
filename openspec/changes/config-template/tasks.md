## 1. Template

- [ ] 1.1 `config.example.toml` with every option commented out and explained
- [ ] 1.2 Test: the uncommented template parses, and every field name is in it

## 2. Install and docs

- [ ] 2.1 `bundle.sh --install` copies the template when `~/.config/cardumen/config.toml` is missing
- [ ] 2.2 README points to the template

## 3. Verify

- [ ] 3.1 `cargo test`; `bundle.sh --install` with and without an existing config
