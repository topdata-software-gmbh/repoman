# Contract: Machine configuration

Machines are saved connection targets. Creating, editing, checking, and removing
one is configuration work in the shared service; both transports delegate.

## C1. Transport mapping

| Transport | Surface | Shape |
|---|---|---|
| Desktop (Tauri) | `add_machine`, `update_machine`, `remove_machine`, `check_machine` in `commands/machine_commands.rs` | thin delegators → `service::*` |
| Web (axum) | `POST /api/machines`, `PUT /api/machines/{id}`, `DELETE /api/machines/{id}`, `POST /api/machines/{id}/check` | same handlers, behind the existing `require_token` middleware |
| Read | `get_config` / `GET /api/config` | already returns `AppConfig`, now including `machines[]` |
| Frontend | `src/lib/backend.ts` only | no component invokes a command or fetches a route directly |

## C2. `add_machine`

Request (Tauri args / JSON body):

```json
{ "name": "build-box", "target": "deploy@example.com:2222", "connectCommand": null }
```

Response `200`:

```json
{ "config": { "…": "…", "machines": [ { "id": "…", "name": "build-box", "…": "…" } ] } }
```

- The command **always succeeds** for a valid name/target, even when the machine
  is unreachable (FR-001 clarification). It attempts one probe immediately
  (`git --version` plus a trivial read over the connection, 12 s cap):
  - success → `lastState = "upToDate"`, `lastCheckedAt = now`, `lastOkAt = now`
  - failure → `lastState = "outOfDate"`, `lastReason` set, `lastCheckedAt = now`,
    `lastOkAt = null`
  - auth/host-key failure → `lastState = "needsLogin"` with the reason
- The UI shows a spinner during the probe and then either "ready" or the reason
  plus the next action; it never treats an unreachable first check as a failed
  add.

Validation errors (stable codes, `Result::Err` / HTTP 4xx):

| Code | Cause |
|---|---|
| `machine-name-conflict` | folded name equals an existing machine (FR-002); the existing name is included in the detail |
| `machine-name-invalid` | empty, > 64 chars, contains `:` or a control character, or starts with `/` |
| `machine-target-invalid` | empty, > 512 chars, contains a newline/NUL, or starts with `-` |
| `machine-command-invalid` | the custom command cannot be split into a non-empty argv |

## C3. `update_machine`

Request: the full `Machine` record with the same `id`. Response: `{ config }`.

- Only `name`, `target`, and `connectCommand` are taken from the request; `id`,
  the cached repository list, and the persisted state fields are retained
  server-side, so a client cannot forge a cache or a state badge.

- **Rename**: `name` changes → the service rewrites the `old:` prefix in every
  `group.repoPaths` and regenerates the machine's cached keys inside the same
  atomic save (cached paths themselves do not change). Repositories stay in
  their groups; the machine's scan paths do not change (they reference
  `machineId`). A name already used by another machine is rejected with
  `machine-name-conflict`.
- **Target/command change**: the cached repository list is kept; state becomes
  `outOfDate` and an immediate probe runs. If the new target is a different
  host, rows become unavailable after the check and the user is invited to
  search again; nothing is deleted implicitly.
- Unknown `id` → `machine-not-found`.

## C4. `check_machine`

Request: `{ "id": "…" }`. Response: `{ "machine": MachineStateEvent }`
(see `machine-events.md` C3).

- Runs one probe + one status check of the cached repositories on that machine,
  outside the monitor's cadence.
- Never returns a Git/SSH error as a command failure: transport problems become
  `outOfDate`/`needsLogin` with a reason (FR-013/FR-018). Only `machine-not-found`
  is a command error.
- Bypasses the retry backoff and resets it on success.

## C5. `remove_machine`

Request: `{ "id": "…" }`. Response:

```json
{
  "config": { "…": "…" },
  "report": {
    "machineName": "build-box",
    "removedRepositories": 37,
    "removedScanPaths": 2,
    "affectedGroups": [
      { "id": "grp-1", "name": "Shops", "removedRepoPaths": ["build-box:/srv/shop-a"] }
    ]
  }
}
```

- Deletes the machine, its cached repositories, and every `scanPath` whose
  `machineId` matches.
- Removes its keys from every group; unaffected members stay.
- Closes the SSH master (`ssh -S <socket> -O exit`, best effort) and drops the
  socket directory.
- **Nothing on the machine is modified** (FR-001/SC-003).
- The UI confirms first, then reports the counts and affected groups (E9).

## C6. Credentials and safety

- No credential field exists in the DTO or the config; authentication is the
  user's existing SSH access (FR-017).
- `target` is a single argv element for `ssh`; `connectCommand` is split locally
  into argv and is the only user-supplied executable. Neither is ever
  concatenated into a shell string.
- Strict host-key checking stays on; `needsLogin` names the terminal action for
  an unknown key or an interactive login (FR-014).

## C7. State persistence and startup

- `lastState`, `lastCheckedAt`, `lastOkAt`, and `lastReason` are persisted so the
  first paint shows the last known truth instead of an empty badge.
- On startup the app does **no tree walk**; it lists the cached repositories and
  runs one check per machine (R3/R4).
- Every machine mutation (add/update/remove/check) wakes the monitor's command
  channel so it re-reads the machine list and cadences without a restart.
