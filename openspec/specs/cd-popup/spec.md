# cd-popup Specification

## Purpose
Pick a folder from a list under the cursor while typing `cd`, without changing the shell.
## Requirements
### Requirement: Folder popup for cd
While the focused pane is on its main screen, scrolled to the bottom, with no Claude session and its shell in the terminal foreground, and the cursor row up to the cursor ends in `cd`, `z` or `pushd` followed by a space and an optional partial path, Cardumen SHALL show a box under the cursor listing up to 8 directories of the partial path's folder (relative to the shell's real directory, `~/` as home), ranked by fuzzy match on the partial name, in name order when it is empty. Links to directories SHALL be listed too. Hidden directories SHALL be listed only when the partial name starts with `.`, and names with a control character never. The box SHALL NOT show while another view or a text field of Cardumen is open. The box SHALL disappear when the line no longer reads so, and SHALL not open when nothing matches.

#### Scenario: Visible folders by default
- **WHEN** the shell is at its prompt in `~` and the user types `cd `
- **THEN** the box lists `Applications/`, `Claude/`, `Desktop/`… and none of `.config/`, `.ssh/`

#### Scenario: Hidden folders on demand
- **WHEN** the user types `cd .c`
- **THEN** the box lists `.cache/`, `.claude/`, `.config/`… and no visible folder

#### Scenario: Not inside a program
- **WHEN** vim or Claude Code is running in the pane and the text `cd ` appears at the cursor
- **THEN** no box is shown

### Requirement: Keys while the box shows
With no row selected, Tab SHALL fill in the first row and every other key, and any key with a modifier, SHALL reach the shell as today. ↓ SHALL select the first row; then ↑/↓ SHALL move the selection (↑ past the first row clears it), Enter or Tab SHALL fill in the selected row, and Esc SHALL clear the selection and hide the box until the partial name changes. A click on a row SHALL fill it in. Filling in SHALL type into the shell one Backspace per character of the partial name, then the folder name shell-escaped and a `/`.

#### Scenario: Tab takes the first match
- **WHEN** the line reads `cd dsk` with `Desktop/` first and the user presses Tab
- **THEN** the shell receives three Backspaces, `Desktop/`, and the line reads `cd Desktop/`

#### Scenario: Enter runs the command when nothing is selected
- **WHEN** the line reads `cd projects` and the user presses Enter without touching ↓
- **THEN** the shell receives Enter and changes directory

#### Scenario: Descend into a subfolder
- **WHEN** the user fills in `projects/`
- **THEN** the box reopens with the folders of `~/projects`

