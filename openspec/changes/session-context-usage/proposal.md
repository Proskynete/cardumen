## Why

With several Claude Code sessions open, it's hard to tell which one is about to fill its context (and compact) or how much a session has produced. The transcripts already hold the token counts, and Cardumen already reads them after every hook.

## What Changes

- The panel's Claude section shows, under the model, the session's context use and the tokens it has generated, for example "Contexto 112k de 200k · 56% · 48k generados". A thin bar is accent-coloured, and warm from 80%.
- The sidebar's status line adds the context percentage, for example "trabajando · 3m · 56%".
- The window is 200k tokens, or 1M once a session goes past 200k, unless `context_window` in the config says otherwise.
- No costs in dollars.

## Capabilities

### New Capabilities

### Modified Capabilities
- `session-context`: adds a requirement for the session's context use and generated tokens.

## Impact

`src/context.rs`: the transcript reader returns the last reply's context tokens, and the worker keeps a running, incremental sum of output tokens per transcript. `src/main.rs`: panel and sidebar. `src/config.rs`: optional `context_window`. No new processes.
