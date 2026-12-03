# Contract: Remote read-only review and guarded actions

Reading a remote repository must produce exactly what the local path produces.
Writing is allowed only through the existing guided actions, only after a guard,
and never across a group when one member changed.

## C1. Review requests carry keys

`review_project` / `review_file` keep their shape; `path` is a `RepoKey`.

| Transport | Surface |
|---|---|
| Desktop | `invoke("review_project", { path, mode, commitHash? })`, `invoke("review_file", { path, mode, commitHash?, filePath, oldPath? })` |
| Web | `POST /api/repositories/review`, `POST /api/repositories/review-file` |
| Frontend | `backend.reviewProject` / `backend.reviewFile` |

The service parses the key, selects `LocalSource` or `RemoteSource`, and returns
the same `ProjectComparison` / `FilePreview` DTOs. `ProjectComparison` gains
`machine: string | null` so the viewer header can label the machine and
`contentToken` (the bounded diff digest, R6) so the store can tell whether the
open comparison's content changed and refresh it atomically; `path` remains the
key.

## C2. Remote review semantics

- **One framed operation per request** (R5): project summary → status, numstat,
  name-status, HEAD, operation state; file preview → diff, old blob, new worktree
  bytes. The existing parsers produce the response; no remote-specific DTO.
- Read-only Git only: `status --porcelain=v2 --no-optional-locks`,
  `diff --no-ext-diff --no-textconv`, `show`, `cat-file`, `rev-parse`,
  `rev-list`, `ls-files`. Never `add`, `commit`, `stash`, `reset`, `checkout`,
  `update-index`, or anything that writes the index (FR-010).
- Bounds are identical to 004: 2 MB / 5,000 diff lines per file, 10 MB and
  8,000 × 8,000 px for images, bounded file sample for binary detection.
- A file or blob over the cap is a `too-large` notice, never a truncated "ready"
  preview; the remote script caps transfer before sending.
- Paths containing a newline are rejected with `path-unsupported`; spaces and
  non-ASCII paths work (spec edge case).

## C3. Guarded action requests

`execute_group_action`, `switch_group_branch`, and `commit_repo_changes` gain the
tokens the user saw:

```json
{
  "repoPaths": ["/srv/a", "build-box:/srv/b"],
  "action": "pull",
  "concurrencyLimit": 4,
  "guards": [
    { "repoKey": "/srv/a", "stateToken": "9c1e…" },
    { "repoKey": "build-box:/srv/b", "stateToken": "3f2a…" }
  ]
}
```

```json
{ "path": "build-box:/srv/b", "message": "…", "expectedStateToken": "3f2a…" }
```

- `guards` is required and must cover every `repoPaths` entry exactly once.
  Missing, duplicate, or unknown keys → `action-guard-missing` /
  `action-guard-duplicate` / `repo-not-found`; nothing runs. An empty token
  (before the first check) is a mismatch, so the action is refused rather than
  run unverified.
- The backend re-reads each member's token (R6) and compares:
  - all equal → the actions run on each member's own machine;
  - any differ → **all-or-nothing refusal** with the changed members named,
    `results = []`, `refused[]` populated (FR-011 clarification);
  - a member's machine cannot be reached during validation → the group is
    refused with `machine-unreachable` for that member.
- `commit_repo_changes` is a group of one and uses the same comparison; a stale
  Save dialog row is refused and the row is refreshed.

Response for group actions changes to:

```json
{
  "results": [ { "repoPath": "…", "success": true, "outcome": "success", "output": "…", "error": null, "errorCode": null, "…": "…" } ],
  "refused": [ { "repoPath": "…", "reason": "action-refused-stale" } ]
}
```

`refused` is `[]` when the action ran. `commit_repo_changes` keeps returning one
`OperationResult` with `outcome` and `errorCode`.

## C4. Outcome rules

- `outcome` is `success | failed | unknown` and `errorCode` is a stable code or
  `null`; both are present in every newly written payload (desktop and web ship
  together, so no legacy decode is required).
- A complete remote response with an exit status is authoritative:
  exit 0 → `success`, non-zero → `failed` with the existing friendly message.
- A dropped connection, a timeout after the action was dispatched, or a short
  frame → `unknown` with `errorCode: "action-outcome-unknown"`. The backend
  immediately triggers a re-read and emits `repos-refreshed`; the UI reloads the
  row before offering the action again (FR-012).
- A `stash_pop`/`pull` that reports conflicts keeps the existing `failed`
  behavior with the translated next action.

## C5. Machine-originated unavailability in the viewer

- Unreachable machine → `ProjectComparison.state = "unavailable"` with
  `error.code` one of `machine-unreachable`, `machine-auth-required`,
  `machine-host-key-unknown`, `machine-timeout`. The viewer shows the machine
  name and the terminal action; no spinner remains.
- A `review_file` request to an unavailable machine returns `Err` with the same
  code; the viewer shows the project's error state and keeps navigation usable
  (004's isolated-error rule).
- Reconnecting re-enables the comparison on the next refresh; the reviewer does
  not re-add the machine (US3-AC3).

## C6. Read-only proof (test obligation)

- For every remote read path, the test asserts `git status --porcelain=v1` and
  `git rev-parse HEAD` before/after are equal, and that no file under `.git` has
  a newer mtime, on a `tempfile` repository.
- The same parity test runs `RemoteSource` through a local `sh` transport and
  compares DTOs with `LocalSource` (R10).
- The live `#[ignore]` test performs the same before/after comparison on the
  real host (SC-003).
