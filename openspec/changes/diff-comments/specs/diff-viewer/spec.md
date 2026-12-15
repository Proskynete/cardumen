## ADDED Requirements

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
