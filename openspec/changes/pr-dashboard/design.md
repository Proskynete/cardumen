## Context

- The panel's PR data comes from `context.rs`. `pull_request` and `open_prs` call `gh`/`glab` per repo through `context::run`, which handles the PATH, no-prompt env, timeout and error line. `Pr`, `PrState` and `Ci` already map GitHub/GitLab states and CI.
- Full views over the pane area already exist: Usage (Cmd+U, loaded off the UI thread and sent back through the event-loop proxy), the diff viewer (Cmd+G) and the Markdown viewer. They share `content_rect`, `esc_button`, `overlay()` key gating, `wrap_md`/`draw_md` and `diff::visible`/`clamp` for scrolling.
- `worktree::ensure(repo, name)` reuses or creates `<repo>/.claude/worktrees/<name>` on branch `<name>`. A missing branch is created from `HEAD`.
- Both CLIs answer GraphQL (verified: `gh api graphql` search returns number, title, url, isDraft, additions/deletions, reviewDecision, repo, author, comments and the last commit's `statusCheckRollup`; `glab api graphql` `currentUser { authoredMergeRequests, reviewRequestedMergeRequests }` returns iid, title, webUrl, draft, approved, userNotesCount, project path, author, headPipeline status and diffStatsSummary).

## Goals / Non-Goals

**Goals:** one query per provider per refresh, nothing running while the view is closed, reuse of the existing overlay and Markdown machinery.

**Non-Goals:** write actions (approve, merge, comment, assign), issues and notifications, user-configurable sections or filters, background polling or desktop notifications, more than 30 rows per provider and section (no paging), GitHub Enterprise hosts.

## Decisions

- **GraphQL, not `gh search prs` / `glab mr list`.** `gh search prs --json` has no reviewDecision, CI or line counts, and `glab mr list` is per-repo. With GraphQL, one call per provider fetches all three sections:
  - GitHub: three aliased `search(type: ISSUE)` fields with `is:pr is:open archived:false` plus `author:@me`, `review-requested:@me` or `repo:<owner/name>`.
  - GitLab: `currentUser { authoredMergeRequests(state: opened), reviewRequestedMergeRequests(state: opened) }` plus `project(fullPath:) { mergeRequests(state: opened) }`.
  - The "Este repo" part is added only when the focused repo is on that provider.
  - Alternative considered: per-section CLI list commands. That means 3–6 processes per refresh with fewer fields.
- **New module `prs.rs`**, separate from `context.rs`. `context` is per-pane, periodic and cheap. The dashboard is on demand and cross-repo. `prs.rs` holds `Row`, `Detail`, the queries, the parsers (pure functions over JSON, unit-tested with captured responses) and `load(focused_repo) -> Dashboard`. It reuses `context::run`, `PrState` and `Ci`. The preview is built as Markdown (`preview_md`) and drawn with `wrap_md`/`draw_md`.
- **GitLab hosts.** Use the host of the focused repo's remote when it is GitLab, else `gitlab.com`, passed as `glab api --hostname`. Alternative considered: enumerate every host in glab's config. That's more parsing for a case (several GitLab instances) the user does not have today. It can be revisited without spec changes.
- **Preview loaded on selection.** Description, checks and reviewers per PR are too heavy to fetch for 60 rows. On selection, one call fetches them:
  - GitHub: `gh pr view <url> --json body,statusCheckRollup,reviews,reviewRequests,comments`.
  - GitLab: GraphQL `project(fullPath).mergeRequest(iid) { description, headPipeline { jobs { name status } }, reviewers { username mergeRequestInteraction { reviewState } }, userNotesCount }`.
  - It's debounced by 150 ms so holding j/k does not spawn a process per row, and cached by URL while the view is open.
- **Threading like Usage.** Opening sends a request to a worker thread. Results come back as a user event and the view redraws. A list younger than 2 minutes is reused, and "r" forces a refresh.
- **Layout.** Section tabs at the top, a table on the left (about 60% of the width), and the preview on the right, scrolled with the Markdown viewer's code. Below 900 logical px the preview goes under the table. Columns cut with "…" through `label`'s max width. Relative time is formatted in `prs.rs` ("hace 5 min", "hace 3 h", "hace 2 d", "hace 3 sem").
- **Checkout.** Find an open pane whose repo's `origin` URL matches the PR's repository (host + path, ignoring `.git` and ssh/https differences). Then, in that pane's main checkout:
  1. `git fetch origin <branch>`.
  2. Create a local tracking branch if it is missing.
  3. `worktree::ensure(repo, <branch>)`.
  4. Open a tab named after the branch in the worktree.

  Unlike "Nuevo · <change>", it does not run `claude`: it's for reviewing. Fork PRs (head repo ≠ base repo) are refused: their branch is not on `origin`.
- **Shortcut Cmd+E.** Cmd+P (switcher), Cmd+U, Cmd+G and the others are taken. "E" is free.

## Risks / Trade-offs

- [GraphQL schemas change between versions: GitLab's `reviewState`, GitHub's `statusCheckRollup`] → parsers treat missing fields as "unknown" and never fail the whole list. The tests use real captured responses.
- [Search can be slow, 1–3 s] → off the UI thread. The list shows "Cargando…", and old data stays visible while a refresh runs.
- [Rate limits on GitHub search (30/min)] → at most one search query per open or "r", and the 2-minute reuse.
- [Branch names with "/" make nested worktree folders] → `git worktree add` handles nested paths. The tab is named with the full branch.
- [Matching clones by remote URL misses clones with another remote name] → only `origin` is checked. A miss shows the "Abre un panel en <repo>" notice, never a wrong checkout.

## Migration Plan

Additive. The only change to existing behavior: the panel's "Ver los N abiertos" opens the dashboard instead of the browser list. Each row still opens the browser with Enter. Rollback is reverting the change.
