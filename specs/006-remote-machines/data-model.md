# Phase 1 Data Model: Repositories on Remote Machines

Two storage planes:

- **Persisted** in `config.json` (atomic temp-file rename, unchanged writer):
  machines, their cached repository lists and last known state, machine-owned
  scan paths, and group memberships (which now may contain remote keys).
- **Session-only** in Rust and Pinia: live connection handles, cadence
  measurements, visibility leases, the on-screen key set, status tokens, and
  per-row live updates. Nothing secret and nothing high-churn is written to disk.

All backend DTOs serialize `camelCase`; the frontend mirrors them in
`src/types/domain.ts`.

## E1. Machine (persisted in `AppConfig.machines[]`)

| Field | Type | Rule |
|---|---|---|
| `id` | string (UUID v4) | stable; created on add; never reused |
| `name` | string | trimmed, 1–64 chars, no `:`, not starting with `/`; unique after case/punctuation folding (FR-002); shown in the machine column and used in the key |
| `target` | string | the destination as the user already types it: `~/.ssh/config` alias, `user@host[:port]`, or an `ssh://` URL; validated non-empty; no newline/NUL |
| `connectCommand` | string \| null | optional argv-style command, e.g. `ssh -J bastion {target}`; `{target}` and `{socket}` are substituted; parsed locally into argv, never passed to a shell |
| `repositories` | `CachedRepository[]` | last discovered list (E2); survives restart (FR-004); rewritten on rename |
| `lastState` | `'upToDate' \| 'outOfDate' \| 'needsLogin'` | persisted last observed state (E3); default `outOfDate` |
| `lastCheckedAt` | number \| null | epoch ms of the last completed check; `null` = never; persisted at most every 5 min, live value via event |
| `lastOkAt` | number \| null | epoch ms of the last successful check; drives "last seen" copy; persisted on change |
| `lastReason` | `MachineReason` \| null | why the last check failed; `null` when `upToDate`; persisted on transition |
| `createdAt` | number | epoch ms; ordering only |

**Validation**

- `name`: `trim()`, non-empty, ≤64 chars, no `:`, no control characters, and
  must not start with `/` (otherwise a key would be indistinguishable from a
  local path).
  Uniqueness compares `fold(name)` = lowercase, then keep only alphanumerics
  (so `Build Box`, `build-box`, and `build_box` collide). A conflict returns
  `machine-name-conflict` naming the existing machine.
- `target`: non-empty, no `\n`/`\r`/NUL, must not start with `-` (so it cannot
  be parsed as an `ssh` option), length ≤ 512. It is passed as one `ssh`
  argument after `--`, so spaces are allowed and never re-parsed by a shell.
- `connectCommand`: split by whitespace with a small in-repo splitter that
  honours single/double quotes; empty → use the built-in `ssh` command.
- **Never** stores a password, key, token, or passphrase (FR-017).

## E2. CachedRepository (persisted inside a machine)

| Field | Type | Rule |
|---|---|---|
| `path` | string | absolute path **on the machine** (not the key) |
| `name` | string | last path segment at discovery time |
| `kind` | `'theme' \| 'plugin' \| 'other'` | same detection as local |
| `discoveredAt` | number | epoch ms |

The runtime `Repository` key is `"{machine.name}:{path}"` (E4). A rename
regenerates cached keys and group memberships; a cached list is never re-walked
at startup (FR-004).

## E3. MachineState (runtime + persisted summary)

| Field | Type | Rule |
|---|---|---|
| `state` | `'upToDate' \| 'outOfDate' \| 'needsLogin'` | exactly the three states FR-013 names |
| `reason` | `MachineReason` \| null | `null` iff `upToDate` |
| `lastCheckedAt` | number \| null | set on every completed check, success or failure |
| `lastOkAt` | number \| null | unchanged by a failure; the row shows "last checked {time}" |
| `nextRetryAt` | number \| null | runtime only; 2 min → 5 min → 10 min ladder (ADR) |
| `checksSlowed` | boolean | runtime only; true when the adaptive interval is above 45 s, i.e. the machine is large enough that checks are slower (FR-016 "says so") |
| `detail` | string \| null | short technical detail for the log only; never shown verbatim |

`MachineReason` (stable codes mapped to DE+EN copy):
`unreachable | timeout | authRequired | hostKeyUnknown | gitMissing |
folderUnreadable | neverChecked`.

**State transitions**

```text
neverChecked ──first check ok──▶ upToDate
neverChecked ──first check fails──▶ outOfDate{reason}
upToDate ──check fails──▶ outOfDate{reason}  (lastOkAt kept)
upToDate|outOfDate ──auth/host-key failure──▶ needsLogin{reason}
needsLogin ──check ok──▶ upToDate
outOfDate{unreachable|timeout} ──check ok──▶ upToDate
any ──explicit refresh──▶ checking (in-memory only) ──▶ result
```

- Adding a machine whose first check fails is a **successful add** (FR-001): the
  record is saved as `outOfDate{reason}` with the next action.
- `needsLogin` and `hostKeyUnknown` never prompt in-app; the message names
  `ssh <target>` as the one-time action (FR-014).
- A machine-level failure never marks repositories inaccessible; their last
  known row state is kept and labelled out of date (US3-AC1/AC4).

## E4. Repository (runtime, extended)

Existing fields (`id`, `name`, `path`, `isAccessible`, `state`, `groupIds`,
`kind`) keep their meaning with one deliberate change: **`path` is the
repository key**.

| Field | Type | Rule |
|---|---|---|
| `path` | string | key: bare absolute path locally, `machine:absolute path` remotely (R2) |
| `machine` | string \| null | machine display name; `null` = local (FR-005: local is labelled "This computer", never merged) |
| `machineId` | string \| null | stable id for filtering/renaming without re-resolving the name |
| `stateToken` | string | last guard token (R6): HEAD + branch + index + status; empty before the first check; never written to `config.json` (the frontend row cache is derived and replaced on start) |
| `isAccessible` | boolean | last known existence of the repository on its machine; a machine outage does **not** clear it |

Dataset rule: the same physical repository reachable locally and remotely is
two rows with two keys, never merged (spec edge case); sorting keeps the
existing key order (which groups remote rows by machine name), and the machine
label keeps equal project names distinct.

## E5. ScanPath (persisted, extended)

Add `machineId: string | null` (`#[serde(default)]`, `null` = local). `path` is
interpreted on the chosen machine. Existing local scan paths are untouched
(SC-008). Removing a machine deletes the scan paths whose `machineId` matches
and reports how many were removed (E9).

## E6. RepoGroup (persisted, unchanged shape)

`repoPaths: string[]` now accepts remote keys. No schema change. Group actions
resolve each key to its machine (E7). Removal of a machine drops its keys and
reports the affected groups; renaming rewrites the `old:` prefix in the same
atomic save.

## E7. ActionGuard (request value, runtime)

| Field | Type | Rule |
|---|---|---|
| `repoKey` | string | one per member of the action |
| `stateToken` | string | the token the user saw, echoed from `Repository.stateToken` |

**Rules**

- The backend re-reads every member's token before executing. Any mismatch →
  the whole request is refused (`action-refused-stale`), the names of the
  changed repositories are returned, nothing is applied (all-or-nothing
  clarification).
- A group action across machines validates **all** machines first, then runs the
  action per machine; a connection failure during validation refuses the group.
- Duplicate keys in a request are rejected; unknown keys are rejected.
- `OperationResult` gains `outcome: 'success' | 'failed' | 'unknown'` and
  `errorCode: string | null`, both always present in new payloads, so a dropped
  connection maps to `unknown`, never to success (FR-012).
- Group actions return `{ results: OperationResult[], refused: { repoPath,
  reason }[] }`; `results` is empty when `refused` is non-empty (all-or-nothing).

## E8. Live update events (typed bus → transports)

**`ReposRefreshedEvent`** (`AppEvent::ReposRefreshed` → Tauri `repos:refreshed`,
SSE `repos-refreshed`):

| Field | Type | Rule |
|---|---|---|
| `machineId` | string \| null | `null` = local rows |
| `machineName` | string \| null | display convenience |
| `at` | number | epoch ms |
| `updates` | `RepoStatusUpdate[]` | **changed rows only**; empty = heartbeat/no change |

`RepoStatusUpdate`: `{ key, isAccessible, state: GitRepoState, stateToken,
contentToken? }`. The frontend loads the full list once (`list_repositories` for
remote, `discover`/cache for local), then applies deltas. `contentToken` is
present only for the repository whose comparison is open (R6) and is what the
viewer uses to decide whether to re-fetch; a changed content token emits a delta
even when `stateToken` is unchanged. This keeps a 500-repository sweep at a few
KB (SC-006) instead of re-sending 500 rows.

**`MachineStateEvent`** (`machine:state`, SSE `machine-state`):
`{ machineId, name, state, reason, lastCheckedAt, lastOkAt, nextRetryAt,
checksSlowed }`.

**`GitStepEvent`** gains `machine: Option<String>` (`#[serde(default)]`) so a
remote action's log row reads `[build-box] git pull --ff-only`; local steps keep
`machine: null` and render exactly as today.

**`ProjectComparison`** gains `machine: Option<String>` (`#[serde(default)]`) so
the viewer header labels the machine, and `contentToken: String` for the bounded
diff digest (R6) that drives the live refresh; `path` stays the key.
`FilePreview` needs no change.

**`ScanProgressEvent`** gains `machine: string | null` (`#[serde(default)]`) so
remote discovery reuses the existing modal and progress events.

**Throttling**: at most one `ReposRefreshed` per machine per 500 ms; updates for
the same key in that window are folded to the latest value.

## E9. MachineRemovalReport (response value, runtime)

Returned beside the new config by `remove_machine`:

| Field | Type | Rule |
|---|---|---|
| `removedRepositories` | number | cached repositories deleted |
| `removedScanPaths` | number | machine scan paths deleted |
| `affectedGroups` | `{ id, name, removedRepoPaths }[]` | groups that lost members |
| `machineName` | string | for the confirmation copy |

Nothing on the machine itself is touched (FR-001).

## E10. Frontend state (session-only, Pinia)

| Field | Type | Rule |
|---|---|---|
| `machines` | `Machine[]` | from `get_config`; merged with live `MachineStateEvent`s |
| `machineStates` | `Map<machineId, MachineState>` | live override, `nextRetryAt` drives a countdown label |
| `remoteRepositories` | `Repository[]` | from `list_repositories`; merged with local scan results by key |
| `visibleRepoKeys` | `Set<string>` | IntersectionObserver rows + open comparison; debounced 300 ms, sent to the backend |
| `openRepoKey` | string \| null | the repository whose comparison is open; sent with the visibility report so the monitor computes its content token (R6) |
| `appVisible` | boolean | `document.visibilityState === 'visible'`; a 10 s lease is renewed while visible so a crashed/closed tab stops polling within 30 s |
| `allReposFilters.machine` | `'all' \| 'local' \| machineId` | new filter; default `'all'` |
| `allReposSort` | `'machine' \| 'name'` | US1-AC3 sort; default `'machine'` (group by machine, then key order) |
| `reviewAutoRefresh` | per open project | on a delta for the open key: mark stale, re-fetch comparison + selected preview, swap atomically, keep file/scroll |

**Validation rules**

- A removed machine's rows disappear immediately (config response + cache
  pruning), with the E9 report shown as a toast.
- A repository whose `machineId` is not in `machines` is not rendered (stale
  cache from another install is ignored); a matching `machineId` is relabelled
  with the current name after a rename.
- Local rows are labelled "This computer"; the machine filter still separates
  them from every remote machine.
- The backend ignores visible keys it does not know and caps the set at 1,000 to
  keep the priority lane bounded.

## E11. Remote frame (internal, not a user contract)

A response is a sequence of sections:

```text
@@meta <n>\n            {"exit":0,"git":"2.43.0","truncated":false}
@@status <n>\n          <raw porcelain bytes>
@@head <n>\n            <raw rev-parse bytes>
@@diff <n>\n            <raw bounded diff bytes>
@@blob-old <n>\n        <raw bytes>
@@blob-new <n>\n        <raw bytes>
@@done <0>\n
```

- `<n>` is the exact payload byte count; the reader consumes exactly `n` bytes,
  so binary content and non-UTF-8 text are safe.
- The first section is always `meta` with the remote exit code; a missing `meta`
  or a short read is a transport failure, never a valid empty result. The reader
  tolerates a login banner or stray stdout before `meta` by skipping bytes until
  the first `@@meta` header within a bounded prefix (64 KiB); after `meta` every
  section must parse exactly.
- Payloads are capped before sending: status 1 MiB, diff 4 MiB, single blob
  10 MiB (image) / 2 MiB (text), matching the 004 limits. `meta.truncated`
  makes an over-cap result an explicit notice, not silently short content.
- Paths and roots are sent as the request body (newline-delimited, absolute,
  validated), not embedded in the script.
