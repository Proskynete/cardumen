## MODIFIED Requirements

### Requirement: Save the session
The system SHALL save the window structure to `~/Library/Application Support/cardumen/session.json`: the tabs in order, each tab's custom name, each tab's split tree with directions, each pane's working directory, the active tab, the focused pane of each tab, and whether the sidebar and the Resumen panel are visible. For a pane with an open Claude Code session it SHALL also save the path of its transcript and whether the last permission mode reported was `bypassPermissions`; both SHALL be dropped when that session ends. A conversation offered on launch and not resumed SHALL stay saved for that pane until another session starts there. It SHALL save within about one second after any of these change, and on quit (Cmd+Q or closing the window). It SHALL write the file atomically (a temporary file renamed over the old one). Shell processes, scrollback, window geometry and the text of conversations SHALL NOT be saved.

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

## ADDED Requirements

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
