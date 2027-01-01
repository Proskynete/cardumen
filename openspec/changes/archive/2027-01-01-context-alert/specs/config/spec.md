## ADDED Requirements

### Requirement: Context window option
`context_window` SHALL set the number of tokens each session's context is measured against, for every session. Unset, the size SHALL come from Claude Code as described in session-context. `config.example.toml` SHALL say that it is meant for whoever changed Claude Code's auto-compact window.

#### Scenario: Custom auto-compact window
- **WHEN** the user set Claude Code to compact at 1M and writes `context_window = 1000000`
- **THEN** every percentage is measured against 1,000,000
