# Research: Commit History Timeline

Phase 0 research for `specs/007-history-timeline/spec.md` under ADR 261217-1.
Each decision below resolves an unknown in the implementation plan; none is a
`NEEDS CLARIFICATION` marker.

## R1 — Scope resolution and the discovered-repository snapshot

**Decision**: The Rust service owns scope resolution. A history request carries
`scope` (`repo`, `group`, or `all`), an optional `groupFilterIds` list (used only
for `all`), and the current discovered-repository keys snapshot supplied by the
frontend (`repositories: string[]`). The service parses each key with
`RepoKey::parse`, derives the display name from the last path segment, the parent
folder name from the path, and the machine name from the key (`None` = local).
Scope resolution rules:

- `repo`: validate the key and return exactly that one source.
- `group`: look up the group in the current `AppConfig.groups` snapshot; missing
  group → command error `group-not-found`; members are the group's current
  `repoPaths`, deduplicated by repository key and sorted by key. If the group
  has no member paths, the resolved source list is empty (group-empty state).
  A member key absent from the snapshot is still a member and will surface as an
  unavailable source rather than being silently dropped (FR-019).
- `all`: base set is the deduplicated, key-sorted discovered-repository
  snapshot (local and cached remote repositories). With no group filter, every
  discovered repository is in scope. With `groupFilterIds` non-empty, collect
  the union of the selected groups' current `repoPaths` and intersect it with
  the discovered snapshot (FR-007: filtering applies to currently resolved
  repositories). Overlapping selected groups dedupe by repository key. Unknown
  filter group ids → command error `group-not-found`.

Group membership and the discovered snapshot are read at **open/refresh** time.
**Load more** uses the frozen source descriptors and cursors returned by the
previous page rather than re-resolving scope, so group edits or a new discovery
do not shift pages mid-read (FR-006). Changing scope/filter or explicitly
refreshing resolves again against current membership (FR-012/FR-017).

**Rationale**: Local discovered repositories live in the frontend session/cache
today (`service::list_repositories` only returns cached remote rows), while
remote cached rows and groups are already in the backend config. Passing the
current discovered key snapshot lets the Rust service remain the single place
that resolves scope, dedupes, validates keys, and derives display identity,
without adding a new persisted repository registry or making the frontend
duplicate scope logic. Key-only input is small and validated; all display
metadata (name/path/parent/machine) is derived server-side.

**Alternatives considered**:

- Resolving `all` in the frontend and sending a resolved key list. Rejected:
  puts scope/dedupe/filter policy in Vue, violating the one-core boundary and
  splitting behavior between desktop/web.
- Persisting a backend repository catalog or reading `/topdata`/external group
  registries. Rejected by FR-006/FR-023 and ADR 261217-1: no new persisted
  metadata, no external source of truth, remote/browser compatibility.
- Re-walking scan paths on every history open to resolve `all`. Rejected:
  violates the 5 s target and bounded-operation rule; discovery is user-driven
  and already cached in the session.

## R2 — Deterministic ordering and anchored per-repository pagination

**Decision**: The timeline is flat, newest-first by commit timestamp (`%ct`,
Unix seconds) with tie-break `hash ascending`, then `repoKey ascending`. Each
response page is merged from per-source chunks and sorted with that total order.

Each source query uses a per-repository **progress cursor** with two parts:

```text
anchor         full commit hash of the source's HEAD when first queried for this open/refresh
lastTimestamp  optional timestamp of the last consumed commit for this source
lastHash       optional full hash of the last consumed commit (present iff lastTimestamp is)
```

- On initial/refresh (`cursor` absent), the source resolves the current checked-out
  `HEAD` (the anchor) and returns up to `pageSize + 1` commits reachable from it.
  A root commit is included normally; an unborn branch returns an empty chunk
  (status `empty`), not an error. Detached HEAD/worktree uses `HEAD`; shallow
  repositories return only available commits.
- On **Load more**, the source repeats the query against the stored `anchor`
  (not the possibly advanced current `HEAD`) and returns commits strictly *after*
  the exclusive boundary `(lastTimestamp, lastHash)` in `(timestamp desc, hash asc)`
  order, up to `pageSize + 1` entries. If `anchor` can no longer be resolved
  (history rewritten/GC), the source reports `history-changed` for that source.
- The service fetches at most `pageSize + 1` per source, merges/sorts all chunks,
  and returns the first `pageSize`. `hasMore` is true iff the merged list has
  more than `pageSize` entries. For each source that contributed at least one
  consumed entry, its cursor advances to the last consumed entry's
  `(timestamp, hash)`; a source with zero consumed entries keeps its previous
  cursor (anchor preserved, boundary unchanged), so its entries are not lost.
- The frontend appends pages and defensively skips duplicate
  `(repoKey, hash)` keys.

Because the anchor pins each source's starting `HEAD`, new commits arriving
while the workspace is open never enter **Load more** pages and never shift
cursors; they trigger only the stale notice. Refresh resets anchors.

Per-repo queries are bounded: local implementation uses read-only `GitRunner`
commands with the system `git`; a timestamp window around the cursor boundary
is used so equal-timestamp ties are filtered by hash in the shared parser. The
remote script performs the same filtered, bounded query and emits the same
log format; local and remote both parse through the same function in
`history.rs`, and parity tests pin equality (including same-timestamp clusters,
root/merge commits, empty subjects, and multi-page walking).

**Rationale**: A single global timestamp cutoff cannot guarantee zero duplicates
or skips across same-second ties or sparse repositories; a global `--skip`
shifts when new commits arrive. Per-source anchor + keyset boundary gives stable
pages for uneven histories and new commits, while `pageSize + 1` per source
determines `hasMore` without fetching unbounded history. The anchor also gives a
clear `history-changed` failure when the source history is rewritten.

**Alternatives considered**:

- Global `offset`/`skip` across all repositories → shifts with new commits and
  duplicates/skips.
- Single global timestamp cursor → same-second commits can be skipped or
  duplicated, sparse repos lose entries.
- Fetching complete history per repository then slicing → violates bounds and
  responsiveness targets.
- Offset-only per-repo `git log --skip N` with a new HEAD each page → new commits
  shift offsets and duplicates appear; no cheap rewrite detection.
- Pure keyset without an anchor (`HEAD` each page) → new commits with older/
  equal clock timestamps could leak into a Load more page, violating FR-017.

## R3 — Service and transport boundary

**Decision**: Add a read-only `query_history` operation in the shared service:

- Rust domain module `src-tauri/src/history.rs` holds serializable DTOs
  (`HistoryRequest`, `HistoryContinuation`, `HistoryScope`, `HistoryPage`,
  `HistoryEntry`, `HistoryCursor`, `HistorySource`, `HistorySourceStatus`,
  `HistorySourceCursor`), the shared Git-log parser, and
  pure helpers for scope source resolution, ordering/merge, cursor advancement,
  page slicing, and validation tests.
- `RepositorySource` gains one method, `history_page(key, cursor, limit)`,
  implemented by `LocalSource` (through `GitRunner`) and `RemoteSource`
  (through the framed static script). It returns an anchor plus commit records
  or a `SourceError`; it never returns a full timeline or writes anything.
- `service::query_history(config, registry, request)` resolves sources (or uses
  continuation cursors), runs the bounded fan-out, handles timeouts/partial
  failures, merges/sorts/slices the page, and updates cursors/source statuses.
- Tauri: thin `#[tauri::command] query_history(request)` in
  `commands/git_commands.rs`, registered in `main.rs`.
- Web: thin `POST /api/repositories/history` handler in `web.rs` behind the
  existing token middleware, using the same request/response DTOs.
- Frontend: `backend.queryHistory(request)` selects Tauri `invoke` or HTTP POST;
  no component calls `invoke`/`fetch` directly.

**Rationale**: Matches ADR 261028-1 / Principle II and existing 004/006 command
patterns. The `RepositorySource` seam is already the single local/remote
abstraction; adding one read-only method rather than branching in components
keeps desktop and web behavior identical.

**Alternatives considered**:

- Separate per-scope commands (`repo_history`, `group_history`, `all_history`) →
  duplicates resolution/paging/error policy and contradict FR-002.
- Frontend calling `git log` through a generic command → leaks repository logic
  and violates the one-core/thin-transport rule.
- Reusing `list_repo_changes` or the review project call as a history source →
  those return working-tree/single-commit data, not log pages or cursors.

## R4 — Remote history script, parity, and read-only proof

**Decision**: Add one static POSIX script `history_script()` in
`machines/scripts.rs`, assembled with the shared `PREAMBLE` framing
(`@@meta`, `@@state`/`@@anchor`/`@@commits`/`@@error`, `@@done`; exact byte
lengths; no shell interpolation of user data). Input over stdin (one item per
line):

```text
<repo path on the machine>
<anchor full hash or ->
<lastTimestamp or ->
<lastHash or ->
<limit>            (server-clamped integer, 1..=201)
```

The script `cd`s to the repo, verifies a Git repository, checks whether `HEAD`
exists (unborn → `state=unborn` with no commits), validates an explicit anchor
(missing/unresolvable → `error=history-changed`), and runs read-only `git log`
against the anchor with timestamp/hash boundary filtering and `limit + 1` cap,
emitting the same NUL/record-delimited fields the local `GitRunner` helper
returns. `RemoteSource::history_page` parses `meta`/`state`/`error`/`anchor`/
`commits` and maps failures to stable `SourceError` codes; the shared parser in
`history.rs` and `review`-style DTO mapping keep local/remote results identical.
No `git` operation in the script writes refs, the index, or the working tree;
`GIT_OPTIONAL_LOCKS=0` stays set by the preamble.

Parity/read-only tests extend `sources/parity_tests.rs` using `LocalShTransport`
against `tempfile` repositories, running the same fixtures through `LocalSource`
and `RemoteSource` and asserting equal anchors/entries/source statuses, plus
before/after `git status`, `HEAD`, and `.git` mtime checks. Script unit tests
assert `meta`/`done` framing, no path interpolation, and validation behavior.

**Rationale**: Follows 006's zero-install SSH framed-script approach and its
multi-layer Git constraint (system CLI, never a library). A static script with
stdin data prevents quoting/injection issues and keeps remote browser/desktop
behavior identical.

**Alternatives considered**:

- New remote daemon/helper or installing a binary → forbidden by 006/FR-020.
- Per-repository multiple SSH round trips for metadata → slower; one framed
  script per page query matches existing review/action patterns and allows
  multiplexed masters.
- Passing shell-interpolated paths/anchors → unsafe; rejected.

## R5 — Reusing the saved-state review comparison and extracting the body

**Decision**: History detail does not add a diff backend. On selecting an entry
the frontend calls the existing commands with the entry's repository key and
hash:

```json
{ "path": "<repoKey>", "mode": "save", "commitHash": "<full hash>" }
```

for `review_project`, and the same plus `filePath`/`oldPath` for `review_file`.
The existing `review/saved.rs::resolve_saved` and the remote review script
already resolve a commit to `first-parent..commit` (empty tree for a root
commit), so merge commits compare against the first parent and root commits show
new files without a missing-parent error. Add explicit regression tests for a
merge commit (base = first parent) and root commit (base = empty tree) through
the explicit `commitHash` path; no new diff/renderer code is written.

Extract the presentational body of `ReviewViewer.vue` into
`src/components/reviews/ReviewContent.vue`: props for `comparison`, `preview`,
`selectedPath`, `displayMode`, `loadingProject`, `loadingFile`, and optional
empty-state copy slots; events for `select-file` and `update:display-mode`. It
owns the existing loading/unavailable/unreadable/empty/ready states, file list,
preview section, notices, image/binary/text rendering, and display-mode switch.
`ReviewViewer.vue` keeps its modal shell, header, project navigation, stale
banner, refresh, footer, and store calls, mounting `ReviewContent` inside;
History's `HistoryDetailPane.vue` mounts the same component with its own commit
header + merge/root explanation and a history-specific empty-commit message
slot. Existing `review-viewer.test.ts` and new regression tests prove the modal
still renders the same states/controls.

Unavailable commits (`save-not-found` from the existing review path) show the
existing unavailable notice inside the detail pane while the list remains
usable (FR-021). Merge entries are marked in the list and detail; a
plain-language explanation (from the entry's `isMerge`) describes comparing
with the previous state of the line; root entries explain that all files are
new (FR-010).

**Rationale**: Preserves every existing review guarantee (bounds, image/
binary/whitespace handling, labels, accessibility) by construction and matches
ADR 261217-1 §2–3. No stacked modal/detail overlay.

**Alternatives considered**:

- Duplicating preview components/diff logic for history → drift and forbidden by
  FR-010/ADR.
- Adding a new `review_commit` backend endpoint → duplicates the existing
  `save + commitHash` contract; existing tests/parity already cover it.
- Opening the existing `ReviewViewer` modal from each row → stacked overlays and
  focus/Escape conflict; explicitly rejected by the ADR.

## R6 — Bounded fan-out, timeouts, and partial failures

**Decision**: `service::query_history` runs source queries concurrently under a
semaphore (`HISTORY_CONCURRENCY = 8`, with per-machine remote guidance no greater
than the existing per-machine bound of 4) and caps work:

- `HISTORY_PAGE_SIZE = 50` default; optional request `pageSize` clamped to
  `1..=200` (tests/config may use a smaller value).
- Per-source query limit is `pageSize + 1` (for `hasMore` and cursor merge).
- Each source query is wrapped in a per-source timeout
  (`HISTORY_SOURCE_TIMEOUT = 4 s`), and the whole page collection has an overall
  deadline (`HISTORY_COLLECT_DEADLINE = 4.5 s`, below the 5 s SC-001 target).
  Tasks still pending at the deadline are cancelled/aborted (SSH children have
  `kill_on_drop`; Tokio process drops kill them) and reported as unavailable
  with code `history-timeout`.
- A source error never fails the page: its `HistorySourceStatus` becomes
  `unavailable` with the stable code (`not-a-repository`, `machine-unreachable`,
  `machine-auth-required`, `machine-host-key-unknown`, `machine-timeout`,
  `machine-git-missing`, `machine-folder-unreadable`, `history-changed`,
  `history-timeout`). Other sources' entries and cursors still render. Unborn/
  empty sources become status `empty` and are skipped without error.

Limits/timeouts are internal constants with an injectable-limit helper so unit
tests can use short deadlines/synthetic slow sources without sleeping seconds.
No mutex/read lock is held across `.await`.

**Rationale**: Satisfies SC-001/SC-005 and Principle V while preserving all
available results; the existing 20 s transport timeout is too long for the 5 s
product target, so the service enforces a tighter page deadline. Bounded
concurrency prevents N-repository fan-out from exhausting processes/connections.

**Alternatives considered**:

- Rely on the existing 20 s transport timeout per query → misses 5 s target and
  can queue many slow requests.
- Sequential fan-out → slower across many sources and poor partial-failure
  behavior.
- Failing the whole query on first error → violates FR-014/SC-005.

## R7 — Stale detection, explicit refresh, and selection/scroll reconciliation

**Decision**: While History is open, the frontend detects repository changes for
sources in the current frozen source set and sets `stale = true` without touching
entries/cursors/selection:

- Local: the existing `repo:fs-changed` event path triggers
  `refreshSingleRepo`; when that refresh reports a changed
  `state.headCommitHash` for a key in the History source set, mark History stale.
- Remote: `repos-refreshed` deltas already replace the row's `GitRepoState`;
  when `state.headCommitHash` changes for a key in the History source set, mark
  History stale.
- Successful save flows also cause the row's head commit to change and therefore
  mark stale through the same comparison.
- Incoming changes never insert/reorder/prepend rows. The workspace shows a quiet
  notice (`New saves available · Refresh` equivalent DE+EN) with an explicit
  Refresh button (FR-017).

On **Refresh** (explicit): re-resolve scope/filter/catalog with fresh anchors
and reload the previously loaded page window (at least the first page). While
the selected entry's old sort key is ahead of the reloaded last entry and
`hasMore` is true, request additional continuation pages using the fresh
cursors until either the selected entry is found, its old sort-position boundary
is passed, or history ends. Then reconcile:

1. Clear `stale`, replace entries/cursors/sources with the fresh result.
2. If the selected `(repoKey, hash)` still exists, keep it selected and restore
   the list scroll position to keep that row in view.
3. If it disappeared, show a `history-changed` notice (DE+EN, next action), clear
   its detail cache, and select the nearest surviving entry (clamped old index
   or last remaining) or show the empty detail state when none survive.
4. If any previously loaded entry disappeared, keep the history-changed notice
   even when the selection survived; removed entries are never shown as current.
5. If sources became unavailable/vanished, merge statuses, show the
   partial/unavailable notice, and keep other sources' entries.

If the selected commit itself can no longer be resolved by the review backend,
the detail pane shows the existing unavailable notice (FR-021) and the list
stays usable.

**Rationale**: Satisfies FR-017/SC edge cases without auto-mutation: new saves
are discovered through existing typed events, not a new polling channel, and the
old selected sort key bounds refresh page-walking so a removed selection does
not scan unbounded history.

**Alternatives considered**:

- Re-fetch list automatically on every event → moves rows under the user's
  cursor; forbidden by FR-017.
- New history event channel/polling loop → duplicates existing watcher/monitor
  and violates single event bus (ADR 261030-4/261129-1).
- Refresh always resets to page 1 and loses selection/scroll → fails FR-017.

## R8 — Repository display names, collision disambiguation, empty states

**Decision**: Backend source descriptors carry `key`, `name` (last path segment),
`parentName`, `path` (absolute path on the owning machine), and `machine`
(`null` = local). Default row text (multi-repository scopes) uses the bare name
only and never the path. A pure frontend helper in `src/lib/history.ts`
disambiguates collisions over the **resolved source set** (not just loaded
pages):

1. If a name is unique in the visible source set → bare `name`.
2. If multiple sources share `name` and their `parentName`s are distinct among
   the colliding set → `name` plus short parent-folder qualifier (localized
   template, e.g. `name · parent`).
3. If parent folder also collides → use machine label (`t('machines.thisComputer')`
   for local, machine name for remote).
4. Full `path` and machine remain in the row's tooltip/title and accessible
   description; never in default row text.

Rows in group/all scopes include a repository column; single-repo scope hides
it (FR-003). Remote rows always show a machine label (FR-005); local rows do
not. Duplicate repository keys are deduped; same-name repositories never merge
into one identity.

Empty/partial states are derived in a helper with explicit cases (FR-019):
no repositories discovered; selected group has no repositories; selected filter
group has no repositories in the current workspace; filter matches no
repositories; repository/scope has no commits yet (unborn); selected
commit/comparison unavailable; some sources unavailable (partial notice naming
unavailable source display names + next action). Unreadable/vanished sources
show unavailable notices, never an empty healthy-looking list.

**Rationale**: Meets FR-018/SC-004 and plain-language presentation while keeping
paths out of default row text. Computing collisions from full resolved sources
keeps labels stable across Load more pages.

**Alternatives considered**:

- Showing full paths in the repository column → rejected by ADR/spec.
- Disambiguating only loaded rows → labels could change as pages load.
- Backend-formatted display labels → couples localized UI copy/`machines.thisComputer`
  to Rust and makes tooltip/accessibility separation harder; backend supplies
  structured identity, frontend resolves presentation.

## R9 — Bilingual copy, formatting, and user content

**Decision**: Add all new UI keys to `src/lib/i18n/messages.en.ts` and
`messages.de.ts` (typed `MessageKey` parity test already enforces identical key
sets). Categories: entry-point labels and per-item accessible names, workspace
title/close, scope names and switcher labels, group filter/clear, column
headers, row merge/root marks and explanations, loading/loading-more/detail
loading, stale notice + Refresh, history-changed notice, empty states (no repos,
unborn, group empty, filter empty, no commits yet), unavailable/partial/timeout
notices with unavailable source names and next actions, copy-hash action and
success/failure status, merge/root explanations, and empty-subject placeholder.
Commit subject and author text are rendered raw and never passed through `t()`.
German is the primary voice; technical short hash is secondary/muted and
copyable; relative time uses locale-aware `Intl.RelativeTimeFormat` and exact
timestamp uses `Intl.DateTimeFormat` in the active `de`/`en` locale for
tooltip/accessibility.

**Rationale**: Satisfies FR-005/FR-016/SC-007 and ADR 261031-1; the existing
dictionary typing catches missing German keys at compile time.

**Alternatives considered**:

- Translating commit messages/authors → forbidden (user content).
- Hard-coded strings or English-only errors → violates Principle IV/SC-007.
- Custom date library/relative time backend → adds dependency or locale-
  independent server text; `Intl` already available in browser/webview.

## R10 — Accessibility, keyboard model, and narrow layout

**Decision**: The History workspace is a single accessible dialog/workspace
shell (reusing `TdModal size="full"` with its built-in close hidden and a
localized close control, or equivalent accessible shell) with a clear focus
order: scope selector → group filter chips (all scope) → entry list → detail
pane controls → close control. On narrow widths the workspace becomes a
list-first/detail-on-selection layout with a back control.

- Entry list uses table/grid semantics with accessible caption/column headers
  and selectable rows (`aria-selected`, roving `tabindex`, `role="row"`/grid
  pattern or listbox with full row labels). Up/Down move selection by one and
  update the detail pane; Home/End and Enter/Space are supported consistently;
  key handling does not hijack editable inputs.
- The detail pane is a labelled region announcing the selected entry (message,
  repo, timestamp, short hash) and mounts `ReviewContent` with its existing
  keyboard accessibility.
- Status announcements use polite live regions (`role="status"` /
  `aria-live="polite"`) for active scope/selection, loading, loading more,
  empty, stale, partial-unavailable, history-changed, and copy feedback.
- Visible focus uses design tokens and existing focus styles on every control;
  no focus outline removal.
- Escape closes the workspace (unless focus is in an editable input, matching
  spec) and restores focus to the captured opener element; closing clears the
  session and leaves underlying app state unchanged.
- Scope selector/filter chips have explicit accessible names and pressed state;
  copy-hash control has a localized accessible name; full path/machine is in
  accessible descriptions where required (FR-018).

**Rationale**: Meets FR-015/SC-008 and the existing viewer's accessibility bar
(WCAG 2.1 AA within the workspace), while keeping one continuous list/detail
workspace rather than stacked modals.

**Alternatives considered**:

- Mouse-only rows / no roving focus → fails FR-015/SC-008.
- Separate detail modal → focus/Escape conflict and ADR rejection.
- Hiding columns entirely on narrow screens without accessible labels → loses
  repository/time/selection information required by FR edge cases; instead
  collapse secondary columns while preserving accessible row text/tooltips.

## R11 — Frontend session/store architecture and test strategy

**Decision**: Add `src/stores/historyStore.ts`, a Pinia setup store holding all
session-only history state (open/closed, origin repo, scope, group filter ids,
catalog snapshot, sources statuses, entries, cursors, hasMore, loaded page
count, selected entry key, per-entry comparison/preview caches and selected
file, loading/request-id flags, stale/history-changed/copy/error notices). It
calls `backend.queryHistory` for lists and the existing
`backend.reviewProject`/`backend.reviewFile` for detail, using request-id guards
to ignore stale async responses. It never writes config/localStorage and resets
on close. `repoStore`/App event handling calls the history store's stale marker
when head hashes change; history store reads the current repository catalog and
groups from `repoStore` when opening/refreshing only.

Tests:

- Rust: `history.rs` unit tests for parsing/validation/order/merge/cursor;
  `GitRunner`/local fixtures for root/merge/unborn/shallow/empty subject/same
  timestamp; `service` tests for scope/group/filter/dedupe/partial failure/
  deadline via injectable limits; `parity_tests.rs` local-vs-remote history DTO
  equality and read-only before/after proof; saved-review explicit merge/root
  `commitHash` regression tests.
- Frontend Vitest: `history.test.ts` for time formatting, collision rules, empty
  states, short hash/copy; `history-store.test.ts` (mock `backend`) for
  open/entry scopes, scope/filter reload, selection/detail cache, load-more
  append/no duplicates, stale notice/no auto-insert, refresh selection/scroll/
  history-changed/unavailable, close/clear; component tests for list columns
  (repo column hidden in single scope, machine labels only remote), merge marks,
  detail content via shared `ReviewContent`, copy hash, keyboard Up/Down/Escape,
  focus return, ARIA/status regions, narrow layout; existing `review-viewer`
  and review-session tests stay green with only additive test cases; i18n parity
  test already guards DE/EN key equality.

**Rationale**: Separates history lifecycle from the existing modal review
session (FR-022), keeps presentation state out of Rust, and makes every
contract rule testable with mocks/fixtures. No localStorage means FR-023 holds
by construction.

**Alternatives considered**:

- Extending `repoStore` review slice → couples two sessions and increases
  regression risk in existing tests/behavior.
- Persisting history/scope/selection in config/localStorage → forbidden by
  FR-023.
- Fetching diffs in component directly → bypasses store request guards/caching
  and duplicates `ReviewViewer` behavior.
