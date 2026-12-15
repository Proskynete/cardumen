## Context

The panel already draws the active tab's title and Claude's last message (cut at 8 lines). Tab renaming keeps its state in `State::renaming` (tab index, buffer, caret). Keys and IME go there whenever it is set, whichever widget started it. The Markdown viewer (`DocView`) opens `.md` files over the pane area.

## Goals / Non-Goals

**Goals:** reuse the rename state and the Markdown viewer, with no new modes.

**Non-Goals:** an expandable card inside the panel, or a scrollable panel.

## Decisions

- **Panel title = active tab rename.** A double click on the title calls `start_rename(active)`. The panel draws the edit buffer and caret when `renaming` targets the active tab. Alternative considered: a separate panel title. It would drift from the tab name for no gain.
- **Full message in the Markdown viewer.** `DocView.path` becomes `title: String`, plus `open_text(title, text)`. Files keep using `open_doc`. Alternative considered: growing the card in the panel. That needs panel scrolling and pushes the PR section off screen.
- **Hit order.** The card's hit-box is pushed after the card's links, so a click on a link opens the link and a click anywhere else opens the message.

## Risks / Trade-offs

- [The whole card being clickable can surprise someone selecting text] → there is no text selection in the panel today, and the pointer shows a hand over the card.
