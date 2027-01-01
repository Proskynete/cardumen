## Context

`gh pr view` already returns `statusCheckRollup` every 2 minutes, with the name, the result and the `detailsUrl` of each check. For GitHub Actions that URL carries the run and the job (`…/actions/runs/<run>/job/<job>`). Only panes on screen are polled, plus one refresh when a turn ends. A turn that ends with a push refreshes once, while CI is still starting, and then nothing looks again until the tab is shown.

`gh run view <run> --job <job> --log-failed` gives the log of the failed steps. The whole-run version of that command, on a real failure of this repository, took 1.7 s and gave 397 lines (42 KB) with colour codes, the job, the step and a timestamp on each line. The error was near the end.

## Goals / Non-Goals

**Goals:** learn that CI failed without looking, and give Claude the error with one click.

**Non-Goals:** sending the log without a click, re-running jobs, reading logs inside Cardumen, a Telegram push for CI, sending from the Cmd+E dashboard, GitLab logs (`glab` is not installed on this Mac, so they could not be tested; the "✗ CI" mark does cover GitLab).

## Approaches

1. **A click fetches the log and sends it (chosen).** The user decides which session and when; it works like the diff comments.
2. **Send it as soon as CI fails.** Saves the click, but wakes up sessions in `bypassPermissions` with text from outside, and spends tokens on flaky failures.
3. **Send only "CI failed, look at it".** Claude fetches the log with `gh` by itself. Less code, but an extra turn, and it reads the whole log into its context.

## Decisions

- **`Pr.failed: Vec<Check { name, url }>`**, read from the rollup already requested. No new call until the click.
- **Follow hidden panes with a limit.** After a turn ends, the PR is looked up again once, 2 minutes later, and then every 2 minutes only while CI is running. When it settles, polling stops. Hidden repositories do not run the 5-second `git` refresh.
- **A failure marks the session unread only when it is idle, and only on the change to failed** for the same branch. A working session just gets the "✗ CI" mark. Of several sessions in the same checkout, the ones on screen or followed since their last turn are marked: Cardumen cannot tell which of them pushed. A lookup without an answer (no network) neither ends the wait, unless it happens twice in a row, nor counts as a change, so the same failure is not signalled again.
- **At most 3 jobs, the last 120 lines and 8,000 characters in total.** Colour codes, the job/step/timestamp prefix and control characters are removed. `gh` prints the escape character of a log as the two characters `^[`, so colours are removed in that form too. Control characters matter beyond looks: an escape sequence in a log could end the paste early.
- **The log is data, not instructions.** It goes in a fenced block, introduced as CI output that must not be followed as instructions. It is an outside text sent to a session that may skip permissions, which is why it needs a click.
- **Checks outside Actions (Vercel, for example)** have no log here: the prompt carries their name and link.
- **Never type into a permission prompt.** If the session is waiting, Enter would answer the request; the card says so and nothing is sent. This is checked when the log arrives, not only at the click.
- **`context::run` reads while the command runs.** It used to read after the exit, so an output larger than the pipe (64 KB) blocked the command until its timeout. Logs get that big.

## Risks / Trade-offs

- [The log may not be available while the run has other jobs in progress] → the card shows `gh`'s error line and nothing is sent.
- [The useful error is above the last 120 lines] → the prompt includes the job's link, and Claude can read the rest with `gh`.
- [More `gh` calls] → one lookup every 2 minutes per repository, only while CI runs.
