## Purpose

Tell the user on their phone, through an ntfy topic they configure, that a Claude Code session is waiting for them, so sessions do not sit idle while they are away from the Mac.

## ADDED Requirements

### Requirement: Configuration
Pushes SHALL be off unless `[notify] url` is set in `~/.config/cardumen/config.toml` to an `https://` or `http://` URL. `after` SHALL set the seconds a session must keep waiting before a push (default 60, minimum 0). `done` SHALL also enable a push when a turn ends (default false).

#### Scenario: Not configured
- **WHEN** the config has no `[notify]` section and a session starts waiting
- **THEN** no network request is made

### Requirement: Push when a session waits
When a pane's Claude session changes to waiting, the system SHALL wait `after` seconds. If the same pane is still in that same waiting state and the Cardumen window is not focused, the system SHALL POST one message to `url` with the title "Cardumen · <tab name>" and the body "Te espera: <tool>" (only the tool name, never its arguments). With `done` enabled, a turn that ends while the window is not focused SHALL push "Lista" after the same delay if the pane is still done. A session SHALL get at most one push per waiting or done state. The request SHALL run off the UI thread with a 10-second timeout, and failures SHALL be ignored.

#### Scenario: Away from the Mac
- **WHEN** `url = "https://ntfy.sh/cardumen-x7k2"`, `after = 60`, and session "api" asks permission for Bash while Cardumen is in the background
- **THEN** after 60 seconds the phone gets "Cardumen · api" / "Te espera: Bash"

#### Scenario: Answered in time
- **WHEN** the user approves the request 20 seconds after it appeared
- **THEN** no push is sent

#### Scenario: At the Mac
- **WHEN** the Cardumen window is focused when the delay ends
- **THEN** no push is sent
