# Quickstart Validation: Commit History Timeline

This is a run/validation guide for `specs/007-history-timeline/spec.md`. It
does not contain implementation code; see [data-model.md](data-model.md) and
[contracts/](contracts/) for shapes and behavioral rules.

## Prerequisites

- RepoMan dependencies installed: `pnpm install` (frontend) and a Rust
  toolchain with the pinned `rust-toolchain.toml`/MSRV 1.80+.
- System `git` available for fixtures and local repositories.
- For remote validation: an SSH-reachable machine configured in RepoMan with
  at least one discovered remote repo (existing 006 setup; nothing installed on
  the remote machine).
- For desktop validation: the Tauri dev environment; for browser validation:
  `pnpm` + `cargo` + `mprocs` and a sibling `../topdata-design-system` checkout
  as required by `scripts/dev-up.sh`.
- Create scratch repositories/commits in `/tmp/opencode` (or another temporary
  location) so validation never touches real work. Include at least one repo
  with several commits, a merge commit, a root commit, an empty-subject commit
  (optional), and one unborn repository (`git init` with no commits).

## Automated gates

```bash
# Rust unit/parity/read-only/review regression tests
cargo test --manifest-path src-tauri/Cargo.toml

# Frontend helper/store/component/i18n tests
pnpm test

# Type checking
pnpm typecheck

# Formatting and lint gates (must be clean)
cargo fmt --check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
```

Expected outcome: all pass. In particular, tests must cover the obligations in
[contracts/history-query.md](contracts/history-query.md) C9 and
[contracts/history-workspace.md](contracts/history-workspace.md) C10, including
local/remote history parity, before/after read-only assertions, pagination
edges (same-second ties, sparse repos, new commits between pages), merge/root
comparison bases, keyboard/focus/ARIA, and DE/EN key parity.

## Run the app for manual validation

Desktop:

```bash
pnpm tauri dev
```

Browser mode:

```bash
./scripts/dev-up.sh
# Open http://localhost:5183 (UI proxies /api to http://127.0.0.1:8787)
```

For a direct HTTP smoke test against the backend (browser mode, adjust token
if configured), see [contracts/history-query.md](contracts/history-query.md) C1:

```bash
curl -s -X POST http://127.0.0.1:8787/api/repositories/history \
  -H 'Content-Type: application/json' \
  -d '{"scope":{"kind":"repo","repoKey":"/tmp/opencode/history-demo"},
       "groupFilterIds":[],"repositories":["/tmp/opencode/history-demo"],
       "continuation":null,"pageSize":50}'
```

Expected: `200` with `entries` newest first (message/author/timestamp/shortHash/
hash/isMerge/isRoot/repoKey/repoName/machine), `sources` with `state`/`errorCode`,
`cursors`, and `hasMore`. A second call with `continuation.sources` equal to the
first `cursors` returns older entries with no duplicate `(repoKey, hash)` and no
skipped entries, even if a new commit is made between calls. If some source is
unreachable/slow, the response still returns available entries plus an
`unavailable` source status within the 5 s target.

## Manual scenarios

### 1. Single repository (US1, SC-001/002/003)

1. Open a repository row's **History** action from either the group workspace or
   the all-repos page.
2. Confirm a flat newest-first list with message, author, relative time, and
   muted short hash; no repository column; no full paths.
3. Hover/focus the time for the exact timestamp; copy the short hash and confirm
   localized feedback.
4. Select a normal commit, then another: the right detail pane updates in the
   same workspace (loading/ready files and before/after comparison, existing
   display modes/notices); selected row is visibly highlighted.
5. Select a merge commit: row shows a merge mark; detail explains comparison
   against the branch's previous state and shows files vs first parent.
6. Select the root commit: files appear as newly added; root explanation shown.
7. Test an unborn repository row: empty state says nothing is saved yet and
   names the next action; no error.
8. Run `git status --porcelain=v1` and `git rev-parse HEAD` before/after the whole
   session: unchanged; no files/index/refs modified. Close with the close control
   and Escape; focus returns to the opener.

### 2. Group scope (US2, SC-004/005)

1. Hover/focus a sidebar group and use its **History** action.
2. Confirm a flat newest-first merged timeline across current members, each row
   showing a repository-name column and machine label only for remote rows.
3. Select entries from two different repositories and confirm each detail diff
   matches that repository/commit.
4. Include a repo in two selected groups, or a group with overlapping members:
   commits appear once per repo identity.
5. Include an unreachable/unreadable member: other entries load within target and
   one clear partial notice names the unavailable member(s) and next action.
6. Create two same-named repos in different folders (and optionally on different
   machines): only colliding names show a short parent/machine qualifier in the
   row; full path/machine is in tooltip/accessible description.
7. Remove a repo from the group in the group editor, then explicitly **Refresh**
   the History workspace: its commits disappear from that scope.

### 3. All repositories + filter + load more (US3, SC-006)

1. Use the sidebar top-level **History** entry; confirm it opens all-scopes with
   repository names, machine labels for remote entries, and group filter chips.
2. Select one or more group chips: only current members of those groups remain,
   overlaps dedupe; clear restores the full timeline. Select a group with no
   repos in the workspace: empty state says so, not an error.
3. With >50 commits in scope, confirm first page is 50 and **Load more** appends
   older entries with no duplicates/skips; repeat across ≥5 pages of uneven
   repos.
4. Make a new commit while the workspace is open (do not refresh): rows do not
   shift/prepend; a quiet new-saves notice with **Refresh** appears. Load more
   still appends without inserting the new commit. Press **Refresh**: new commits
   appear; selected commit and scroll position are preserved if still present;
   if it was removed/rewritten (e.g. amend/rebase/reset in the scratch repo), a
   history-changed notice appears and selection moves to the nearest surviving
   entry or empty detail.
5. Open with no discovered repos / no commits: localized empty state with next
   action.

### 4. Keyboard, screen reader, and language (US4, SC-007/008/010)

1. Open History from the keyboard at each entry point; verify visible focus.
2. With the list focused, press Down/Up repeatedly (≥10 entries): selection
   moves one row and detail follows; verify roving focus stays visible.
3. Tab through scope selector → group filter chips (all scope) → list → detail
   controls → close; confirm logical order and visible focus.
4. Press Escape: workspace closes and focus returns to the opener control.
5. Inspect with a screen reader: active scope, selected entry, loading/loading-
   more, empty, stale, partial unavailable, history-changed, and copy feedback
   are announced via labeled status/region roles.
6. Switch language to German and back: every label/state/action switches with no
   missing strings; commit messages/authors remain raw.
7. Resize to a narrow window: list-first/detail-on-selection layout works;
   repository name/time/selection stay visible; secondary columns may collapse
   with hover/focus text; no unhandled error or hanging spinner.
