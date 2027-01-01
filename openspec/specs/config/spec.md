# config Specification

## Purpose
Let the user tune Cardumen with an optional TOML file, documented in `config.example.toml`, without ever breaking startup.
## Requirements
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

### Requirement: Invalid config
When the file cannot be parsed, the system SHALL start with the defaults and print the parse error, with line and column, to stderr. It SHALL NOT crash.

#### Scenario: Typo in config
- **WHEN** the file contains `size = "big"`
- **THEN** Cardumen starts with the defaults and reports the error

### Requirement: Context window option
`context_window` SHALL set the number of tokens each session's context is measured against, for every session. Unset, the size SHALL come from Claude Code as described in session-context. `config.example.toml` SHALL say that it is meant for whoever changed Claude Code's auto-compact window.

#### Scenario: Custom auto-compact window
- **WHEN** the user set Claude Code to compact at 1M and writes `context_window = 1000000`
- **THEN** every percentage is measured against 1,000,000

