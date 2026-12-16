## Why

Cardumen's options are spread between the README and the code, and on a new Mac the config file has to be written from memory. A commented template in the repo, installed on first install, lists every option where it is used.

## What Changes

- New `config.example.toml` at the repo root. It lists every option with its default, commented out, and a short Spanish explanation of each.
- `scripts/bundle.sh --install` copies it to `~/.config/cardumen/config.toml` when that file does not exist. It never overwrites an existing config.
- Every install, new or an update, also refreshes `~/.config/cardumen/config.example.toml`, so options added later are documented next to an older config.
- The template is in English, so it reads well on GitHub.
- The README's configuration section points to the template instead of repeating it.
- A test fails if the template stops parsing, or if an option exists in the code but not in the template.

## Capabilities

### New Capabilities

### Modified Capabilities
- `config`: the defaults list grows (`meta_option`, `context_window`, `[notify]`) and a template documents every key.
- `app-bundle`: install also seeds the config file from the template when there is none.

## Impact

`config.example.toml` (new), `scripts/bundle.sh`, `README.md`, and a test in `src/config.rs`. No runtime change.
