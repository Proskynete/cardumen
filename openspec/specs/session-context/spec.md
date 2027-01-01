# session-context Specification

## Purpose
Show where a session stands (OpenSpec step, branch, changes, PR/MR, what Claude asked) so it can be resumed in seconds.
## Requirements
### Requirement: Step from OpenSpec and git
For a pane inside a git repository, the system SHALL compute the step in this pipeline: **Spec** (an OpenSpec change exists but `tasks.md` is missing), **Tareas** (tasks in progress, shown as `done/total`), **PR** (all tasks done or no OpenSpec change, and no PR/MR yet), **Review** (open PR/MR), **Merge** (merged). The active OpenSpec change SHALL be the most recently modified directory under `openspec/changes/` other than `archive`. When the repository has no OpenSpec, the pipeline SHALL start at PR.

#### Scenario: Tasks in progress
- **WHEN** `openspec/changes/session-context/tasks.md` has 7 of 12 boxes checked and the branch has no PR
- **THEN** the step is "Tareas 7/12" in change "session-context"

#### Scenario: Open PR
- **WHEN** every task is checked and the branch has an open PR #42
- **THEN** the step is "Review" and the PR shows as "#42 abierto"

### Requirement: Branch and changes
The system SHALL show the current branch (detached HEAD as the short commit) and the changes against the merge base with the remote default branch, including uncommitted work: number of files, lines added and removed, and up to 30 files with their own counts, plus the number of commits not pushed.

#### Scenario: Work in progress
- **WHEN** a branch changed 3 files (+120 −8) and has 2 unpushed commits
- **THEN** the panel shows "3 archivos · +120 −8" with the files, and "2 commits sin push"

### Requirement: Pull or merge request
The system SHALL find the PR/MR for the current branch with `gh` when the remote host contains `github`, and `glab` when it contains `gitlab`, showing number, title and state: draft, abierto, aprobado, cambios pedidos, mergeado or cerrado. The branch's PR/MR SHALL also show its CI state, read from the same `gh`/`glab` call: "✓ CI" when all checks passed, "✗ CI" when any failed, "● CI" while any is running, and nothing when it has no checks. When the CLI is missing or fails, the PR section SHALL say so and the rest SHALL keep working. PR/MR lookups SHALL run at most every 2 minutes per branch.

#### Scenario: GitLab at work
- **WHEN** the remote is `git@gitlab.company.com:team/app.git` and `glab` reports MR !17 opened
- **THEN** the panel shows "!17 abierto" with its title

#### Scenario: CLI not installed
- **WHEN** `glab` is not installed
- **THEN** the PR section shows "glab no está instalado"

#### Scenario: CI failed
- **WHEN** the branch PR #13 has one check with conclusion `FAILURE` and others `SUCCESS`
- **THEN** the card shows "#13 abierto" and "✗ CI"

#### Scenario: CI running
- **WHEN** the branch MR's `head_pipeline.status` is `running`
- **THEN** the card shows "● CI"

#### Scenario: No checks
- **WHEN** the branch PR has an empty `statusCheckRollup`
- **THEN** the card shows no CI state

#### Scenario: No extra process
- **WHEN** the PR is refreshed
- **THEN** exactly one `gh pr view` (or `glab mr view`) runs for the branch PR, as before

### Requirement: What Claude asked
When a pane is waiting, the panel SHALL show the tool and its main argument from the permission request (for example "Bash · git push origin main"). When a turn ends, the panel SHALL show the last text message Claude wrote in that session, wrapped to the panel width and limited to 8 lines. When the text is cut, the card SHALL end the last line with "…" and show "Ver completo ›". A click on the card SHALL open its whole text as Markdown over the pane area, titled "Claude · <tab title>", scrollable like a Markdown file and closed with Esc. A click on a link inside the card SHALL still open the link.

#### Scenario: Permission request
- **WHEN** Claude asks permission to run `git push origin main`
- **THEN** the panel shows "Pide permiso: Bash · git push origin main"

#### Scenario: Long reply
- **WHEN** Claude's last message wraps to 20 lines in the panel
- **THEN** the card shows 8 lines ending in "…" and "Ver completo ›"

#### Scenario: Read it all
- **WHEN** the user clicks the Claude card
- **THEN** the whole message opens over the pane area, and Esc returns to the terminal

### Requirement: Resumen panel and sidebar line
A 320-point **Resumen** panel on the right SHALL show the focused pane's context, toggled with Cmd+I (visible by default). Sidebar rows SHALL show a third line with the step and the PR/MR number when there is one.

#### Scenario: Toggle
- **WHEN** the user presses Cmd+I
- **THEN** the panel hides and the panes take its space

#### Scenario: The pane changes directory
- **WHEN** the focused pane moves from a git repository to a directory outside git
- **THEN** the panel shows "Fuera de un repo git", and going back to the repository shows its context again

### Requirement: Stay light
Context SHALL be computed off the UI thread. `git` runs SHALL be limited to one per repository every 5 seconds, plus one right after a Claude turn ends; panes in the same repository SHALL share results.

#### Scenario: Idle
- **WHEN** no pane is open in a git repository
- **THEN** no child processes are started

### Requirement: Context and tokens of the session
For a pane with a Claude Code session, the system SHALL compute the context in use as the input, cache-read and cache-creation tokens of the last assistant reply in its transcript. It SHALL also compute the tokens generated as the sum of output tokens over every reply of that transcript, each reply counted once. The panel SHALL show "Contexto <k> de <window> · <pct>% · <k> generados" under the model, with a thin bar that is warm at 80% or more. The sidebar row SHALL append "· <pct>%" to its status line. The window SHALL be `context_window` from the config when set. Otherwise it SHALL be the size reported by Claude Code's hooks or, without it, 200,000 tokens, or 1,000,000 when the context in use exceeds 200,000; and when that size is above 400,000 and the context in use is not, it SHALL be 400,000, near which Claude Code compacts by default. A size reported from inside a subagent SHALL be ignored, since it is the one of its own model. When the session ends, its context and tokens SHALL be dropped. Values SHALL update whenever the transcript is read after a hook. Reading SHALL be incremental: only bytes added since the last read are parsed for the sum.

#### Scenario: Mid session
- **WHEN** the hooks report a window of 200,000, the last reply used 100,000 input-side tokens and the session generated 48,000 output tokens
- **THEN** the panel shows "Contexto 100k de 200k · 50% · 48k generados" and the sidebar shows "· 50%"

#### Scenario: Model with a 1M window
- **WHEN** the hooks report a window of 1,000,000 and the context in use is 180,000
- **THEN** the panel shows "Contexto 180k de 400k · 45%"

#### Scenario: Near the limit
- **WHEN** the context in use is 340,000 of 400,000
- **THEN** the bar is drawn in the warm colour

#### Scenario: Large context
- **WHEN** the hooks report a window of 1,000,000 and the context in use is 520,000
- **THEN** the panel shows "Contexto 520k de 1M · 52%"

#### Scenario: Configured window
- **WHEN** `context_window = 1000000` and the context in use is 350,000
- **THEN** the panel shows "Contexto 350k de 1M · 35%"

#### Scenario: Subagent with a smaller model
- **WHEN** the session's window is 1,000,000 and a subagent's hook reports 200,000
- **THEN** the context is still measured against 400,000

#### Scenario: New conversation
- **WHEN** the session is at 85% and the user runs `/clear`
- **THEN** no percentage or warning is shown until the first reply of the new one

#### Scenario: No Claude
- **WHEN** the pane has no Claude session
- **THEN** no context line or percentage is shown

### Requirement: Warn before compaction
When the context in use of a session is at 80% or more of its window, the sidebar SHALL show its percentage in the warm colour, whatever the colour of the state, and the panel SHALL show "Cerca de compactarse" under the bar. While that session is done, the panel SHALL also show "Compactar ahora ›"; a click SHALL type `/compact` and Enter in its pane. The system SHALL NOT compact without a click.

#### Scenario: Warning in the sidebar
- **WHEN** a session in another tab goes from 78% to 81%
- **THEN** its row shows "81%" in warm

#### Scenario: Compact now
- **WHEN** the session is done at 85% and the user clicks "Compactar ahora ›"
- **THEN** Claude Code runs `/compact` in that pane

#### Scenario: Still working
- **WHEN** the session is working or waiting at 85%
- **THEN** the panel shows "Cerca de compactarse" without "Compactar ahora ›"

#### Scenario: After compacting
- **WHEN** the context drops to 12% with the next reply
- **THEN** the warning is gone

