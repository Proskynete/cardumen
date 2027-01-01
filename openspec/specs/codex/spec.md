# codex Specification

## Purpose
Follow a Codex session in a pane the way a Claude Code one is followed.
## Requirements
### Requirement: Codex sessions
What the other specifications say of a pane's Claude Code session SHALL also hold for a Codex session: its state in the sidebar, the **Resumen** panel, unread sessions, the jump to the next one that waits, the Dock badge, phone pushes and their replies, sending comments and a CI failure, `/compact`, and resuming. Texts that name the agent SHALL say "Codex". The usage dashboard SHALL stay limited to Claude Code, and a change opened in a worktree SHALL still start Claude Code.

#### Scenario: Codex asks for permission
- **WHEN** Codex in tab "api" asks to run `git push` while another tab is on screen
- **THEN** the sidebar shows "api" as "te espera", and its panel says "Pide permiso: Bash · git push" under "Codex"

#### Scenario: Both at once
- **WHEN** Claude Code runs in one pane and Codex in another
- **THEN** each pane shows its own agent, model, context and limits

### Requirement: Codex hooks
When `~/.codex` exists (or the folder in `CODEX_HOME`), `scripts/install-hooks.py` SHALL add to its `hooks.json`, with a backup and without touching other hooks or duplicating its own, the same hooks as for Claude Code except `StopFailure`. Each SHALL report `<pane id> codex:<event> <json>`. An event marked with an agent Cardumen does not know SHALL be ignored. Codex runs new hooks only after the user approves them in it; the installer SHALL say so.

#### Scenario: Codex not installed
- **WHEN** `~/.codex` does not exist
- **THEN** the installer does not create it, and the same goes for `~/.claude`

### Requirement: Codex transcript
The last message, the model and its effort, the context in use, the tokens generated and the limits SHALL come from the end of the session's rollout file. The context in use SHALL be the input tokens of the last reply, measured against the window Codex reports; the `context_window` setting SHALL NOT apply to it. Only the limits of the plan SHALL be used, not those of a single model. A subagent's own file SHALL be ignored.

#### Scenario: Turn ends
- **WHEN** a turn ends with 12,345 input tokens in a window of 258,400, and the 5-hour limit at 37%
- **THEN** the panel shows 4% of context and "Límite 5 h 37%"

### Requirement: Resume a Codex session
A restored pane with a saved Codex session SHALL get `codex resume <session id>` typed, without a line break and never with an option that turns off approvals or the sandbox: Codex reports `bypassPermissions` also for sessions inside its sandbox.

#### Scenario: Relaunch
- **WHEN** Cardumen quits with Codex open in a pane and is opened again
- **THEN** that pane shows `codex resume` with its session id, and nothing runs until Enter
