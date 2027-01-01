<!-- Title: `type(scope): description`, no emoji. It becomes the squash commit
     release-please reads to pick the next version. -->

## What changes

<!-- One or two sentences. What is different after this. -->

## Why

<!-- The reason, not the change. If it comes from a spec in openspec/specs, cite it;
     if it changes a spec, say so and update it in the same PR. -->

## Checks

- [ ] `cargo clippy --all-targets -- -D warnings` and `cargo test` pass
- [ ] The spec under `openspec/specs/` says the same thing the code does
- [ ] Tried in the real app (`scripts/bundle.sh --install`) when the change is visible
