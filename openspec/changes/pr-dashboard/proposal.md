## Why

The panel's PR section shows only the focused repo's branch PR and its newest open ones. The PRs I write and the ones waiting for my review live across many repos, on two hosts: GitHub (personal) and GitLab (work). Today seeing them means opening both websites. A gh-dash-style view inside Cardumen puts them in one place, next to the sessions that work on them.

## What Changes

- New full view over the pane area, the "PRs" dashboard, like the Usage view and the diff viewer. It opens with Cmd+E or from the panel's "Ver los N abiertos" link, and closes with Esc, Cmd+E or the "esc" button.
- Three sections as tabs:
  - "Míos": open PRs/MRs I authored, across all repos.
  - "Por revisar": open PRs/MRs where my review is requested, across all repos.
  - "Este repo": open PRs/MRs of the focused pane's repo.
- GitHub and GitLab results are merged into one list, newest update first. Each row is marked with its provider.
- Row columns: provider, repo, number, title, author, CI, review state, +/− lines, updated (relative, Spanish).
- A preview on the right for the selected row: the description as Markdown, the checks, the reviewers and their state, and the comment count. It is loaded when the row is selected.
- Actions, read-only: open in the browser, copy the URL, and open the PR's branch in a worktree tab. The last one reuses change-worktree and is offered only when the PR's repo is open in some pane. No approve, merge or comment in this version.
- A provider whose CLI is missing or not logged in shows its reason in place of its rows. The other provider keeps working.

## Capabilities

### New Capabilities
- `pr-dashboard`: the cross-repo PR/MR dashboard. Covers data from `gh`/`glab`, sections, rows, preview, navigation and read-only actions.

### Modified Capabilities

## Impact

- New module `src/prs.rs`: queries, parsing and the `Pr` row/detail types. It reuses `context::run`, `PrState`/`Ci` and `usage::parse_ts`; the preview is Markdown drawn by the existing renderer.
- `src/main.rs`: drawing, input and state for the view. The "Ver los N abiertos" link opens the view instead of the browser.
- `src/worktree.rs`: worktree for an existing remote branch (fetch, then `ensure`).
- No new dependencies. It uses one `gh api graphql` call and one `glab api graphql` call per refresh, off the UI thread.
