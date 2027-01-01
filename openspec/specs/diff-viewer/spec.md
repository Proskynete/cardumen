# diff-viewer Specification

## Purpose
Show the full diff of the current branch inside Cardumen, file by file, without leaving the terminal.
## Requirements
### Requirement: Compute the diff
For the focused pane's repository, the system SHALL compute the diff of the working tree against the same base as Cambios: the merge base of `HEAD` with `origin/HEAD`, `origin/main` or `origin/master` (first that exists), else `HEAD`. Untracked files that are not ignored SHALL be included as entirely added. The computation SHALL run off the UI thread when the viewer opens and when the user refreshes it, and the viewer SHALL show "Calculando diff…" until the first result.

#### Scenario: Uncommitted and untracked work
- **WHEN** a branch has one committed change, one modified file not yet committed and one new untracked file
- **THEN** the viewer lists all three files

### Requirement: Parse unified diffs
The system SHALL parse the unified diff into files, hunks and lines with old and new line numbers. It SHALL recognise new, deleted and renamed files (with the old path), binary files ("Binary files … differ") and "\ No newline at end of file" markers.

#### Scenario: Rename with edits
- **WHEN** `a.rs` was renamed to `b.rs` and one line changed
- **THEN** the file is shown as `b.rs`, renamed from `a.rs`, with one removed and one added line

#### Scenario: Binary file
- **WHEN** a PNG changed
- **THEN** the file is listed and its body says it is binary

### Requirement: Size limits
The system SHALL read at most 3 MB of diff in total and keep at most 5000 lines per file. When a limit is hit, the viewer SHALL show "diff truncado".

#### Scenario: Generated lockfile
- **WHEN** a lockfile changed by 40000 lines
- **THEN** its first 5000 lines are shown followed by "diff truncado"

### Requirement: Viewer layout
The viewer SHALL cover the pane area, between the sidebar and the Resumen panel and under the tab bar. On the left it SHALL list the files (about 240 pt wide) with path and +/− counts, highlighting the selected one. On the right it SHALL show the selected file's unified diff in the monospace font: hunk headers muted on a subtle band, added lines on a green tint, removed lines on a red tint, context lines plain, old and new line numbers in a muted gutter, and long lines cut with `…` without wrapping. Only visible lines SHALL be drawn.

#### Scenario: Reading a hunk
- **WHEN** a hunk replaces line 12 of a file
- **THEN** the removed line shows old number 12 on red and the added line shows new number 12 on green

### Requirement: Open, navigate and close
Clicking a file in Cambios SHALL open the viewer at that file; Cmd+G SHALL open it at the first file of the focused pane's repository. Esc or Cmd+G SHALL close it. While open, keystrokes other than Esc and Cmd shortcuts SHALL NOT reach any shell. Trackpad and wheel SHALL scroll the diff, or the file list when the pointer is over it; `j`/`k` and the arrow keys SHALL scroll by one line, Space/PageDown and Shift+Space/PageUp by one page, `n`/`p` SHALL select the next/previous file, clicking a file SHALL select it, and `r` SHALL recompute the diff.

#### Scenario: From the panel
- **WHEN** the user clicks `src/main.rs` in Cambios
- **THEN** the viewer opens with `src/main.rs` selected and its diff at the top

#### Scenario: Esc
- **WHEN** the viewer is open and the user presses Esc
- **THEN** the panes return with the same tab and pane focused

#### Scenario: Outside git
- **WHEN** the focused pane is not inside a git repository and the user presses Cmd+G
- **THEN** nothing opens

### Requirement: Comment lines and send them to Claude
In the diff viewer, a click on an added, removed or context line SHALL select it, and Shift+click SHALL extend the selection to the range between the two lines in the same file. The selection SHALL be drawn with an accent tint. "c" SHALL open a one-line field at the bottom of the diff for a comment on the selection. Enter SHALL save it, Esc SHALL cancel it, and while the field is open keys SHALL go to it. Lines with a comment SHALL show a "●" mark in the gutter. The footer SHALL show the number of comments and the last one. "u" SHALL remove the last comment. Comments SHALL be kept per repository until sent, also across closing the viewer.

"s" SHALL send every comment as one prompt to the pane the viewer was opened from, using bracketed paste followed by Enter. The prompt lists each comment as `path:start-end` (new line numbers, or old numbers marked "(eliminadas)" for removed lines only), the quoted lines (at most 6 per comment), and the comment text. After sending, the comments SHALL be cleared, the viewer SHALL close and that pane SHALL get the focus. If that pane is gone or has no Claude session, "s" SHALL show "Ese panel no tiene una sesión de Claude" and keep the comments.

#### Scenario: Comment a range
- **WHEN** the user clicks new line 120 of `src/main.rs`, Shift+clicks line 124, presses "c", types "extrae esto a una función" and presses Enter
- **THEN** lines 120–124 show "●" and the footer reads "1 comentario · extrae esto a una función"

#### Scenario: Send
- **WHEN** there are two comments and the user presses "s" on a diff opened from a pane where Claude is waiting
- **THEN** that pane receives one prompt with both comments, the viewer closes and the pane is focused

#### Scenario: No Claude in the pane
- **WHEN** the pane the diff was opened from runs only a shell and the user presses "s"
- **THEN** the footer shows "Ese panel no tiene una sesión de Claude" and the comments stay

#### Scenario: Close and reopen
- **WHEN** the user comments a line, presses Esc, and opens the diff again with Cmd+G
- **THEN** the comment is still there

