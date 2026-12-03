# Contract: Machine repositories — discovery, listing, refresh, visibility

All repository requests in the app now carry a **repository key** (`RepoKey`):
a bare absolute path for a local repository, or `machine-name:absolute-path` for
a remote one (R2). The service resolves the key to a `RepositorySource`; no
transport or component ever parses the key itself.

## C1. `discover_machine_repositories`

Triggers a user-initiated search on one machine, using the scan paths saved for
it (FR-003/FR-004). Same progress feedback as a local search.

| Transport | Surface |
|---|---|
| Desktop | `invoke("discover_machine_repositories", { machineId, maxDepth })` |
| Web | `POST /api/machines/{id}/discover` with `{ "maxDepth": 4 }` |

Request: `{ machineId, maxDepth }`. Response: `Vec<Repository>` (C3).

- Roots are the `scanPaths` with that `machineId` and `enabled = true`. No enabled
  path → `machine-has-no-scan-paths` with the next action (add a folder for this
  machine).
- Discovery streams the existing `ScanProgressEvent` with `machine` set to the
  machine name; `phase: found` fires as paths arrive, `inspected` as each
  repository is classified, `done` carries the count or the error.
- Found repositories are merged into the machine's cache and persisted in the
  same atomic config save. Discovery is the **only** operation that walks the
  machine's filesystem.
- Adding a remote scan path does **not** validate the folder on the local disk
  (today's local `is_dir` check is skipped for a machine-owned path); discovery
  reports an unreadable root as a machine problem with the next action instead.
- A failure marks the machine `outOfDate` with the reason and returns the code;
  nothing is deleted from the cache.
- Local discovery (`discover_repositories`) keeps its current shape.

## C2. `list_repositories`

Returns the remembered remote repositories for every machine, without touching
the network (FR-004). Local repositories come from the existing local scan.

| Transport | Surface |
|---|---|
| Desktop | `invoke("list_repositories")` |
| Web | `GET /api/repositories` |

Response: `Vec<Repository>`. Rows carry the persisted cache; live statuses arrive
through `repos-refreshed` immediately after the first check. Startup must render
from this list plus the local cache within 3 s (SC-007), never waiting on an
unreachable machine.

## C3. Repository DTO (all sources)

```json
{
  "id": "uuid-v5-of-key",
  "name": "shop-a",
  "path": "build-box:/srv/shops/shop-a",
  "isAccessible": true,
  "state": { "currentBranch": "main", "isClean": false, "modifiedFiles": 2, "…": "…" },
  "groupIds": ["grp-1"],
  "kind": "plugin",
  "machine": "build-box",
  "machineId": "…",
  "stateToken": "3f2a…"
}
```

- `path` is the key; local repositories keep their absolute path, so existing
  caches, groups, and tests are unchanged (SC-008).
- `machine` / `machineId` are `null` for local repositories; every row displays
  its machine ("This computer" for local, FR-005).
- `stateToken` is the guard token (see `remote-review-and-actions.md` C3); empty
  only before the first successful check.
- `isAccessible = false` means the repository is gone/unreadable on its machine
  and the row names the next action. A machine-level outage keeps the last
  known row and shows the machine state, not `isAccessible = false`
  (US3-AC1/AC4).

## C4. `refresh_repository`

Request: `{ path: RepoKey, groupIds }` (unchanged shape, key-aware).

- Local: existing behavior.
- Remote: one framed `refresh` operation on the owning machine (R5); reuses the
  local parser so the resulting `Repository` is field-for-field identical.
- Unreachable machine → returns the repository with the last known state and
  `isAccessible` unchanged, never a hanging request; the machine's state event
  carries the reason (FR-018).
- The returned `stateToken` is what the UI echoes into a guarded action.
- `list_repo_changes` and `list_group_branches` are key-aware in the same way;
  a remote request uses one framed operation per repository, and a group branch
  list merges all sources' answers exactly as the local implementation does.

## C5. `refresh_all_repositories` (FR-020)

Request: none. Response:

```json
{ "checkedAt": 1730000000000, "machines": [ { "machineId": null, "name": null, "state": "upToDate", "repoCount": 12 } ] }
```

- Checks every machine once (bounded by the per-machine timeout) plus the local
  rows; the UI shows the same progress feedback as today's refresh button.
- Results also stream as `repos-refreshed` deltas, so a slow machine does not
  delay the usable rows.
- A failed machine is reported in the summary and does not fail the request.

## C6. `set_visibility` (FR-007/FR-009/FR-015)

Request:

```json
{ "clientId": "per-tab-uuid", "appVisible": true, "visibleRepoKeys": ["/srv/a", "build-box:/srv/b"], "openRepoKey": "build-box:/srv/b" }
```

| Transport | Surface |
|---|---|
| Desktop | `invoke("set_visibility", { clientId, appVisible, visibleRepoKeys, openRepoKey })` |
| Web | `POST /api/visibility` |

- Called on `visibilitychange`, on scroll-end/IntersectionObserver changes, and
  as a 10 s lease renewal while visible. The backend treats a client as visible
  until its lease is 30 s old, so a closed tab stops polling.
- `appVisible = false` pauses all cadence for that client; when the last visible
  lease disappears the monitor pauses. On the first visible lease the monitor
  checks every machine immediately (FR-015).
- `visibleRepoKeys` is validated against known keys and capped at 1,000; unknown
  keys are ignored. This set earns the 2 s priority lane; everything else uses
  the adaptive sweep (R3). `openRepoKey` is the one key whose bounded diff digest
  is computed and returned as `contentToken`; it must be a member of the visible
  set or is ignored.
- No error is returned for an unknown client or key; visibility is advisory
  tuning, not state.

## C7. Sorting, filtering, merging

- Sort order keeps the existing key order, which groups remote rows by machine
  name; the combined view offers an explicit **by machine** (default) or **by
  name** sort (US1-AC3). Equal project names from different machines stay
  distinct via the machine label.
- The combined view merges local discovery results and `list_repositories()`
  by key. A key whose `machineId` is no longer configured is dropped.
- The frontend never merges a local row and a remote row that point at the same
  working copy (spec edge case).
