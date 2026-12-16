## MODIFIED Requirements

### Requirement: Build the app bundle
`scripts/bundle.sh` SHALL build the release binary and produce `target/Cardumen.app` with bundle id `dev.eduardoalvarez.cardumen`, the version from `Cargo.toml`, high-resolution support, and an icon. The bundle SHALL be signed ad hoc. With `--install`, it SHALL replace `/Applications/Cardumen.app`. When `~/.config/cardumen/config.toml` does not exist, `--install` SHALL also copy `config.example.toml` there, readable only by the user. An existing config SHALL never be changed. Every `--install`, first or update, SHALL also copy `config.example.toml` to `~/.config/cardumen/config.example.toml`, replacing the previous copy, so the full commented list of options is always next to the user's config.

#### Scenario: Install
- **WHEN** the user runs `scripts/bundle.sh --install`
- **THEN** Cardumen appears in /Applications and Spotlight, and opens from the Dock with its icon

#### Scenario: New Mac
- **WHEN** `~/.config/cardumen/config.toml` does not exist and the user runs `scripts/bundle.sh --install`
- **THEN** the file is created from `config.example.toml`, with every option commented out

#### Scenario: Existing config
- **WHEN** the user already has `~/.config/cardumen/config.toml`
- **THEN** `--install` leaves it untouched, and `~/.config/cardumen/config.example.toml` holds the current template, with options added since the config was created
