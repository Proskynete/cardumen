## Context

`context_window(used, configured)` returns the config value, else 200k, else 1M above 200k. Claude Code 2.1.345 and later sends `context_window.context_window_size` in hooks such as `PostToolUse`, `PermissionRequest` and `Stop`, which already reach Cardumen. That is the model's size; its documentation adds that current models with a native 1M window compact near 400K by default, at about 367K. Local transcripts agree: 31 of the 61 compactions were near 370k. The rest were lower, from 200k up, and the transcripts do not explain why.

## Goals / Non-Goals

**Goals:** a percentage that means "how close to compacting", and time to choose the moment.

**Non-Goals:** compacting without a click, predicting the early compactions, reading `autoCompactWindow` from Claude's settings (it can come from settings, a flag, a variable or a per-model value; whoever changes it sets `context_window`), a push or an unread mark (a turn that ends is already unread).

## Approaches

1. **Size from the hook, limited to 400k (chosen).** Right for current models with their default settings, with one line in the config for the rest.
2. **Learn the size from past compactions.** It adjusts by itself, but the early ones would pull it down with no visible reason.
3. **Only change the 80% to another number.** The 200k to 1M jump would still be wrong on both sides.

## Decisions

- **Reference size:** `context_window` from the config; else the size the hook reports, or without it 200k up to 200k used and 1M above; and if that size is over 400k while the context in use is not, 400k. Past 400k (it happens: one session reached 523k) the full window is used.
- **Hooks that carry `agent_id` do not set the size.** They fire inside a subagent and report the window of its model, which can be smaller.
- **The numbers are dropped when the session ends.** After `/clear` the old percentage stayed until the next reply, which now would be a false warning.
- **Warning at 80%**, the threshold the bar already uses: 320k of 400k leaves about 47k before compaction.
- **"Compactar ahora ›" types `/compact` and Enter in the pane**, only while the session is done. While it is working or waiting the link is not shown: Enter could answer a permission request.

## Risks / Trade-offs

- [Claude Code changes its default size] → one constant, with the link to the documentation next to it.
- [Text left unsent in Claude's prompt box would be sent together with `/compact`, as a message] → the same happens with the diff comments; the box is in view when the user clicks.
- [Older models with a 1M window compact later than 400k] → the warning comes early; `context_window` fixes it.
