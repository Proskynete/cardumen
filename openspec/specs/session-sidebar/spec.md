# session-sidebar Specification

## Purpose
Group the panes by project in a sidebar that shows each Claude Code session's state and leads to the one that needs the user.
## Requirements
### Requirement: Sidebar
A 230-point sidebar SHALL be shown at the left by default and toggled with Cmd+B. Its top band holds the window controls. Below, summary pills SHALL show how many sessions are waiting, working and unread ("1 te espera", "3 trabajando", "2 sin leer"); a pill whose count is zero SHALL be hidden, and pills that do not fit SHALL wrap to a second line. A session is unread when its turn ended and its pane has not had the focus in a focused window since. Panes SHALL be grouped under their project name (the name of the git repository containing the pane's directory, else the directory name). Each row SHALL show a status dot and the tab's title, and under it the state with elapsed time: "te espera · 3m" (warm), "trabajando · 21m" (accent), "lista sin leer · 1m" (success), "lista · 1m" once read (muted), or "sin Claude" for panes without Claude Code (muted). The focused pane's row SHALL be highlighted. The tab bar and panes SHALL start to the right of the sidebar.

#### Scenario: Two projects
- **WHEN** panes run in `~/projects/cardumen` and `~/projects/blog/terminal` (a git repo named `terminal`)
- **THEN** the sidebar shows groups "cardumen" and "terminal" with their rows

#### Scenario: Toggle
- **WHEN** the user presses Cmd+B
- **THEN** the sidebar hides and the panes take the full width

#### Scenario: Finished out of sight
- **WHEN** a turn ends in tab 3 while tab 1 is active
- **THEN** its row shows "lista sin leer" in green and the summary shows "1 sin leer"

#### Scenario: Read
- **WHEN** the user goes to that pane
- **THEN** its row shows "lista" in muted and the "sin leer" pill is gone

#### Scenario: Finished in view
- **WHEN** a turn ends in the focused pane of the focused window
- **THEN** its row shows "lista", never "lista sin leer"

### Requirement: Jump to a session
Clicking a row SHALL activate its tab and focus its pane.

#### Scenario: Jump
- **WHEN** the user clicks a row for a pane in tab 3
- **THEN** tab 3 becomes active with that pane focused

### Requirement: Attention signals
A tab with any waiting pane SHALL show a warm dot before its title; a tab with an unread session and no waiting pane SHALL show a green dot. When a pane becomes waiting while the window is not focused, the Dock icon SHALL bounce once. The Dock icon SHALL show the number of sessions that are waiting or finished and not looked at yet, and nothing at zero. A session that only started or was resumed, with no turn ended, SHALL NOT count as unread nor send a push.

#### Scenario: Background permission request
- **WHEN** Cardumen is in the background and Claude Code in some pane asks for permission
- **THEN** the Dock icon bounces and that tab shows a warm dot

#### Scenario: Unread tab
- **WHEN** a turn ends in a tab that is not active
- **THEN** that tab shows a green dot and the Dock count goes up by one, without a bounce

#### Scenario: Session just started
- **WHEN** `claude` starts in a pane without the focus and `notify.done` is true
- **THEN** the row shows "lista", the Dock count does not change and no push is sent

### Requirement: Jump to a waiting session
Cmd+J SHALL activate the tab and focus the pane of a session that needs the user: first the waiting panes from longest-waiting to newest, then the unread ones from the oldest to the newest. Each press SHALL move to the next one after the focused pane, wrapping around. With no waiting and no unread session, Cmd+J SHALL do nothing.

#### Scenario: One waiting session
- **WHEN** only the pane in tab 4 is waiting and the user presses Cmd+J
- **THEN** tab 4 becomes active with that pane focused

#### Scenario: Cycle through several
- **WHEN** panes A (waiting 5m) and B (waiting 1m) are waiting and the user presses Cmd+J twice
- **THEN** focus goes to A, then to B

#### Scenario: Waiting before unread
- **WHEN** pane A finished 10 minutes ago and is unread, pane B has been waiting for 1 minute, and the user presses Cmd+J twice
- **THEN** focus goes to B, then to A

#### Scenario: Nothing waiting
- **WHEN** no session is waiting or unread and the user presses Cmd+J
- **THEN** nothing changes

