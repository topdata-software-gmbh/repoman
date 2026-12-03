# Contract: Machine and live-update events

The existing typed bus carries two new variants. They follow ADR 261030-4: one
shared `AppEvent` enum, one Tauri event name and one SSE event name per variant,
one frontend subscription, no second endpoint.

## C1. Transport mapping

| `AppEvent` | Tauri event | SSE event name | Payload |
|---|---|---|---|
| `ReposRefreshed(ReposRefreshedEvent)` | `repos:refreshed` | `repos-refreshed` | C2 |
| `MachineState(MachineStateEvent)` | `machine:state` | `machine-state` | C3 |
| `ScanProgress(ScanProgressEvent)` (extended) | `scan:progress` | `scan-progress` | C4 |
| `FsChanged(String)` (unchanged) | `repo:fs-changed` | `repo-fs-changed` | repository key, local watcher |

`src/lib/backend.ts` extends `subscribeToEvents({ onReposRefreshed,
onMachineState, … })`; the single teardown still closes the one SSE connection or
unlistens all Tauri events. Components never subscribe directly.

## C2. `ReposRefreshedEvent`

```json
{
  "machineId": "…",
  "machineName": "build-box",
  "at": 1730000000000,
  "updates": [
    {
      "key": "build-box:/srv/shops/shop-a",
      "isAccessible": true,
      "state": { "…": "GitRepoState…" },
      "stateToken": "3f2a…",
      "contentToken": "d41d…"
    }
  ]
}
```

- **Deltas only**: a repository whose status, token, and (for the open
  comparison) content token did not change is not included. An empty `updates`
  array is a valid heartbeat. A changed `contentToken` with an unchanged
  `stateToken` is still emitted (a content edit to an already-dirty file).
- `contentToken` is present only for the open comparison (R6).
- At most one event per machine per 500 ms; repeated updates for the same key
  fold to the latest value.
- `machineId = null` and `machineName = null` for local rows (the local priority
  lane uses the same event so the UI has one update path).
- The frontend replaces the matching row's `state`, `isAccessible`, and
  `stateToken`, re-sorts if the display name changed (it does not during a
  refresh), and marks the open comparison stale.
- A `404`-style removal (repository gone) is an update with
  `isAccessible: false`, not an omission.
- Applying a delta is idempotent; a dropped and reconnected SSE stream is
  repaired by the next full check, and the frontend also reloads the list on
  reconnection.

## C3. `MachineStateEvent`

```json
{
  "machineId": "…",
  "name": "build-box",
  "state": "outOfDate",
  "reason": "unreachable",
  "lastCheckedAt": 1730000000000,
  "lastOkAt": 1729999900000,
  "nextRetryAt": 1730000120000,
  "checksSlowed": false
}
```

- Emitted on every transition and on every completed retry, so the badge and
  countdown are live.
- `state` is exactly `upToDate | outOfDate | needsLogin` (FR-013).
- `reason` is a stable `MachineReason`; the frontend maps it to DE+EN copy and a
  next action. `detail` is not part of the event.
- `checksSlowed` is true when the adaptive interval is above 45 s (the machine
  is large enough that checks are slower); the machine badge states that
  (FR-016).
- `nextRetryAt` is session-only; the countdown interpolates but the source of
  truth is the next event.
- A machine that recovers emits `upToDate` and a `ReposRefreshed` with the rows
  that changed back (US3-AC3).

## C4. `ScanProgressEvent` extension

Add `machine: Option<String>` (serde `default`) to the existing event. It is
`null` for local discovery and the machine name for remote discovery. No phase,
field, or throttle changes; the existing modal and `scanActivity` store work
unchanged and show the machine in the heading.

## C5. Cadence and visibility semantics (binding on the implementation)

- **Priority lane**, only while a visible lease exists: on-screen repositories
  every **2 s** with tracked status; the open comparison also computes the
  bounded content digest. Every **15 s** the priority batch includes untracked
  files for the on-screen rows and the open comparison.
- **Background sweep**: per machine, `max(measured × 60, 5 s)`, batched on the
  host; all repositories in one call. At 500 repositories the interval is
  ≈45–48 s, keeping idle CPU at ≈1.7 % of one core (SC-006). There is no hard
  ceiling: beyond 500 the interval keeps growing and the UI states that checks
  are slower (`checksSlowed`, FR-016). Local off-screen rows use the existing
  inotify watcher instead of a sweep.
- **Hidden**: all cadence stops when no visible lease is fresh (30 s TTL). On the
  first visible lease, every machine is checked immediately (FR-015).
- **Failure**: 2 min → 5 min → 10 min retry ladder; success resets it. An
  explicit `check_machine`/`refresh_all_repositories` bypasses the ladder.
- **One connection** per machine is shared by all checks and actions; per-machine
  work is bounded by a semaphore (4), and the batched sweep takes well under a
  second at 500 repositories, so an action waits at most one short chunk rather
  than a full interval. Each check has an overall 20 s timeout; expiry marks the
  machine `outOfDate{timeout}` instead of hanging (FR-018).

## C6. Contract tests

- A fake source emits a delta and the vitest store test asserts row replacement,
  review staleness, and no duplicate re-render.
- A cadence unit test with an injected clock asserts the 2 s / 15 s priority
  bounds, the 5 s floor and 60× budget for the sweep, the pause, and the
  immediate resume; a 1,000-repository measurement asserts the interval grows
  past 45 s instead of being clamped.
- The SSE/Tauri mapping test asserts each variant reaches the right handler name.
