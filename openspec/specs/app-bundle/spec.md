# app-bundle Specification

## Purpose
Package Cardumen as a signed macOS app with its icon, install it in /Applications, and give it a sane environment when it is opened from Finder or the Dock.
## Requirements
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

### Requirement: App icon
The icon SHALL show Tiburoncín's 22×22 pixels, scaled with nearest-neighbour, centred on a rounded `#091319` square, at every size macOS requests (16 to 1024 px).

#### Scenario: Crisp pixels
- **WHEN** the icon is shown at 512 px
- **THEN** every pixel edge is sharp (no blur)

### Requirement: Environment when launched from Finder
When `SHELL` is empty, the system SHALL use the user's login shell from the user database (`getpwuid`), then `/bin/zsh`. When none of `LANG`, `LC_ALL` or `LC_CTYPE` is set, the shell SHALL get `LANG=en_US.UTF-8`.

#### Scenario: Launched from the Dock
- **WHEN** Cardumen is opened from the Dock without `LANG` in its environment
- **THEN** `echo $LANG` in the shell prints `en_US.UTF-8` and accented characters render correctly


### Requirement: Versioning
The version SHALL be decided by the conventional PR titles that land on `main` as squash commits, not by hand. On every push to `main`, release-please SHALL keep a release PR open with the next version in `Cargo.toml` and `Cargo.lock` and the CHANGELOG grouped by type; merging it SHALL create the tag `vX.Y.Z` and the GitHub release. Before 1.0, a `feat` SHALL bump the minor and a `fix` the patch. PR titles SHALL carry no emoji, because release-please cannot parse one; commits inside a branch may.

#### Scenario: Feature lands
- **WHEN** a PR titled `feat(menu): …` is squash-merged into `main` while the version is 0.1.0
- **THEN** the release PR proposes 0.2.0 and lists the change under "🚀 Novedades"

#### Scenario: Release PR merged
- **WHEN** the release PR for 0.2.0 is merged
- **THEN** `main` is tagged `v0.2.0`, a GitHub release exists, and `scripts/bundle.sh` builds an app that reports 0.2.0
