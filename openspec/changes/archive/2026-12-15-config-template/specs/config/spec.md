## MODIFIED Requirements

### Requirement: Optional TOML config
The system SHALL read `~/.config/cardumen/config.toml` at startup when it exists. Every key SHALL be optional, with these defaults:
- `font.family = "FiraCode Nerd Font Mono"`, `font.size = 14.0`
- `scrollback = 10000`, `welcome = true`, `user_name = <macOS full name>`
- `meta_option = "none"`, `context_window` unset
- `notify.telegram_token` and `notify.telegram_chat` unset, `notify.after = 60`, `notify.done = false`

The repository SHALL include `config.example.toml`, in English, which lists every key with its default, commented out, and a short explanation. Uncommenting any line SHALL give a valid config.

#### Scenario: No config file
- **WHEN** the file does not exist
- **THEN** the defaults are used and no file is created

#### Scenario: Custom font size
- **WHEN** the file contains `[font]` with `size = 16`
- **THEN** text renders at 16 pt

#### Scenario: Template in step with the code
- **WHEN** an option is added to the config without adding it to `config.example.toml`
- **THEN** `cargo test` fails
