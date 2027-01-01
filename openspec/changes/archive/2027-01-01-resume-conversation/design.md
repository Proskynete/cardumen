## Context

Every hook payload carries `transcript_path`, whose file name is the session id (true in the 35 transcripts checked), and most carry `permission_mode`. `State.startup` already types a command into a new pane once zsh is at its prompt. `session_file` saves the structure one second after it changes.

What Claude Code documents (checked 2026-12-31, version 2.1.358):
- `claude --resume <id>` looks in the current project first, then in every project, and keeps the same id.
- Resuming restores the permission mode, except `bypassPermissions`: that one comes back as a new session's mode.
- Transcripts are deleted after 30 days by default.

## Goals / Non-Goals

**Goals:** each pane gets back its own conversation with one key; nothing runs without the user's Enter.

**Non-Goals:** saving scrollback, a list of old conversations (`claude --resume` has one), resuming other programs, an option to resume without asking.

## Approaches

1. **Type the command, leave Enter to the user (chosen).** Starts only the sessions they want, shows the exact command, and needs no new interface.
2. **Run it in every pane at launch.** Several Claude processes start at once (up to 190 MB each, measured), and sessions in `bypassPermissions` would come back to life with nobody asking.
3. **A "Retomar" button in the sidebar and panel.** Same result with one more thing to draw and to hit.

## Decisions

- **Save the transcript path, not just the id.** The id is its file name, and the path lets Cardumen skip a conversation whose file no longer exists: a session with no messages, or one already cleaned up.
- **An offer not taken stays saved** until another session starts in that pane. Otherwise a second restart (installing twice in a row) would lose the ones not resumed. The cost is that a discarded offer comes back on the next launch.
- **The mode is kept until a hook reports it.** `SessionStart` does not carry it (checked with 2.1.358), so a session resumed and closed without a prompt keeps the one it had. Hooks from inside a subagent are ignored.
- **Validate before typing.** The id must be a UUID (hex digits and dashes, 36 characters). `session.json` is the user's, but its content ends up at a shell prompt.
- **Explicit flag, not the user's aliases.** The real command works in any shell. The flag appears only when the last `permission_mode` seen was `bypassPermissions`.
- **Skip it when the folder is gone.** That pane opens in `$HOME`, where resuming would work on the wrong files.
- **`SessionEnd` clears it.** After `/exit` there is nothing to resume. On Cmd+Q Cardumen saves before it closes the shells, so their `SessionEnd` arrives too late to erase it.
- **The field is optional and `version` stays 1**, so an older Cardumen can still read the file.

## Risks / Trade-offs

- [At a macOS logout, Claude may close before Cardumen saves, and that conversation is not offered] → `claude --resume` still lists it.
- [The user wants the shell, not the conversation] → Ctrl+C clears the line.
- [A Claude process that was killed sends no `SessionEnd`, so a dead session may be offered] → harmless: it is still a valid conversation.
