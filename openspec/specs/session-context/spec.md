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
For a pane with a Claude Code session, the system SHALL compute the context in use as the input, cache-read and cache-creation tokens of the last assistant reply in its transcript. It SHALL also compute the tokens generated as the sum of output tokens over every reply of that transcript, each reply counted once. The panel SHALL show "Contexto <k> de <window> · <pct>% · <k> generados" under the model, with a thin bar that is warm at 80% or more. The sidebar row SHALL append "· <pct>%" to its status line. The window SHALL be `context_window` from the config when set, else 200,000 tokens, else 1,000,000 when the context in use exceeds 200,000. Values SHALL update whenever the transcript is read after a hook. Reading SHALL be incremental: only bytes added since the last read are parsed for the sum.

#### Scenario: Mid session
- **WHEN** the last reply used 100,000 input-side tokens and the session generated 48,000 output tokens
- **THEN** the panel shows "Contexto 100k de 200k · 50% · 48k generados" and the sidebar shows "· 50%"

#### Scenario: Near the limit
- **WHEN** the context in use is 170,000 of 200,000
- **THEN** the bar is drawn in the warm colour

#### Scenario: Large context
- **WHEN** the context in use is 350,000 and no `context_window` is set
- **THEN** the panel shows "Contexto 350k de 1M · 35%"

#### Scenario: No Claude
- **WHEN** the pane has no Claude session
- **THEN** no context line or percentage is shown

