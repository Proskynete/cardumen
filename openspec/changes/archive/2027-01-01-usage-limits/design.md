## Context

Claude Code documents one local source for these numbers: the JSON it passes to the `statusLine` command, with `rate_limits.five_hour` and `rate_limits.seven_day`, each with `used_percentage` (0 to 100) and `resets_at` (epoch seconds). It comes only with Pro, Max or Ultra plans, after the session's first reply, and either window can be missing. The documented hook fields do not include it, and transcripts only record a limit once it is reached.

`statusLine` holds a single command, and on this Mac Orca installed its own. Outside Orca that command prints nothing.

## Goals / Non-Goals

**Goals:** see the limits before reaching them, from official data and without breaking the current status line.

**Non-Goals:** limits of a single model (the "Fable limit" reached on 2026-12-08 is not in that JSON), history or forecasts, a push when a limit is near, a status line drawn by Cardumen inside Claude Code.

## Approaches

1. **Wrap the status line (chosen).** Documented data, no network. The cost is sharing a setting with other tools.
2. **Ask Anthropic's server with the token of the Claude session.** It means reading a credential and calling an endpoint that is not documented for this. It breaks "liviana y privada".
3. **Estimate from the transcripts.** The percentage would rest on a guess of the plan's limit.

## Decisions

- **The new command reads the JSON, sends it to the socket when `CARDUMEN_SOCKET` exists, and always passes the same JSON to the previous command**, whose output is what Claude Code shows. Outside Cardumen nothing changes.
- **The report goes in the background with its output closed**, so the status line never waits for the socket.
- **Only `rate_limits` is used.** Cardumen discards the rest of the JSON when it parses the line.
- **The values belong to the account, not to a pane.** An idle session can repeat an old value, so: a later reset time replaces the window; the same one (within 60 seconds) keeps the higher percentage; an earlier one is ignored. Usage only goes up inside a window.
- **A window disappears when its reset time passes**, until a session reports the new one. Nothing is shown before the first report: no zeros that look real.
- **It goes above the "Uso" button**, which is already the place to look at usage.

## Risks / Trade-offs

- [Orca, or another tool, writes its status line again and Cardumen's is lost] → the numbers stop and disappear at the reset; running `install-hooks.py` again wraps the new one. The README says so.
- [The documentation does not say that the status line inherits the environment variables] → checked with Claude Code 2.1.358 (task 1.1): it gets `CARDUMEN_SOCKET`, `CARDUMEN_PANE` and both windows, even before the first reply when an earlier session left them known.
- [Two Claude accounts at once] → their windows are mixed: the one that resets later wins. Not handled.
- [Usage from another device shows only after the next reply here] → acceptable: it corrects itself when working.
