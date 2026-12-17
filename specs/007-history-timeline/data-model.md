# Data Model: Commit History Timeline

Feature: `007-history-timeline` · Spec: [spec.md](spec.md) · ADR:
[ADR 261217-1](../../_ai/technical_decisions/ADR__261217-1__scoped-commit-history-reusing-review-viewer.md)

All history data is session-only. Nothing in this model is added to `config.json`,
`localStorage`, or any repository. JSON/TS names are camelCase; Rust DTOs use
`#[serde(rename_all = "camelCase")]`.

## E1 — HistoryScope

The user-visible scope of one History workspace. Exactly one scope is active.

| Field | Type | Rules |
|---|---|---|
| `kind` | `"repo" \| "group" \| "all"` | Required discriminated tag. |
| `repoKey` | `string` (repo scope only) | Parsed with `RepoKey::parse`; must be a valid local absolute path or `machine:/absolute/path`; invalid → command error `path-unsupported`. |
| `groupId` | `string` (group scope only) | Must exist in current `AppConfig.groups`; missing → command error `group-not-found`. |

**Scope filter** (only meaningful in `all` scope):
`groupFilterIds: string[]` — zero or more existing group ids. Unknown id →
command error `group-not-found`. Empty = full all-repositories timeline.
Membership is the union of the selected groups' current `repoPaths` intersected
with the current discovered-repository snapshot; overlapping groups dedupe by
repository key. Exclusions are out of scope (spec FR-007/assumption).

**Frontend session also keeps** `originRepoKey: string | null`: set when opened
from a repository row, preserved across scope changes while the workspace is
open, and offered in the scope switcher. `groupFilterIds` belongs to the session
and applies only while `scope.kind === "all"`; clearing restores the full
timeline.

## E2 — HistoryRepositoryRef (discovered catalog entry)

The frontend sends the current discovered keys snapshot with an initial/refresh
request. Display metadata is derived server-side from the validated key; the
frontend never sends display strings or paths inside the query payload beyond
the repository key.

| Field (request) | Type | Rules |
|---|---|---|
| `key` | `string` | Same validation as `RepoKey::parse`; duplicates deduped deterministically by key. |

Derived server-side per source:

| Field | Type | Derivation |
|---|---|---|
| `key` | `string` | Normalized `RepoKey::format()`. |
| `name` | `string` | Last non-empty path segment (repository name only, never full path). |
| `parentName` | `string \| null` | Last segment of the path's parent folder; `null` when none. |
| `path` | `string` | Absolute path on the owning machine (without `machine:` prefix); used only for tooltip/accessible description, never default row text. |
| `machine` | `string \| null` | Machine display name from `RepoKey`; `null` = this computer. |

`key` is the repository identity. Two same-named repositories in different
folders/machines remain distinct identities.

## E3 — HistorySource / HistorySourceStatus

One resolved repository in a query and its per-source availability for the
current page.

```json
{
  "source": {
    "key": "build-box:/srv/shops/shop-a",
    "name": "shop-a",
    "parentName": "shops",
    "path": "/srv/shops/shop-a",
    "machine": "build-box"
  },
  "state": "ok",
  "errorCode": null
}
```

| Field | Type | Rules |
|---|---|---|
| `source` | `HistorySource` | Identity/derived fields above. |
| `state` | `"ok" \| "empty" \| "unavailable"` | `ok` = query returned (or can return) commits; `empty` = unborn/no commits (skipped silently in multi-repo scopes); `unavailable` = source failed/vanished/timed out. |
| `errorCode` | `string \| null` | Present for `unavailable`: stable source code (`not-a-repository`, `machine-unreachable`, `machine-auth-required`, `machine-host-key-unknown`, `machine-timeout`, `machine-git-missing`, `machine-folder-unreadable`, `history-changed`, `history-timeout`); `null` otherwise. |

Initial/refresh responses include a status for every resolved source. Load-more
responses include statuses for the continuation sources queried on that call;
the frontend merges by key and preserves prior unavailable/empty statuses for
sources not returned.

## E4 — HistoryEntry (HistoryCommit + source attribution)

One commit row. Subject and author are user content and are never translated.

| Field | Type | Rules |
|---|---|---|
| `repoKey` | `string` | Owning repository key (joins to `HistorySource`). |
| `repoName` | `string` | Bare repository name convenience copy (same as source `name`). |
| `machine` | `string \| null` | Remote machine display name; `null` for local rows. |
| `hash` | `string` | Full commit hash (`%H`); hex 40/64; used for comparison request and selection identity with `repoKey`. |
| `shortHash` | `string` | Abbreviated hash (`%h` or deterministic prefix of full hash) shown muted/copyable. |
| `message` | `string` | Commit subject (`%s`); may be empty (possible via plumbing) → frontend renders localized empty-subject placeholder. Never translated. |
| `author` | `string` | Author name (`%an`); user content, never translated. |
| `timestamp` | `number` (integer, Unix seconds) | Commit time (`%ct`); drives ordering and relative/exact formatting. |
| `isMerge` | `boolean` | True when parent count > 1. |
| `isRoot` | `boolean` | True when parent count = 0. |

Validation/derivation rules:

- `hash` must be a full commit hash; source parser skips/ rejects malformed
  log records (never fabricates entries).
- `shortHash` falls back to `hash.slice(0, 7)` if Git's `%h` is unavailable, so
  the row never shows an empty technical label.
- Deterministic total order used by the service:
  `timestamp DESC`, then `hash ASC`, then `repoKey ASC`.
- Selection key on the frontend is `entryKey(repoKey, hash)` (e.g.
  `repoKey + "\0" + hash`), stable across pages/refreshes.

## E5 — HistoryCursor / HistorySourceCursor

Per-repository pagination progress returned by the service and echoed on
**Load more**.

```json
{
  "source": { "key": "/srv/shops/shop-a", "name": "shop-a", "parentName": "shops", "path": "/srv/shops/shop-a", "machine": null },
  "cursor": {
    "anchor": "4f2a…",
    "lastTimestamp": 1765900000,
    "lastHash": "9c1e…"
  }
}
```

| Field | Type | Rules |
|---|---|---|
| `source` | `HistorySource` | Frozen source descriptor from the page that produced the cursor. |
| `cursor.anchor` | `string` | Full commit hash of the source's checked-out `HEAD` when first queried for this open/refresh. Must be valid hex; pinned for all Load more pages. |
| `cursor.lastTimestamp` | `number \| null` | Last consumed commit timestamp for this source; `null` = no entry consumed yet. |
| `cursor.lastHash` | `string \| null` | Last consumed commit full hash; present iff `lastTimestamp` is present. |

Validation:

- `anchor` and `lastHash` are validated as hex hashes (7–64 hex chars; service
  emits full hashes); invalid or malformed pair → command error
  `history-cursor-invalid`.
- Exclusive boundary query: commits strictly after `(lastTimestamp DESC, lastHash ASC)`
  within the fixed `anchor`.
- A source with `state = empty` or `unavailable` has no cursor entry.
- A source whose anchor is no longer resolvable on Load more returns
  `unavailable` with `errorCode = "history-changed"` and is dropped from the
  next continuation cursor list.

## E6 — HistoryRequest / HistoryContinuation

Initial, refresh, and Load more share one request shape.

```json
{
  "scope": { "kind": "all" },
  "groupFilterIds": ["grp-1", "grp-2"],
  "repositories": ["/srv/a", "/srv/a", "build-box:/srv/b"],
  "continuation": null,
  "pageSize": 50
}
```

| Field | Type | Rules |
|---|---|---|
| `scope` | `HistoryScope` | Required; used for initial/refresh. Ignored when `continuation` is non-null (frontend still sends its current scope value). |
| `groupFilterIds` | `string[]` | Default `[]`; only used for `all` scope on initial/refresh. |
| `repositories` | `string[]` | Current discovered repository keys; default `[]`; validated/deduped; used to resolve `all` and source metadata. |
| `continuation` | `HistoryContinuation \| null` | `null`/absent = initial or refresh (fresh anchors); non-null = Load more over the frozen continuation sources. |
| `pageSize` | `number \| null` | Optional; default `50`, clamped/validated to `1..=200`. Frontend sends the default. |

```json
{
  "sources": [
    {
      "source": { "key": "/srv/a", "name": "a", "parentName": "srv", "path": "/srv/a", "machine": null },
      "cursor": { "anchor": "4f2a…", "lastTimestamp": 1765900000, "lastHash": "9c1e…" }
    }
  ]
}
```

Load more sends `continuation.sources` equal to the previous page's `cursors`
array. A source whose query errored on a load-more page is reported unavailable
in that response and omitted from the returned `cursors`; prior notices remain
in the frontend source map.

## E7 — HistoryPage (response)

```json
{
  "entries": [ /* HistoryEntry[] newest first */ ],
  "hasMore": true,
  "cursors": [ /* HistorySourceCursor[] for sources with an anchor */ ],
  "sources": [ /* HistorySourceStatus[] for sources resolved/queried this call */ ]
}
```

Rules:

- `entries` are globally sorted newest first and truncated to at most the
  effective `pageSize`; entries are deduped by `(repoKey, hash)`.
- `hasMore` is true iff the merged fetched chunk (each source fetched up to
  `pageSize + 1`) contains more than `pageSize` entries. It is accurate because
  any source with more remaining returns at least `pageSize + 1` entries; a
  source with no more returns all its remaining entries, so a merge total
  `<= pageSize` means nothing remains.
- `cursors` contains one entry per source with an anchor (ok source), including
  sources that contributed zero consumed entries on this page (their boundary
  remains absent/unchanged).
- `sources` contains all statuses on initial/refresh; on continuation it
  contains the queried sources' updated statuses. A source failure never fails
  the page.
- Scope resolution with zero sources returns empty `entries`, `hasMore: false`,
  empty `cursors`, empty `sources`; the frontend derives the specific empty
  state from scope/filter/group/catalog context.

## E8 — HistorySession (frontend, session-only)

Held by `useHistoryStore` (Pinia). Never persisted; reset on close.

| Field | Type | Rules |
|---|---|---|
| `open` | `boolean` | Workspace visible; closing resets all fields below (except history is never persisted). |
| `originRepoKey` | `string \| null` | Opener repository when opened from a row; enables repo option in scope switcher. |
| `scope` | `HistoryScope` | Active scope. |
| `groupFilterIds` | `string[]` | All-scope filter selection (multi-select chips). |
| `catalogKeys` | `string[]` | Snapshot of repo keys captured at open/refresh for initial query; Load more uses continuation cursors. |
| `sources` | `Map<string, HistorySourceStatus>` | Merged source statuses keyed by repo key. |
| `entries` | `HistoryEntry[]` | Loaded flat timeline, newest first. |
| `cursors` | `HistorySourceCursor[]` | Latest continuation cursors from backend. |
| `hasMore` | `boolean` | Controls Load more button. |
| `loadedPages` | `number` | Pages loaded for refresh window restoration. |
| `selectedEntryKey` | `string \| null` | Entry selection key; selection follows keyboard/click. |
| `selectedFileByEntry` | `Map<string, string \| null>` | Selected file path per entry key. |
| `comparisons` | `Map<string, ProjectComparison \| null>` | Cached detail comparison per entry key (independent of existing review modal cache). |
| `previews` | `Map<string, FilePreview \| null>` | Cached file preview keyed by entry key + file path. |
| `displayMode` | `DisplayMode` | Side-by-side default; unified/raw via shared `ReviewContent`. |
| `loadingList` | `boolean` | Initial/scope/filter/refresh loading. |
| `loadingMore` | `boolean` | Load more in flight. |
| `loadingDetail` | `boolean` | Comparison request in flight for selected entry. |
| `loadingFile` | `boolean` | File preview request in flight. |
| `stale` | `boolean` | New saves arrived while open; shows quiet Refresh notice. |
| `historyChanged` | `boolean` | Refresh detected removed commits/rewrite notice. |
| `listError` | `string \| null` | Command-level error code/message for list load/refresh. |
| `copyFeedback` | `string \| null` | Last copied hash key for transient feedback; localized live status. |
| `requestIds` | internal counters | Discard out-of-order async list/detail responses. |

Derived values:

- `selectedEntry` (entry by key), `selectedSource` (source by repo key),
  `unavailableSources` (sources with `state = unavailable`), `visibleSourceCount`,
  `displayNameByKey` (collision-aware labels), `emptyState` (helper-derived),
  `selectedComparison`/`selectedPreview`.

## E9 — HistoryDisplaySource (presentation derivation)

Pure helper output in `src/lib/history.ts`, computed over all `sources` in the
current scope/filter:

| Field | Type | Rules |
|---|---|---|
| `key` | `string` | Repository key. |
| `label` | `string` | Bare `name` when unique; colliding names get parent-folder qualifier or machine label per FR-018, never full path. |
| `tooltip` | `string` | Full path and machine description for title/accessible description only. |
| `showMachine` | `boolean` | True for remote sources; machine label shown in row; local rows have no machine label. |
| `collides` | `boolean` | True when name occurs more than once in the visible source set. |

## E10 — HistoryComparisonContext (reuses existing ProjectComparison/FilePreview)

No new backend comparison DTO is introduced. For the selected entry, the
frontend uses the existing `ReviewProjectRequest` /
`ReviewFileRequest` (`mode: "save"`, `commitHash: entry.hash`, repository key as
`path`) and the existing `ProjectComparison`/`FilePreview` shapes from
`src/types/domain.ts` / `src-tauri/src/review.rs`.

Context carried by the history detail header:

| Field | Source | Rules |
|---|---|---|
| `entry` | `HistoryEntry` | Selected commit; provides message/author/time/hash/isMerge/isRoot and repo/machine. |
| `comparison` | `ProjectComparison \| null` | Existing saved-state comparison; unavailable (`save-not-found`, machine codes) shown via existing unavailable notice. |
| `preview` | `FilePreview \| null` | Existing bounded preview for selected file. |
| `mergeExplanation` | derived from `entry.isMerge` | Localized plain-language note that the merge is compared with the previous state of the branch (first parent). |
| `rootExplanation` | derived from `entry.isRoot` | Localized note that this is the first save and all its files appear as new. |

## State transitions (frontend session)

```text
closed
  │ openScope(scope, origin?, filter?)
  ▼
loadingList ──error──► listError (notice + retry/close)
  │ ok (entries/sources/hasMore)
  ▼
loaded(entries) ◄──── selection change ──► loadingDetail ──► detail ready / unavailable
  │  ├─ loadMore() ──► loadingMore ──► loaded (append, same selection, no duplicates)
  │  ├─ scope/filter change ──► loadingList (reset cursors/entries; preserve selection if present else first/empty)
  │  ├─ head changed for source ──► stale (entries unchanged; quiet Refresh notice)
  │  └─ Escape/close ──► closed (clear session, restore opener focus)
  │
  └─ refresh() ──► loadingList (fresh anchors, reload loaded window) ──► loaded
       ├─ selection still exists: keep selected key + restore scroll
       ├─ selection removed: show historyChanged notice, select nearest/empty
       └─ sources changed: merge unavailable/partial notice

empty (unborn/no commits in available sources)
  └─ refresh() / head changed stale notice ──► loadingList ──► loaded/empty
```

Validation/edge mapping:

| Spec edge | Model behavior |
|---|---|
| Unborn repository | Source `state = empty`, no entries, no cursor; empty state names next action (never error). |
| Detached HEAD/worktree | Source anchors on `HEAD`; reachable commits only. |
| Shallow/partial fetch | Only available commits from Git; empty `hasMore` at end (no fabricated rows). |
| Root commit | Entry `isRoot = true`; existing review with `commitHash` compares against empty tree; detail shows root explanation. |
| Merge commit | Entry `isMerge = true`; existing review resolves first parent; list marks merge; detail explanation shown. |
| Rename/delete/binary/image/whitespace/oversized/corrupt | Existing `ReviewContent`/review backend notices and bounds; no change. |
| Vanished/resolvable lost commit | Review comparison returns unavailable (`save-not-found`), detail shows existing unavailable notice, list stays usable; load-more anchor loss yields `history-changed`. |
| Duplicate names / same generic name on two machines | E9 collision rules; parent then machine disambiguation; full path only tooltip/accessible description. |
| Unreachable/slow/login machine | Fan-out returns status `unavailable` with code within deadline; partial notice names sources; available entries render. |
| Repository disappears while open | Rows remain until refresh; refresh marks source unavailable and shows notice; others survive. |
| New commit while reading | `stale = true`, rows unchanged; explicit refresh reconciles; load-more anchored to old HEAD never inserts it. |
| History rewritten | Refresh fresh anchors; removed entries disappear with `historyChanged` notice; selection nearest/empty. |
| Overlapping group filters | Union by repository key in `all`, deduped. |
| Empty subject | `message = ""`; frontend localized empty-subject placeholder. |
| Clock skew / same timestamp | Ordering uses commit timestamp + hash + repoKey; per-source keyset boundary includes hash so pages are stable. |
| Narrow window/long text | Secondary columns collapse; repo name/time/selection remain; full text hover/focus; detail-on-selection layout. |
| Very large history | First page bounded 50; older via Load more; no hard depth cap. |
