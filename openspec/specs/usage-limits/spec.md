# usage-limits Specification

## Purpose
Show how much of the Claude plan's 5-hour and 7-day limits is used, live, without network requests or credentials.
## Requirements
### Requirement: Report limits from the status line
`scripts/install-hooks.py` SHALL set `statusLine` in `~/.claude/settings.json` to a command that, when `CARDUMEN_SOCKET` is set, sends `<pane id> limits <json>` to that socket, and that always runs the previous status line command with the same input, leaving its output as the status line. It SHALL back up the file first, keep the other `statusLine` options, and change nothing when it is already installed. A failure to reach the socket SHALL NOT change what the status line shows, nor delay it.

#### Scenario: Another status line installed
- **WHEN** `statusLine` already runs a command that prints "main · opus" and the installer runs
- **THEN** Claude Code still shows "main · opus", and Cardumen gets the limits

#### Scenario: No status line
- **WHEN** there was no `statusLine` before
- **THEN** the status line stays empty and Cardumen gets the limits

#### Scenario: Run twice
- **WHEN** the installer runs a second time
- **THEN** settings.json is unchanged

#### Scenario: Outside Cardumen
- **WHEN** Claude Code runs in another terminal
- **THEN** nothing is sent and the previous status line works as before

### Requirement: Show the limits
The bottom of the sidebar, above "Uso", SHALL show the used percentage of the 5-hour and 7-day windows: "5 h 62% · 7 d 40%", on one line, or on a line each when one of them shows its reset. A window at 80% or more SHALL be warm, with its reset in local time: "5 h 84% · hasta 17:50", or the weekday and the time when it is not today. The values SHALL be shared by every session: a report with a later reset time SHALL replace the window, one with the same reset time (within 60 seconds) SHALL keep the higher percentage, and one with an earlier reset time SHALL be ignored. A window SHALL disappear when its reset time passes. With no data, nothing SHALL be shown. A malformed line SHALL be ignored. The system SHALL make no network request for this.

#### Scenario: Normal use
- **WHEN** a session reports 62% of the 5-hour window and 40% of the 7-day one
- **THEN** the sidebar shows "5 h 62% · 7 d 40%"

#### Scenario: Near the limit
- **WHEN** the 5-hour window reaches 84% and resets today at 17:50
- **THEN** the sidebar shows "5 h 84% · hasta 17:50" in warm

#### Scenario: Old value from an idle session
- **WHEN** the sidebar shows 62% and an idle session reports 35% for the same reset time
- **THEN** the sidebar still shows 62%

#### Scenario: Window reset
- **WHEN** the reset time of the 5-hour window passes and no session has reported since
- **THEN** only the 7-day window is shown

#### Scenario: API key
- **WHEN** the sessions use an API key, with no `rate_limits` in the JSON
- **THEN** the sidebar shows no limits

