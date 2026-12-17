---
title: "Scoped Commit History Reusing the Read-Only Review Viewer"
status: Accepted
date: 2026-12-17
deciders: [Marc]
tags: [history, commits, timeline, groups, review-viewer, read-only, remote-machines, ui]
adrId: 261217-1
---

# Scoped Commit History Reusing the Read-Only Review Viewer

## Context

RepoMan's review path covers unsaved changes and the most recent save per
repository. The requested step beyond it is a `gll`-like history: a flat,
newest-first list of commits that can be opened for any one repository, any
one curated group, or all discovered repositories, with the selected commit's
diff visible in the same place. The first user for this pass is a senior
developer who wants developer-grade density (author, short hash, keyboard
walking), while RepoMan's existing plain-language defaults, German/English
parity, read-only promise, and single-window behaviour still apply to the
product as a whole.

Two facts in the existing architecture shape the decision:

1. **Any commit's diff is already reviewable.** The saved-state review resolves
   an optional `commitHash` to a `base..target` pair
   (`review/saved.rs::resolve_saved`): `base` is the commit's first parent
   (empty tree for a root commit), `target` is the resolved commit. Both
   `review_project` and `review_file` already accept `mode: Save` plus that
   hash, including rename/binary/image/whitespace/bounds handling and the
   read-only viewer. What is missing is the list of commits and a workspace
   that composes the list with the existing viewer body.
2. **Curated groups and remote machines already exist.** `AppConfig.groups`
   stores explicit repository paths (and a repository may belong to several
   groups); discovery yields the current set of repositories, and the source
   abstraction reaches local and remote repositories through the same service
   layer (ADR 261129-1). RepoMan already has an all-repos virtual view
   (ADR 261030-2).

The sb tool's `~/.config/sb/repos.toml` uses selector/glob groups with computed
membership and overlap. That is a different group model from RepoMan's
explicit, action-oriented groups; adopting it live would introduce a second
source of truth, host-specific paths shown in browser mode, and remote
repositories that do not exist in that file.

## Decision

### 1. One scoped history, not three features

A history request resolves a **scope** to a set of repository identities:

- `repo`: one repository identity (path + owning machine),
- `group`: the current members of one curated RepoMan group,
- `all`: every currently discovered repository, local and remote.

The same read-only history command, timeline component, and detail workspace
serve all three scopes. Group scope is resolved from existing `AppConfig.groups`
at open/refresh time; overlap dedupes by repository identity. All scope
includes every discovered repository plus optional narrowing by one or more
existing groups. Scope/filter/selection are session-only; no new persisted
configuration or metadata is added, and no external group registry is read.

New read-only backend query lists commits per repository through the existing
`GitRunner` and source abstraction (local and remote variants), bounded by
concurrency and a per-repository cap for the requested page. The current
checked-out branch is the source of history in this version; all-branches and
graph views are deferred. Results merge into one flat list ordered by commit
timestamp descending with a deterministic tie-break (hash, then repository
identity) so paging is stable. Pagination uses per-repository progress
(cursors/windows), not a single global timestamp cut, so uneven histories and
new commits do not duplicate or skip entries across pages. The first page is
50 entries; **Load more** extends the scope with no hard history cap. A slow,
unreadable, or unreachable repository/machine contributes a partial-results
notice and never blocks the rest of the timeline.

### 2. Reuse the existing commit comparison

Selecting a history entry opens the commit in the existing review content by
requesting the saved-state comparison for that repository and `commitHash`.
No second diff engine or alternate preview rules are created. Commit semantics:

- **Base**: first parent (the target branch's previous state); a root commit
  compares against the empty tree.
- **Merge commits**: clearly labelled in the row and compared against the first
  parent, matching `resolve_saved`, with a plain-language explanation rather
  than a combined diff or an empty view.
- **Unavailable/garbage-collected commits**: the existing unavailable notice
  fills the detail pane; the rest of the list stays usable.

### 3. Master-detail workspace, not drawer plus modal

History is one workspace with a commit list and a detail pane showing the
existing review body (file list and before/after content). Selecting a row
updates the detail immediately; Up/Down walks the list while the detail
follows; Escape closes the workspace and restores focus to the opener. The
existing `ReviewViewer` modal shell stays for current flows, but its body is
extracted into a reusable content component that both the modal and the
History workspace mount. This removes the need for stacked overlays (a drawer
that opens a modal per commit) and keeps focus/Escape behavior unambiguous.
On narrow widths the workspace collapses to a list-first/detail-on-selection
view.

### 4. Flat chronological rows with repository names only

Rows are a flat, newest-first table; no day sections or graph in this version.
Columns are: repository name (only in group/all scopes), commit message
(primary, truncated), author, relative time (exact timestamp on hover/focus),
and a muted copyable short hash. Remote rows add a machine label; local rows
do not. Repository names are never replaced by full paths. When two
repositories in the visible scope share a name, only those colliding names get
a short qualifier (parent folder name, or machine name if needed), with full
path/machine still available in tooltip and accessible description.

### 5. Entry points and live behaviour

- Repository row **History** action (group workspace and all-repos page) opens
  repo scope.
- Group-level **History** action (group menu) opens that group's scope.
- Sidebar **History** entry opens all-repositories scope.
- The workspace header names the current scope and offers a scope switcher
  (repo/group/all as applicable) plus group filter chips in all scope.

While History is open, new commits do not move or insert rows automatically.
Existing change notifications mark the workspace stale and a quiet
**New saves available · Refresh** notice offers explicit refresh; refresh
keeps the selected entry and scroll when still present, otherwise selects the
nearest surviving entry or an empty detail state. All strings are in the
app-owned German/English dictionaries; empty, loading, stale, partial-failure,
and unavailable states name the next action.

## Consequences

Positive:

- One query, one list, one workspace, and the existing commit comparison cover
  all three scopes; future additions (filters, other scopes) are inputs rather
  than new screens.
- Commit diffs inherit the review viewer's bounds, image/binary/whitespace
  handling, plain-language labels, and accessibility instead of drifting.
- Existing curated groups become useful for reading, with no new group storage
  and no coupling to another tool's host-specific config.
- Bounded per-repository fan-out and partial-failure isolation keep remote or
  large workspaces responsive; read-only guarantees stay intact.

Negative / costs:

- Extracting a reusable review body from `ReviewViewer` is a non-trivial
  refactor of existing UI and must not regress current review flows.
- Multi-repository paging with per-repository cursors and merge ordering adds
  state and test surface; naive timestamp paging would be simpler but wrong.
- The remote source protocol needs a read-only history query in addition to
  existing review/status calls, and must stay bounded on large repositories.
- Duplicate-name disambiguation and partial-failure notices need careful
  localized copy and tests.
- A checked-out-branch-only, flat timeline omits all-branch/graph views that a
  `gll --all --graph` user might eventually expect; they remain deferred.

## Alternatives Considered

| Alternative | Rejected because |
|---|---|
| Drawer list that opens the existing review modal per commit | Stacks two overlays with competing focus/Escape behaviour, wastes width for diffs, and breaks the iterative scan → select → next rhythm history is for. |
| Build a separate history diff renderer or duplicate preview components | Duplicates bounds, image/binary/whitespace handling, labels, and accessibility; guarantees drift from the reviewed-change viewer. |
| Implement per-repo, per-group, and all-repo histories as separate features/screens | Triples query, pagination, and layout work and produces divergent UX despite sharing almost every behavior. |
| Adopt sb-style selector/glob groups or read `~/.config/sb/repos.toml` live in RepoMan | Creates a second source of truth; selectors like `/topdata/*` are host-specific, unavailable in browser mode on another machine, and cannot describe remote-machine repositories. Deferred as a separate optional group enhancement. |
| Resolve "all repos" by shelling one `git log` across a directory or eagerly querying everything | Cannot cover repositories on different machines; unbounded latency and output; wrong abstraction for the current discovered-repository model. |
| Single global timestamp cursor for Load more across repositories | Same-second commits can be skipped or duplicated, and sparse repositories need independent windows; per-repository progress is required for stability. |
| Show full paths in the repository column | Clutters the default scan view; tooltip plus collision-only disambiguation gives uniqueness without path noise. |
| Auto-prepend new commits while the list is open | Shifts rows under the cursor while reviewing, risking selection of the wrong commit; a stale notice with explicit refresh is safer. |
| Include all branches, graph layout, day grouping, author/message search, or range selection in v1 | Scope creep; current-branch flat chronological timeline is the smallest useful slice, and graph/day grouping are presentation additions that can layer on later. |
| Eagerly load complete history for every repository on open | Violates bounded-operation and 2–5 s responsiveness goals; a bounded first page plus explicit Load more preserves responsiveness with no depth cap. |

## Related Decisions

- [ADR 261028-1 — Shared service layer for Tauri desktop and browser access](ADR__261028-1__shared-service-tauri-desktop-and-axum-web.md)
- [ADR 261030-2 — Virtual all-repos view with curated groups](ADR__261030-2__virtual-all-repos-view-and-curated-groups.md)
- [ADR 261030-4 — Typed application event bus](ADR__261030-4__typed-event-bus-for-desktop-and-web.md)
- [ADR 261119-1 — Plain-language base with Git wording overlay](ADR__261119-1__plain-language-base-with-git-wording-overlay.md)
- [ADR 261129-1 — Remote machines over one multiplexed connection, polled](ADR__261129-1__remote-machines-over-ssh-polling.md)
- Spec: `specs/004-diff-viewer/spec.md`
- Spec: `specs/006-remote-machines/spec.md`
- Spec: `specs/007-history-timeline/spec.md`
