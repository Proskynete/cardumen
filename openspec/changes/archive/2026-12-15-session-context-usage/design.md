## Context

Each hook sends `Request::Transcript(pane, path)` to the context worker. The worker reads the last 256 KiB (`transcript_tail`) for the last text and model. Claude Code writes one JSONL line per content block, and every line of a reply repeats that reply's `message.id` and `usage`.

## Goals / Non-Goals

**Goals:** live numbers at near-zero cost.

**Non-Goals:** dollar costs, per-tool breakdowns, history charts (Uso already has them).

## Decisions

- **Context from the tail.** The last assistant line's `input_tokens + cache_read_input_tokens + cache_creation_input_tokens` is the prompt size of the latest call, which is what fills the window.
- **Generated tokens, incremental.** The worker keeps a map from transcript path to (offset, sum, last message id, last output). New bytes are parsed up to the last newline. Consecutive lines with the same id replace that reply's output instead of adding to it. A transcript that shrank (rewritten) is read again from the start.
- **Window.** The transcript does not record the window size, so: the config's `context_window`, else 200k, else 1M when usage proves it is bigger. This is documented in the README.
- **Formatting.** `k` with no decimals below 1M ("112k"), "1M"/"1.2M" above. Pure function, tested.

## Risks / Trade-offs

- [A 1M-window session under 200k shows "de 200k"] → `context_window = 1000000` in the config fixes it. Usage beyond 200k corrects it automatically.
- [First read of a huge transcript] → it is one sequential read per session in the worker thread, then only new bytes.
