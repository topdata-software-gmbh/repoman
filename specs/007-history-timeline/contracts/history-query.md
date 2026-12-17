# Contract: History Query (Service, Transports, Sources)

This contract defines the read-only history timeline query shared by desktop
(Tauri) and web (axum) and the local/remote source protocol behind it. DTO
shapes are in [../data-model.md](../data-model.md); this file is normative for
behavior.

## C1. Transport mapping

| Transport | Surface | Shape |
|---|---|---|
| Desktop (Tauri) | `query_history` in `commands/git_commands.rs` | Thin `#[tauri::command]` taking `HistoryRequest`, delegating to `service::query_history` |
| Web (axum) | `POST /api/repositories/history` in `web.rs` | Thin JSON handler behind existing `require_token` middleware, same service call |
| Frontend | `backend.queryHistory(request)` in `src/lib/backend.ts` | Chooses Tauri `invoke('query_history', …)` or HTTP POST; no component uses `invoke`/`fetch` directly |
| Existing review reuse | `review_project` / `POST /api/repositories/review`; `review_file` / `POST /api/repositories/review-file` | Unchanged commands; history calls them with `mode: "save"` + `commitHash` |

The service returns `Result<HistoryPage, String>` / HTTP `200` with
`HistoryPage` or `400` with a stable command error string. Per-source failures
are **not** command errors; they appear as `unavailable` entries in
`HistoryPage.sources` and still return `200`.

Command-level errors:

| Code | Cause |
|---|---|
| `path-unsupported` | Invalid repository key anywhere in `scope`, `repositories`, or continuation sources (empty/relative/newline/NUL/missing machine or path). |
| `group-not-found` | `scope.kind = "group"` id missing, or a `groupFilterIds` id missing from current config. |
| `history-cursor-invalid` | Malformed continuation cursor: invalid hex hash, non-positive/malformed timestamp, or `lastTimestamp`/`lastHash` not supplied together. |

## C2. Request

```json
{
  "scope": { "kind": "repo", "repoKey": "/srv/shops/shop-a" },
  "groupFilterIds": [],
  "repositories": ["/srv/shops/shop-a", "build-box:/srv/shops/shop-b"],
  "continuation": null,
  "pageSize": 50
}
```

- `scope` is required. `kind` is `repo`, `group`, or `all`; the corresponding
  id field (`repoKey`/`groupId`) is required only for that kind. Initial and
  refresh requests set `continuation: null` (or omit it).
- `groupFilterIds` defaults to `[]`, applies only when `scope.kind = "all"`.
- `repositories` is the snapshot of currently discovered repository keys
  (local discovered + cached remote rows) used to resolve `all` and derive
  source descriptors. Each key is validated with `RepoKey::parse`; duplicates
  are deduped by key. Invalid key → `path-unsupported`.
- `pageSize` defaults to **50** when omitted/null and is clamped/validated to
  `1..=200`. The frontend sends the default (`50`).
- **Load more** sends `continuation` non-null and uses the frozen source
  descriptors/cursors; `scope`/`groupFilterIds`/`repositories` are ignored for
  resolution so membership cannot shift mid-read:

```json
{
  "scope": { "kind": "all" },
  "groupFilterIds": [],
  "repositories": [],
  "continuation": {
    "sources": [
      {
        "source": { "key": "/srv/a", "name": "a", "parentName": "srv", "path": "/srv/a", "machine": null },
        "cursor": { "anchor": "4f2a…", "lastTimestamp": null, "lastHash": null }
      }
    ]
  },
  "pageSize": 50
}
```

- **Refresh** sends `continuation: null` with the current scope/filter and
  current discovered snapshot; the service resolves membership again and
  sources capture fresh `HEAD` anchors.

## C3. Scope resolution rules

All resolution happens in the Rust service from the current config snapshot +
request data; transports and components never duplicate it.

1. **repo**: source set = exactly the validated `repoKey` (one source descriptor
   derived from the key).
2. **group**: look up group by `groupId`; missing → `group-not-found`. Source
   set = current `group.repoPaths`, deduped by key and sorted by key. Empty
   `repoPaths` → source set empty (frontend shows group-empty state). A member
   whose key is not in the `repositories` snapshot remains a source and will be
   reported `unavailable` (or `ok` if the path still resolves) — never silently
   dropped.
3. **all**: source set = deduped, key-sorted `repositories` snapshot. If
   `groupFilterIds` is non-empty:
   - verify every id exists in current config groups (missing →
     `group-not-found`);
   - build the union of those groups' current `repoPaths`;
   - keep only snapshot keys present in that union (overlaps dedupe by key).
   - zero matches → empty source set (frontend derives filter/group-empty copy
     from scope/filter/context).

Sources are always ordered by repository key for deterministic fan-out/merge
tie-breaking. Source descriptor derivation: `name` = last non-empty path
segment; `parentName` = last non-empty parent segment or `null`; `path` =
absolute path on owning machine; `machine` = machine name from key or `null`
for local.

## C4. Source seam and remote script

`RepositorySource` gains:

```rust
async fn history_page(
    &self,
    key: &RepoKey,
    cursor: Option<&HistoryCursor>,
    limit: usize,
) -> Result<HistorySourceChunk, SourceError>;
```

- Local (`LocalSource`) uses new read-only `GitRunner` helper(s) invoking the
  system `git` binary (`git log`/`rev-parse` reads only; `GIT_OPTIONAL_LOCKS=0`
  preserved; never writes the index/refs/working tree). Remote (`RemoteSource`)
  runs one static POSIX script from `machines/scripts.rs` over the existing
  multiplexed SSH transport and parses framed sections with the shared parser.
- Input to the remote script over stdin (one item per line, never interpolated
  into shell code): `<repo path>\n<anchor or ->\n<lastTimestamp or ->\n<lastHash or ->\n<limit>\n`.
  `limit` is the service-clamped integer `pageSize + 1`.
- Framed sections: `@@meta`, optional `@@state` (`unborn`), `@@error`
  (stable code), `@@anchor` (full HEAD hash), `@@commits` (same delimited log
  format parsed by `history.rs`), `@@done`.
- `HistorySourceChunk` includes the resolved `anchor` (if any), and commit
  records: full hash, short hash, subject, author, committer Unix timestamp,
  parent count (`isMerge`/`isRoot`). The service adds source attribution fields
  when constructing `HistoryEntry`.
- Unborn branch (`HEAD` absent) → `Ok` with no anchor and no commits (source
  status `empty`), never an error.
- Missing/unreadable folder or not a repository → `SourceError` with
  `not-a-repository` / `machine-folder-unreadable`; transport failures carry
  existing machine codes; missing/unresolvable explicit anchor → `history-changed`.
- Shared parser rules: subject/author are raw UTF-8 text (may contain spaces,
  tabs, non-ASCII, empty subject); missing/malformed records are rejected or
  skipped, never fabricated; `isMerge = parentCount > 1`, `isRoot = parentCount == 0`.

## C5. Ordering, paging, and cursor advancement

Total order for the flat timeline:

```text
timestamp DESC, hash ASC, repoKey ASC
```

Per-source query respects `(timestamp DESC, hash ASC)` within the fixed anchor:

1. **Initial/refresh**: source resolves checked-out `HEAD` (detached HEAD or
   worktree uses `HEAD`) as `anchor`, returns up to `limit = pageSize + 1`
   reachable commits newest-first. Shallow repositories yield only available
   commits.
2. **Continuation**: source uses the supplied `anchor` (never the current
   `HEAD`) and returns up to `pageSize + 1` commits strictly after the
   exclusive boundary `(lastTimestamp DESC, lastHash ASC)`. If `lastTimestamp`
   is null, starts at the anchor's first commit. If the anchor no longer
   resolves, return `history-changed`.
3. Service runs all source queries with `limit = pageSize + 1`, merges and
   sorts results by the total order, dedupes `(repoKey, hash)`, takes the first
   `pageSize` as `entries`, and sets
   `hasMore = merged.len() > pageSize`.
4. Cursor advancement: for each source that contributed at least one consumed
   entry, `cursor = { anchor, lastTimestamp, lastHash }` from the last consumed
   entry of that source (source's own `(timestamp, hash)` boundary). A source
   with zero consumed entries keeps its previous cursor (initial: same anchor,
   boundary fields null). Sources with `empty`/`unavailable` produce no cursor.
5. `cursors` returned = one `HistorySourceCursor` per source with an anchor.
6. Load-more response `sources` contains updated statuses for the continuation
   sources queried; `entries` are only the new page. The frontend appends and
   defensively ignores duplicate `(repoKey, hash)` keys.

Guarantees:

- New commits arriving after the initial/open query do not enter Load more pages
  (anchor pin) and do not shift cursor boundaries.
- Uneven histories keep independent progress; sources with zero consumed
  entries are re-queried from their unchanged boundary without loss.
- Keyset boundary uses timestamp + hash so same-second commits cannot be
  skipped/duplicated; boundary across repositories is also deterministic by key.
- No hard depth cap: `hasMore` remains truthful until every source exhausts its
  reachable history.

## C6. Bounded fan-out, timeouts, partial failures

- `HISTORY_PAGE_SIZE = 50`, `HISTORY_MAX_PAGE_SIZE = 200`.
- Concurrency bounded by a semaphore (`HISTORY_CONCURRENCY = 8`, and remote
  per-machine work no greater than the existing per-machine concurrency of 4).
- Per-source timeout `HISTORY_SOURCE_TIMEOUT = 4 s`; overall page collection
  deadline `HISTORY_COLLECT_DEADLINE = 4.5 s` (below SC-001's 5 s target).
  Pending tasks at the deadline are cancelled/aborted; their source status
  becomes `unavailable` with `errorCode = "history-timeout"`. No lock is held
  across `.await`.
- A failing/unreachable/slow source contributes no entries and a single
  `HistorySourceStatus { state: "unavailable", errorCode }`; all other sources'
  entries and `hasMore` still return. Empty/unborn sources are `empty` and do
  not create an error notice in multi-repo scopes.
- Cancellation must not leave child processes running (remote transport already
  uses `kill_on_drop` on the SSH process).
- Query must not write or mutate config, transport machine state, watcher
  paths, or repository state.

## C7. Comparison handoff contract

The history query returns only list metadata. Selecting an entry calls the
existing read-only review commands unchanged:

- `review_project({ path: repoKey, mode: "save", commitHash: fullHash })`
- `review_file({ path: repoKey, mode: "save", commitHash: fullHash, filePath, oldPath })`

First parent is the comparison base for merge commits; a root commit compares
against the empty tree; a vanished commit returns the existing `unavailable`
comparison/error notice (`save-not-found`, or machine code for remote) without
failing the list. No new diff DTO, bounds, preview format, or write path is
added.

## C8. Read-only and privacy invariants

- No history request, source query, cursor, or comparison writes to a
  repository, index, ref, reflog, remote, config, or persisted metadata
  (verified by before/after `git status`, `git rev-parse HEAD`, and `.git`
  mtime checks in parity tests).
- No credentials are stored or passed; remote authentication stays the user's
  existing SSH access.
- Remote user data (path, anchor, cursor, limit) is sent over stdin into a
  constant script; never interpolated into shell source.
- Request payload and page sizes are bounded; no unbounded recursion/walk over
  repository history beyond explicit Load more pages.

## C9. Test obligations

- Unit: DTO serde round-trips/validation, log parser (unicode, empty subject,
  no-parent root, two-parent merge), scope resolution (repo/group/all, filter
  union/dedupe, empty group, missing group, missing snapshot member), ordering/
  merge/cursor advancement/hasMore, malformed cursor rejection, limit clamping.
- Local Git fixtures: unborn, root, merge, detached HEAD, shallow, same-second
  tie commits, multi-page walk with sparse repos and new commits between pages;
  assert zero duplicates/skips.
- Service: partial failure isolation, timeout/deadline behavior via injectable
  limits/synthetic slow source, no config/repo writes.
- Remote parity: run `history_script` through `LocalShTransport` on the same
  fixtures and compare source chunks/entries/statuses with local; assert
  read-only before/after invariants; script tests assert `meta`/`done` framing
  and no user-path interpolation.
- Review reuse: explicit `commitHash` tests for merge commit base = first parent
  and root commit base = empty tree; unavailable commit state.
