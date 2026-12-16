## 1. Data (`src/prs.rs`)

- [x] 1.1 Types: `Provider`, `Row` (provider, repo, number, title, author, url, state, ci, added, removed, updated, branch, is_fork), `Detail` (body, checks, reviewers, comments), `Section { Mine, Review, Repo }`, `Dashboard` (rows per section, per-provider error, fetched-at)
- [x] 1.2 GitHub list query: one `gh api graphql` call with aliased `search` fields for `author:@me`, `review-requested:@me` and, when the focused repo is on GitHub, `repo:<owner/name>` (`is:pr is:open archived:false`, first 30)
- [x] 1.3 GitLab list query: one `glab api graphql --hostname <host>` call with `currentUser { authoredMergeRequests, reviewRequestedMergeRequests }` and, when the focused repo is on GitLab, `project(fullPath) { mergeRequests(state: opened) }` (first 30)
- [x] 1.4 Parsers from JSON to `Row`, reusing `PrState`/`Ci` mapping; missing fields → unknown, never a failed list; unit tests with captured responses (GitHub with/without CI, GitLab with pipeline, empty, partial errors)
- [x] 1.5 Merge and sort rows by update time; per-provider error line ("glab no está instalado", "glab no tiene sesión (glab auth login)", CLI error line)
- [x] 1.6 Relative time in Spanish ("hace 5 min", "hace 3 h", "hace 2 d", "hace 3 sem") with tests
- [x] 1.7 Detail fetch: `gh pr view <url> --json body,statusCheckRollup,reviews,reviewRequests,comments` and GitLab GraphQL `mergeRequest(iid)` (description, pipeline jobs, reviewers, notes); parsers with tests

## 2. View state and loading (`src/main.rs`)

- [x] 2.1 `PrsView` state (section, selection, scroll, cached `Dashboard`, detail cache by URL, notice); `overlay()` includes it; keys gated like Usage
- [x] 2.2 Worker thread: load on open (reuse if < 2 min), "r" refresh; results via the event-loop proxy; keep old rows visible while refreshing
- [x] 2.3 Detail load on selection with 150 ms debounce, cached per URL
- [x] 2.4 Cmd+E toggles (opens on "Míos"); panel "Ver los N abiertos" opens on "Este repo"; Esc and the "esc" button close

## 3. Drawing

- [x] 3.1 Header with section tabs and counts; "Cargando…" and per-provider error lines
- [x] 3.2 Table: provider mark, repo, number, title, author, CI, state pill, +/−, relative time; columns cut with "…"; selection highlight; click selects
- [x] 3.3 Preview: title, Markdown description (`wrap_md`/`draw_md`), checks, reviewers with state, comment count; scrolls; below 900 logical px goes under the table

## 4. Actions

- [x] 4.1 Up/Down, j/k, Tab/Shift+Tab; Enter/"o" opens in the browser; "y" copies the URL
- [x] 4.2 "c": find a pane whose repo's `origin` matches the PR repo (host + path, ssh/https and `.git` ignored); refuse forks and unmatched repos with a notice
- [x] 4.3 Checkout: `git fetch origin <branch>`, local tracking branch if missing, `worktree::ensure_remote`, open a tab named after the branch (no `claude`); git errors shown as the notice

## 5. Date range and clicks

- [x] 5.1 `prs::Range` presets and the `since` date; `updated:>=` in the GitHub searches and `updatedAfter` in the GitLab lists; tests
- [x] 5.2 Chips above the rows (click and "f"), refetch on change, preset kept in `State`, cache keyed by preset
- [x] 5.3 A click on a row selects it and opens it; hand pointer; "hace N años" past a year

## 6. Verify

- [x] 6.1 `cargo test`, `cargo clippy` with no new warnings
- [x] 6.2 By hand: GitHub personal PRs and GitLab work MRs together in "Míos"; "Por revisar"; "Este repo" in both kinds of repo; glab logged out shows its line while GitHub still lists; checkout of a same-repo PR; no `gh`/`glab` process while the dashboard is closed

> Closed 2026-12-15: tests, clippy and `live_load` against the real gh and glab sessions (both providers, no errors) passed; the user used the dashboard and the date range. Spec aligned with the design: one GitLab host (the focused repo's, else gitlab.com), and the tab bar stays visible.
