# split-panes Specification

## Purpose
Work on several terminals in one tab by splitting it into nested panes.
## Requirements
### Requirement: Split
Cmd+D SHALL split the focused pane into two side by side, and Cmd+Shift+D SHALL split it into two stacked. The new pane SHALL run a new login shell in the focused pane's working directory, without the welcome banner, and SHALL take focus. Splits SHALL nest, and siblings SHALL share space evenly until a divider is dragged. A sibling added later SHALL get an average share, and the others SHALL keep their proportion.

#### Scenario: Split right
- **WHEN** a tab has one pane and the user presses Cmd+D
- **THEN** the tab shows two panes of equal width separated by an 8-point gap, and the right one has focus

#### Scenario: Nested split
- **WHEN** the user presses Cmd+D and then Cmd+Shift+D
- **THEN** the left pane keeps its full height and the right half is split into top and bottom

### Requirement: Pane size
Each pane SHALL have its own grid size computed from its rectangle, and its PTY SHALL be resized whenever the layout or window changes.

#### Scenario: tput in a split
- **WHEN** a 120-column window is split right
- **THEN** `tput cols` in each pane reports about half of the columns

### Requirement: Drag the divider
Dragging the gap between two panes with the left button SHALL move the boundary with the pointer, resizing only the panes on its two sides, and SHALL stop when a pane would get narrower than 160 points or shorter than 90. The pointer SHALL show a resize arrow over the gap and during the drag. The PTY SHALL be resized only when its columns or rows change. Nothing SHALL happen while another view covers the panes.

#### Scenario: Wider left pane
- **WHEN** three panes are side by side and the user drags the first gap to the right
- **THEN** the first pane grows, the second shrinks by the same amount, and the third does not change

#### Scenario: Minimum size
- **WHEN** the user drags a gap past the edge of the window
- **THEN** the pane on that side stays 160 points wide

#### Scenario: Window resized after a drag
- **WHEN** the left pane takes 70% of the width and the user makes the window smaller
- **THEN** it still takes 70%

### Requirement: Focus
Exactly one pane per tab SHALL have focus. A click inside a pane SHALL focus it. Cmd+Option+Arrow SHALL move focus to the nearest pane in that direction. Keyboard input, paste and scroll SHALL go to the focused pane. Unfocused panes SHALL draw a hollow cursor and SHALL NOT blink.

#### Scenario: Move focus left
- **WHEN** two side-by-side panes exist, the right one is focused, and the user presses Cmd+Option+Left
- **THEN** the left pane gets focus

### Requirement: Close pane
Cmd+W SHALL close the focused pane (terminating its shell). When a pane's shell exits, the pane SHALL close. Its sibling SHALL take over the freed space and focus.

#### Scenario: exit in a split
- **WHEN** two panes exist and the user types `exit` in the right one
- **THEN** the left pane fills the tab and has focus

