# session-restore Specification

## Purpose
Reopen Cardumen where it was left: tabs, names, panes and folders.
## Requirements
### Requirement: Save the session
The system SHALL save the window structure to `~/Library/Application Support/cardumen/session.json`: the tabs in order, each tab's custom name, each tab's split tree with directions and the share of each pane, each pane's working directory, the active tab, the focused pane of each tab, whether the sidebar and the Resumen panel are visible, the last limits reported for each agent's plan, and the position and size of the window the last time it was outside full screen. For a pane with an open Claude Code session it SHALL also save the path of its transcript and whether the last permission mode reported was `bypassPermissions`; both SHALL be dropped when that session ends. A conversation offered on launch and not resumed SHALL stay saved for that pane until another session starts there. It SHALL save within about one second after any of these change, and on quit (Cmd+Q or closing the window). It SHALL write the file atomically (a temporary file renamed over the old one). Shell processes, scrollback and the text of conversations SHALL NOT be saved.

#### Scenario: Save after a split
- **WHEN** the user splits a pane with Cmd+D
- **THEN** within about one second `session.json` describes the new split

#### Scenario: Save on quit
- **WHEN** the user `cd`s to `~/projects/cardumen` and presses Cmd+Q
- **THEN** `session.json` records `~/projects/cardumen` for that pane

#### Scenario: Open conversation
- **WHEN** Claude Code is open in a pane and the user presses Cmd+Q
- **THEN** `session.json` records that pane's transcript

#### Scenario: Conversation closed
- **WHEN** the user leaves Claude Code with `/exit`
- **THEN** within about one second `session.json` has no transcript for that pane

### Requirement: Clear the session when the last tab closes
When the last tab closes and the application quits because nothing is left, the system SHALL delete `session.json`, so the next launch starts with one tab.

#### Scenario: Last shell exits
- **WHEN** one tab with one pane is open and its shell exits
- **THEN** Cardumen quits and `session.json` no longer exists

### Requirement: Restore the session on launch
On launch, when `session.json` is valid, the system SHALL recreate its tabs in order with their names, split trees and shares (an even split when the shares are missing or not valid), active tab, focused panes, and sidebar and panel visibility. Each pane SHALL start a new login shell in its saved directory, or in `$HOME` when that directory no longer exists. Only the first pane of the first tab SHALL show the welcome banner.

#### Scenario: Two tabs with a split
- **WHEN** Cardumen quit with tab "api" (two panes side by side, the right one focused) and tab "web" active, and the sidebar hidden
- **THEN** on launch tab "api" has two side-by-side panes with the right one focused, tab "web" is active, and the sidebar is hidden

#### Scenario: Directory removed
- **WHEN** a saved pane's directory was deleted before launch
- **THEN** that pane's shell starts in `$HOME`

#### Scenario: Banner once
- **WHEN** a session with three panes is restored
- **THEN** only the first tab's first pane shows the welcome banner

### Requirement: Restore the window
On launch the window SHALL open with its saved position and size, no bigger than its screen. When no screen shows at least 100 points of its title bar, or nothing was saved, it SHALL open at 1320 × 820 points where macOS places it. It SHALL NOT open in full screen.

#### Scenario: Same place
- **WHEN** the user moves the window to the right half of the screen, quits and opens Cardumen
- **THEN** the window is in that half with the same size

#### Scenario: Screen unplugged
- **WHEN** the window was on a second screen that is no longer connected
- **THEN** it opens on a connected screen at the default size

#### Scenario: Quit in full screen
- **WHEN** the user quits with the window in full screen
- **THEN** the next launch opens the window as it was before full screen

### Requirement: Fall back on a bad session file
When `session.json` is missing, unreadable, not valid JSON, of an unknown version, or has no tabs, the system SHALL start with one tab as if no session existed, without crashing. Out-of-range active-tab or focused-pane indices SHALL be clamped to the last valid one.

#### Scenario: Corrupt file
- **WHEN** `session.json` contains invalid JSON
- **THEN** Cardumen opens one tab in `$HOME`

#### Scenario: Limits of an unknown agent
- **WHEN** `session.json` holds limits this version cannot read
- **THEN** the tabs are restored and only the limits are dropped

#### Scenario: Focus index out of range
- **WHEN** a saved tab has two panes and its focused index is 5
- **THEN** the second pane of that tab is focused

### Requirement: Session file override
When `CARDUMEN_SESSION` is set, the system SHALL read and save the session at that path instead of `~/Library/Application Support/cardumen/session.json`, with the same format and atomic write.

#### Scenario: Throwaway session
- **WHEN** Cardumen starts with `CARDUMEN_SESSION=/tmp/x/session.json` holding 5 tabs
- **THEN** it opens those 5 tabs, saves changes to `/tmp/x/session.json`, and the default session file is neither read nor written

### Requirement: Offer the saved conversation
On launch, each restored pane with a saved conversation SHALL get `claude --resume <session id>` typed at its prompt once the shell is ready, without a line break, so nothing runs until the user presses Enter. The command SHALL end with `--dangerously-skip-permissions` only when the session was saved as `bypassPermissions`. Nothing SHALL be typed when the transcript no longer exists, when its file name is not a UUID, or when the saved directory is gone. A file saved by an older version, without conversations, SHALL restore as before.

#### Scenario: Two conversations in one repository
- **WHEN** Cardumen quit with two panes in `~/projects/cardumen`, each with its own conversation
- **THEN** on launch each pane shows the command with its own session id, and no Claude process is running

#### Scenario: Resume
- **WHEN** the user presses Enter in one of those panes
- **THEN** Claude Code opens with that conversation

#### Scenario: Bypass session
- **WHEN** the saved session's last permission mode was `bypassPermissions`
- **THEN** the typed command ends with `--dangerously-skip-permissions`

#### Scenario: Not wanted
- **WHEN** the user presses Ctrl+C in a restored pane
- **THEN** the line is cleared and the shell is ready to use

#### Scenario: Two restarts in a row
- **WHEN** Cardumen restarts, the user does not resume a pane's conversation, and Cardumen restarts again
- **THEN** that pane offers the same conversation, with the same permission mode

#### Scenario: Transcript cleaned up
- **WHEN** the saved transcript was deleted before the launch
- **THEN** the pane opens with an empty prompt

#### Scenario: Tampered file
- **WHEN** the saved transcript's file name is `x; echo hola.jsonl`
- **THEN** nothing is typed in that pane

