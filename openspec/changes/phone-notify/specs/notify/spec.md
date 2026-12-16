## Purpose

Tell the user on their phone, through a Telegram bot they configure, that a Claude Code session is waiting for them, so sessions do not sit idle while they are away from the Mac.

## ADDED Requirements

### Requirement: Configuration
Pushes SHALL be off unless both `telegram_token` (a bot token, `<digits>:<letters, digits, _ or ->`) and `telegram_chat` (a numeric chat id, optionally negative) are set in `[notify]` of `~/.config/cardumen/config.toml`. A value that does not match its format SHALL turn pushes off. `after` SHALL set the seconds a session must keep waiting before a push (default 60, minimum 0). `done` SHALL also enable a push when a turn ends (default false).

#### Scenario: Configured
- **WHEN** `[notify]` has `telegram_token = "123456:ABC-def_1"` and `telegram_chat = "987654321"`
- **THEN** pushes go to that Telegram chat

#### Scenario: Not configured
- **WHEN** the config has no `[notify]` section, or only one of the two values, and a session starts waiting
- **THEN** no network request is made

### Requirement: Push when a session waits
When a pane's Claude session changes to waiting, the system SHALL wait `after` seconds. If the same pane is still in that same waiting state and the Cardumen window is not focused, the system SHALL send one Telegram `sendMessage` with the title "Cardumen · <tab name>" and the body "Te espera: <tool>" on two lines (only the tool name, never its arguments). The bot token SHALL NOT appear in any process's command-line arguments. With `done` enabled, a turn that ends while the window is not focused SHALL push "Lista" after the same delay if the pane is still done. A session SHALL get at most one push per waiting or done state. The request SHALL run off the UI thread with a 10-second timeout, and failures SHALL be ignored.

#### Scenario: Away from the Mac
- **WHEN** the bot is configured, `after = 60`, and session "api" asks permission for Bash while Cardumen is in the background
- **THEN** after 60 seconds the phone gets "Cardumen · api" / "Te espera: Bash" in Telegram

#### Scenario: Answered in time
- **WHEN** the user approves the request 20 seconds after it appeared
- **THEN** no push is sent

#### Scenario: At the Mac
- **WHEN** the Cardumen window is focused when the delay ends
- **THEN** no push is sent
