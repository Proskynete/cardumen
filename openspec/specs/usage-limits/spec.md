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
The **Resumen** panel SHALL show, in its footer and under the context of the focused pane's agent, one row per window of its plan: "Límite 5 h", the used percentage and a thin bar. Claude Code is the only agent for now, with its 5-hour and 7-day windows. A window at 80% or more SHALL be warm, with its reset in local time: "84% · hasta 17:50", or the weekday and the time when it is not today. The bottom of the sidebar, above "Uso", SHALL show nothing until an agent has a window at 80% or more, and then one warm line per agent with its name and its fullest window: "Claude 84% · hasta 17:50". A pane with no agent session SHALL show no limits in the panel.

The values SHALL be shared by every session of an agent: a report with a later reset time SHALL replace the window, one with the same reset time (within 60 seconds) SHALL keep the higher percentage, and one with an earlier reset time SHALL be ignored. A window SHALL disappear when its reset time passes. On launch, the system SHALL start from the last values saved with the session, until a report updates them. With no data, nothing SHALL be shown. A malformed line SHALL be ignored. The system SHALL make no network request for this.

#### Scenario: Normal use
- **WHEN** a session reports 62% of the 5-hour window and 40% of the 7-day one
- **THEN** the panel of a Claude pane shows "Límite 5 h 62%" and "Límite 7 d 40%", and the sidebar shows no limits

#### Scenario: Near the limit
- **WHEN** the 5-hour window reaches 84% and resets today at 17:50
- **THEN** the panel shows "84% · hasta 17:50" in warm, and the sidebar "Claude 84% · hasta 17:50"

#### Scenario: Both windows near the limit
- **WHEN** the 5-hour window is at 84% and the 7-day one at 91%
- **THEN** the sidebar shows one line for Claude, with the 91% and its reset

#### Scenario: Old value from an idle session
- **WHEN** the panel shows 62% and an idle session reports 35% for the same reset time
- **THEN** the panel still shows 62%

#### Scenario: Window reset
- **WHEN** the reset time of the 5-hour window passes and no session has reported since
- **THEN** only the 7-day window is shown

#### Scenario: Relaunch
- **WHEN** Cardumen quits at 37% of the 7-day window, and is opened again before its reset
- **THEN** a pane where Claude Code opens shows "Límite 7 d 37%" without waiting for its first report with limits

#### Scenario: API key
- **WHEN** the sessions use an API key, with no `rate_limits` in the JSON
- **THEN** no limits are shown
