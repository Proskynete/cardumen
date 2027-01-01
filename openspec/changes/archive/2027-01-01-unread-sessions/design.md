## Context

`Pane.seen` is set to false when a pane becomes waiting or done, and to true in `about_to_wait` while the window is focused and the pane is the focused one. The Dock badge counts `!seen` panes with a Claude session. The sidebar, the tab dot and Cmd+J ignore it.

`SessionStart` maps to done (`status::transition`), so a session that was just opened in a pane without focus sets `seen = false`. With `notify.done = true` it also schedules a "Lista" push, although no turn ended.

## Goals / Non-Goals

**Goals:** tell finished-and-unread from finished-and-read at a glance, and reach the unread ones with the key already in use.

**Non-Goals:** a Dock bounce when a turn ends (with 5 sessions it would bounce all day; the badge already counts them), a mark in Cmd+P, keeping the unread mark across launches, marking a session unread by hand.

## Approaches

1. **Reuse `seen` (chosen).** Unread is `!seen` and done. No new state; the Dock and the sidebar cannot disagree.
2. **A fourth `Claude` state, `Unread`.** Every `match` on the state changes, and Telegram's "same state" check would break when reading a pane changes its state.
3. **An inbox view with the finished sessions.** One more screen for what the sidebar already lists.

## Decisions

- **Looking at a pane means focusing it** in a focused window, as today. In a split, the other visible pane stays unread until it gets the focus.
- **One order for Cmd+J:** sort by (not waiting, since), then the existing "next after the focused pane, wrapping". An unread pane leaves the list once visited, so repeated presses walk through all of them.
- **Pills at zero are hidden, and a pill that does not fit wraps to a second line.** Three pills do not fit in 230 points.
- **`hook.start` never marks unread nor pushes.** The notify spec already says "a turn that ends", so this is a fix to the code, not to that spec. `resume-conversation` needs it: resuming several sessions fires `SessionStart` in each.

## Risks / Trade-offs

- [A turn that ends in the focused pane while the user is away from the Mac counts as read] → it is on screen when they come back, and the Telegram push covers the absence.
