## Why

Two small frictions in the Resumen panel:
- The panel's title is the tab's name, but renaming means finding the tab and double-clicking it there.
- Claude's last message is cut at a few lines with "…", and there is no way to read the rest without scrolling back in the terminal.

## What Changes

- Double-clicking the panel's title renames the active tab, with the same inline field, caret and keys as renaming from the tab bar.
- The Claude card is clickable: it opens the whole message in the Markdown viewer, over the pane area, scrollable and closed with Esc.
- When the message is cut, the card shows "Ver completo ›".
- The card's limit is 8 lines, as drawn today. The spec said 12.

## Capabilities

### New Capabilities

### Modified Capabilities
- `tabs`: Rename tab can also start from the Resumen panel's title.
- `session-context`: What Claude asked adds the full-message view and fixes the line limit at 8.

## Impact

`src/main.rs` only: the panel title and Claude card hit-boxes, the panel title edit drawing, and `DocView` showing text that is not a file (`title` instead of `path`). No new dependencies.
