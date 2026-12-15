## MODIFIED Requirements

### Requirement: What Claude asked
When a pane is waiting, the panel SHALL show the tool and its main argument from the permission request (for example "Bash · git push origin main"). When a turn ends, the panel SHALL show the last text message Claude wrote in that session, wrapped to the panel width and limited to 8 lines. When the text is cut, the card SHALL end the last line with "…" and show "Ver completo ›". A click on the card SHALL open its whole text as Markdown over the pane area, titled "Claude · <tab title>", scrollable like a Markdown file and closed with Esc. A click on a link inside the card SHALL still open the link.

#### Scenario: Permission request
- **WHEN** Claude asks permission to run `git push origin main`
- **THEN** the panel shows "pide permiso: Bash · git push origin main"

#### Scenario: Long reply
- **WHEN** Claude's last message wraps to 20 lines in the panel
- **THEN** the card shows 8 lines ending in "…" and "Ver completo ›"

#### Scenario: Read it all
- **WHEN** the user clicks the Claude card
- **THEN** the whole message opens over the pane area, and Esc returns to the terminal
