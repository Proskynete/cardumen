## ADDED Requirements

### Requirement: Follow CI to the end
For a pane that is not on screen, the system SHALL look up its branch's PR/MR again 2 minutes after a Claude turn ends there, and then every 2 minutes only while its CI is running. It SHALL stop when CI passes, fails or has no checks; a single lookup that gets no answer SHALL NOT stop it. These lookups SHALL NOT start the 5-second git refresh for that repository.

#### Scenario: CI finishes out of sight
- **WHEN** Claude pushes and ends its turn in a hidden tab, and CI fails 5 minutes later
- **THEN** Cardumen learns it within about 2 minutes, without the tab being shown

#### Scenario: Settled
- **WHEN** CI has passed and the pane stays hidden with no new turn
- **THEN** no more `gh` or `glab` processes start for it

### Requirement: Signal a CI failure
While the CI of a pane's branch is failed, its sidebar row SHALL show "✗ CI" in warm next to the PR/MR number. When the CI of the same branch changes to failed and the pane's session is done, the session SHALL become unread, unless its pane is focused in a focused window. The same failure SHALL mark it only once. A failure that was already there when the branch was first looked up SHALL NOT mark it.

#### Scenario: Failure in another tab
- **WHEN** the CI of PR #60 goes from running to failed and its session finished and was already read
- **THEN** the row shows "#60 ✗ CI" and "lista sin leer", and Cmd+J leads to it

#### Scenario: Already read
- **WHEN** the user looks at that session and CI is still failed at the next lookup
- **THEN** the row keeps "✗ CI" and the session stays read

#### Scenario: Claude is working
- **WHEN** CI fails while the session is working
- **THEN** the row shows "✗ CI" and stays "trabajando"

### Requirement: Send a CI failure to Claude
When the branch PR on GitHub has failed checks and the focused pane has a Claude session, the PR card SHALL show "Enviar a Claude ›". A click SHALL fetch, off the UI thread, the log of the failed steps of up to 3 failed GitHub Actions jobs, and send one prompt to that session: the PR number, each failed check with its link, and the end of the logs, at most 120 lines and 8,000 characters in total. Colour codes, control characters and the job, step and time prefixes SHALL be removed. The log SHALL be in a fenced block introduced as CI output and not as instructions. A failed check that is not from GitHub Actions SHALL go with its name and link only. While it is fetching, the link SHALL say "Buscando el log…" and ignore clicks. If a log cannot be fetched, or the session is waiting on the user or gone when it arrives, the card SHALL say why and nothing SHALL be typed. Nothing SHALL be sent without a click.

#### Scenario: Failed job
- **WHEN** the job "Clippy and tests" failed in PR #49 and the user clicks "Enviar a Claude ›"
- **THEN** the session gets one prompt with "#49", "Clippy and tests", its link and the end of its log, without colour codes

#### Scenario: Check from another service
- **WHEN** the only failed check is "Vercel"
- **THEN** the prompt has its name and link, and no log

#### Scenario: Claude is waiting
- **WHEN** the session is waiting for a permission when the log arrives
- **THEN** nothing is typed and the card says "Claude espera tu respuesta"

#### Scenario: Log not available
- **WHEN** `gh` answers that the log is not available yet
- **THEN** the card shows that line and nothing is typed

#### Scenario: Escape sequences in the log
- **WHEN** the log contains the sequence that ends a bracketed paste
- **THEN** it is removed and the whole prompt arrives as one paste

#### Scenario: GitLab
- **WHEN** the branch MR on GitLab has a failed pipeline
- **THEN** the card shows "✗ CI" without "Enviar a Claude ›"
