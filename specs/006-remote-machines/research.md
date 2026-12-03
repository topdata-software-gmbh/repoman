# Phase 0 Research: Repositories on Remote Machines

**Feature**: `specs/006-remote-machines` | **Date**: 2026-12-03

No NEEDS CLARIFICATION markers remain in the plan. The spec's clarifications and
ADR 261129-1 already fixed the transport, freshness window, the 500-repository
ceiling, removal semantics, and the save-if-unreachable rule. The entries below
verify each decision against the codebase as it exists today and record the
small number of refinements the implementation forces.

## R1. Transport: one multiplexed SSH master per machine, no remote artifact

- **Decision**: A machine record holds a name, an SSH destination, and an
  optional user-supplied connection command. All non-interactive SSH calls are
  issued with `-T -o BatchMode=yes -o ConnectTimeout=10
  -o ServerAliveInterval=15 -o ServerAliveCountMax=3`, a private
  `ControlPath` under `$XDG_RUNTIME_DIR/repoman/ssh-<machine-id>` with a short
  `/tmp/repoman-<uid>/ssh-<8hex>` fallback when `XDG_RUNTIME_DIR` is unset
  (macOS) or the path would exceed the socket limit, 0700 directory, ~10 minute
  `ControlPersist`, and `StrictHostKeyChecking=yes`. No password, key, token,
  package, daemon, port, or generated protocol on the host.
- **Rationale**: This is the accepted ADR (decisions 1–2). Multiplexing is a
  measured 10× difference (230 ms → 30 ms per call), so it is a
  correctness-of-feel requirement, not tuning. `BatchMode` guarantees the app
  can never hang on a prompt; strict host-key checking guarantees it can never
  silently trust a changed identity (FR-014).
- **Alternatives considered**: a small helper binary (permanent second artifact
  and version handshake); SSHFS (watchers do not report remote changes and FUSE
  failures hang); a tunnel to `repoman --web` on each host (service unit,
  version parity, and still no worktree events). All rejected in the ADR.

## R2. Identity: a repository key is a bare path locally and `machine:path` remotely

- **Decision**: Introduce `RepoKey` as a single string in every DTO and config
  slot that today holds a path:
  - local: `/srv/projects/theme` (unchanged, so existing config needs no edit)
  - remote: `build-box:/srv/projects/theme`
  `Repository.path` carries the key; `Repository.machine` (name, `null` = local)
  `is added for display and filtering. Machine names are validated to be unique
  (case- and punctuation-insensitive comparison), trimmed, 1–64 characters, not
  starting with `/`, and containing no `:`. Scan paths gain `machineId`, so a
  remote search targets a machine folder without embedding the name.
- **Rationale**: Every frontend map, group membership, cache key, and review
  request already keys on `Repository.path`; making the key self-describing
  keeps those untouched and makes `group.repoPaths` able to span machines with
  no schema change. Local keys stay byte-identical, satisfying SC-008.
  Parsing is unambiguous: an absolute local key starts with `/`; otherwise the
  first `:` separates machine name and absolute path.
- **Alternatives considered**: a separate `repoKey` field used only in config
  (every existing path-keyed map and Pinia cache would need a parallel key);
  machine UUIDs in the key (survives rename without rewriting but makes config
  unreadable and contradicts the ADR's `machine:path`); storing machine + path
  as two fields in groups (a schema migration for every group).

## R3. Freshness: two cadence lanes and a measured budget

- **Decision**: The monitor runs two lanes per source:
  1. **Priority lane** (app visible): every on-screen repository every **2 s**
     runs a tracked-file status. The repository whose comparison is open also
     computes a bounded diff digest (R6) so a content edit to an already-dirty
     file refreshes the viewer. Every **15 s** the priority batch switches to
     full status (untracked files included) for the on-screen rows and the open
     comparison. This yields ≤5 s change visibility (SC-001) and ≤15 s for new
     files (FR-009). The set of on-screen keys and the open key come from the
     `IntersectionObserver` over list rows plus the open comparison, reported
     through `set_visibility`.
  2. **Background sweep** (all repositories on a machine): a single batched,
     host-parallel `-uno` status call. Its interval is
     `max(measured_duration × 60, 5 s)` — no hard ceiling: it reaches ≈45 s at
     the 500-repository ceiling and grows further beyond it, with
     `checksSlowed` telling the user so (FR-016). When the app is hidden the
     monitor pauses entirely; on return it checks everything immediately
     (FR-015).
  Unreachable machines back off on the ADR ladder (2 min, 5 min, then every
  10 min) and reset on success. Local off-screen rows keep using the existing
  inotify watcher as their fast signal; the priority lane adds the worktree
  status check that the watcher cannot see.
- **Rationale**: The measured numbers make one cadence impossible: 500
  repositories ≈ 800 ms per sweep, so 2 % of one core means ≈48 s. The ADR's
  "~30 s" ceiling would land at ≈2.7 % and miss SC-006, which is the binding
  requirement; **≈45–48 s** is the measured-budget consequence of the same
  policy. A hard ceiling would also contradict FR-016, which requires the app to
  keep working while slowing further beyond 500 repositories; the interval is
  therefore unbounded above and `checksSlowed` surfaces it. Priority work is
  bounded by what is on screen, so a 500-row list does not get 500 × 2 s checks.
- **Byte budget (SC-006)**: the **response** is delta-only — a repository whose
  status/token did not change contributes nothing — so a quiet 500-repository
  machine returns at most a few KB. The **request** carries the compact
  repository list (~25–50 KB at 500 repositories) once per sweep; it is a
  control message, not status data, and it is what the ADR's batched call
  implies. The quickstart measures both. If a strict total-byte reading is ever
  required, the fallback is a short-lived shell session per machine that
  memoizes the list — no binary and no listening port — which is deliberately
  not added now (it is a process on the host, and the ADR's measured cadence
  already makes the saving irrelevant).
- **Alternatives considered**: one fixed 5 s sweep (≈16 % of a core at 500
  repositories, violating SC-006); one fixed 45 s sweep (no 5 s freshness);
  frontend polling (stops with no tab, duplicates across transport, cannot pause
  a hidden desktop window reliably); watching `.git` only (the ADR measurement
  shows it costs more than status and misses worktree edits).

## R4. Discovery without installing anything

- **Decision**: Discovery stays user-triggered (FR-003/FR-004) and runs a static
  POSIX script on the machine:
  `find <root> -maxdepth <n> \( -name node_modules -o -name vendor -o … \) -prune
  -o -name .git -print0`. The root and depth are fed over stdin, never
  interpolated into the script. Output is NUL-delimited `.git` paths and is
  streamed, so `ScanProgressEvent::Found` fires as paths arrive (the parent is
  the repository). Each found path is then checked the same way
  `inspect_repository` does locally; the batch script also reports whether
  `src/Resources/theme.json` or a `shopware-platform-plugin` `composer.json`
  exists so `RepoKind` matches local behavior.
- **Rationale**: `find` and `sh` exist on every Linux and macOS host; nothing is
  installed. The measured full walk of the scan root was 5.2 s, which is fine
  for a deliberate action and confirms it must never run on a timer (FR-004).
  NUL-delimited output keeps spaces and non-ASCII paths intact.
- **Alternatives considered**: `git ls-files` (needs a repository already);
  `locate` (not installed by default, stale); walking from the app over one SSH
  call per directory (latency explodes); a remote helper (excluded).

## R5. Remote operations: one framed script per user-visible operation

- **Decision**: `RepositorySource` is the seam, not per-`git`-command RPC. The
  remote implementation runs **one** static script per operation and parses
  framed sections:
  - `discover(root, depth)` → streamed paths
  - `status_batch(repos)` → for each repo: key, accessibility, porcelain v2
    `-uno` or full status, HEAD, branch, upstream counts, remotes
  - `refresh(repo)` → the same sections plus a content digest
  - `changes(repo)` → porcelain parse reused from `review/status.rs`
  - `review_project(request)` → status/numstat/name-status/HEAD/operation state
  - `review_file(request)` → diff, old blob bytes, new worktree bytes
  - `branches(repos)` / `act(repo, action)` / `commit(repo, message)`
  Frame format: a text header line `@@<section> <byte-length>\n` followed by the
  exact payload; binary payloads are length-prefixed, not base64, so no remote
  encoder is needed. The script writes `meta` JSON first (exit code, git
  version, truncated flag) and `done` last, so a partial stream is always
  diagnosable. The reader skips a bounded prefix (64 KiB) until `@@meta` so a
  host login banner cannot corrupt the frame. Payload caps match the 004 limits;
  the script truncates with `head -c` before sending (`git show rev:path |
  head -c <limit>`).
- **Rationale**: A comparison with 50 files would cost 50+ round trips if each
  Git call were separate; one script per operation keeps it at one round trip
  and reuses the tested parsers exactly. Framing in Rust (read exact N bytes)
  avoids shell quoting, locale, and base64 availability problems. Length-prefixed
  raw bytes are safe for images and non-UTF-8 text.
- **Alternatives considered**: one SSH call per Git command (latency and 50+
  processes per comparison); a JSON envelope (cannot carry raw image bytes or
  large diffs safely); base64 everything (33 % overhead, needs a remote
  encoder); running the existing review pipeline over a virtual filesystem
  (no such abstraction exists and FUSE is excluded).

## R6. Guard token and content token

- **Decision**: Two cheap, distinct tokens:
  - **`stateToken`** (every row, every check) = UUID v5 over `HEAD` + branch +
    `git ls-files -s -z` (index entries) + porcelain `-uno -z`. This is what a
    guided action echoes and the backend re-reads before running anything.
  - **`contentToken`** (`ProjectComparison` only) = `git diff --no-ext-diff
    --no-textconv HEAD | head -c 1 MiB | git hash-object --stdin`. It detects a
    content edit to a file that was already modified, so the open comparison
    refreshes within the priority window. It is not part of the action guard:
    a row displays "modified", not the file contents.
  A group action checks every member's `stateToken` and refuses the whole group
  if any differs, naming the changed members (clarification: all-or-nothing).
- **Rationale**: Status alone cannot see a content edit to an already-modified
  file — exactly the state agents leave behind — but only the **open comparison**
  shows content, so only it needs the digest. Keeping the digest out of
  `stateToken` keeps the 500-repository sweep cheap, and the viewer still
  updates within 2 s. The digest uses Git's own hash (present everywhere, no new
  crate, no remote `sha256sum`/`shasum` difference) and transfers only a
  40-character value. Including the index listing guards the save path
  specifically. On an unborn branch (no HEAD) the diff section is empty and the
  status/index sections still detect files. The 1 MiB cap keeps cost bounded;
  changes beyond it still change status/HEAD in practice.
- **Alternatives considered**: `git status` only for the viewer (misses
  same-status content edits); putting the diff digest in every token (cost grows
  with dirty repositories and is unnecessary for row indicators); hashing every
  changed file with `git hash-object` (cost grows with the number of dirty
  files); a cryptographic crate (new dependency for a non-adversarial freshness
  check); mtime/size (different `stat` flags on GNU and BSD, unreliable across
  editors).

## R7. Failure classification and the "unknown outcome" rule

- **Decision**: Classify transport and Git failures into stable codes:
  `machine-unreachable`, `machine-timeout`, `machine-auth-required`,
  `machine-host-key-unknown`, `machine-git-missing`,
  `machine-folder-unreadable`, `repo-not-found`, `path-unsupported`,
  `action-refused-stale`, `action-outcome-unknown`.
  `machine-auth-required` and `machine-host-key-unknown` become the
  `needsLogin` machine state with the exact terminal command the user must run
  (`ssh <target>`), never an in-app prompt. Reads that time out mark the machine
  out of date. For writes, a complete framed response is authoritative; a
  killed/dropped stream after sending the action is reported as
  `action-outcome-unknown`, followed immediately by a re-read, never as success.
- **Rationale**: FR-012/FR-014/FR-018 and the spec's edge cases. The mapping
  keeps the frontend free of stderr parsing and lets every message name the next
  action (Principle IV).
- **Alternatives considered**: showing raw SSH stderr (jargon, unlocalizable,
  leaks host details); retrying writes automatically (could apply an action to
  state the user never saw — explicitly forbidden); treating a dropped
  connection as failure (misreports a commit that may have landed).

## R8. Configuration schema and compatibility

- **Decision**: Add to `AppConfig`:
  `machines: Vec<Machine>` with `#[serde(default)]`, and inside each machine a
  `repositories: Vec<CachedRepository>` plus persisted `lastState`/`lastOkAt`.
  Add `#[serde(default)] machine_id: Option<String>` to `ScanPath`, and
  `#[serde(default)] machine: Option<String>` + `#[serde(default)] state_token:
  String` to `Repository`. No format version bump and no migration step: the
  loader's existing `serde_json::from_str` fills defaults (verified by the
  existing `loads_legacy_config_without_onboarding` pattern). Renaming a
  machine rewrites the `<old>:` prefix in `group.repoPaths` and regenerates
  cached keys; removal deletes the machine's scan paths and group memberships
  and returns a report of what it dropped.
- **Rationale**: SC-008 requires upgrade with no hand editing. The atomic
  temp-file rename in `ConfigManager::save` already covers the new fields.
  Group membership must be rewritten on rename because keys embed the name
  (R2); doing it in the service keeps the config consistent even if the app
  crashes mid-operation (single save at the end). To avoid a config write on
  every 45 s tick, persisted machine state is written only on a transition
  (and `lastCheckedAt` at most every 5 minutes); live `lastCheckedAt` /
  `nextRetryAt` reach the UI through `MachineStateEvent`.
- **Alternatives considered**: a config `version` field and migration function
  (unnecessary when every field is additive and defaulted); machine UUIDs in
  keys (avoids the rewrite but hurts readability and contradicts the ADR).

## R9. Local/remote parity and the review auto-refresh change

- **Decision**: Both sources emit the same DTOs and the same events. Local
  keeps inotify as the fast signal but gains the priority-lane status + diff
  digest check, closing today's blind spot for unstaged worktree edits. The open
  comparison stops waiting for a manual *Aktualisieren*: on a `repos-refreshed`
  / `repo:fs-changed` for the open project, the row is marked stale, the
  comparison and selected preview are re-fetched, and the result is swapped
  atomically while keeping the selected file and scroll position. If the
  re-fetch fails, the stale marker and the plain next action remain.
- **Rationale**: FR-008 and the spec assumption require that a reviewer cannot
  tell local from remote by staleness; 004's manual refresh would make remote
  look broken next to local. US2-AC4 and the "agent rewrites a file while
  reading" edge case explicitly require an automatic, non-mixed update. FR-004's
  "no re-search on start" applies to **machines** (the new entity); the existing
  local startup scan is unchanged, but the cached local rows paint first so the
  combined list is immediate either way.
- **Alternatives considered**: keeping manual refresh for local, automatic for
  remote (violates FR-008 and produces two behaviors); replacing content
  without a stale marker (a mixed view during the fetch); auto-scrolling to the
  change (disorienting; selection and scroll are preserved instead).

## R10. Testing strategy without a live host

- **Decision**:
  - **Unit**: key parse/format and validation; config load with/without
    `machines`; rename/removal key rewrite; cadence formula and retry ladder
    (injected clock/durations); failure classification from recorded stderr;
    frame parser (partial reads, oversized sections, truncated payloads);
    guard comparison and all-or-nothing refusal; machine state transitions.
  - **Parity**: run the remote scripts through a `LocalShTransport` (a
    `Transport` implementation that executes the same script with the host
    `sh`) against the same `tempfile` fixtures used by 004. Assert `LocalSource`
    and `RemoteSource` produce equal `Repository`, `ProjectComparison`, and
    `FilePreview` values, and that both leave `git status` and `HEAD` unchanged.
  - **Frontend**: store tests for machines, filters, visibility reporting,
    delta application, and auto-refresh; component tests for the modal, badge,
    filter, and the machine column; i18n parity already enforced by types plus
    the existing test.
  - **Live**: an `#[ignore]` test gated on `REPOMAN_TEST_SSH_HOST` runs add →
    discover → review → guard against a real host; documented in `quickstart.md`.
- **Rationale**: CI cannot assume an SSH server, but the scripts are the risky
  part and can be executed locally. Parity tests catch divergence between the
  two sources without duplicating fixtures.
- **Alternatives considered**: mocking every Git call (tests the mocks, not the
  scripts); Docker-based SSH in CI (heavy, flaky, and still not macOS); only
  live tests (no CI coverage).

## R11. Dependencies and platform boundaries

- **Decision**: Add no crate. Reuse `tokio::process` for SSH, `tokio::io` for
  framed reads, `uuid` v5 for tokens, `serde` for machine DTOs. The SSH client
  and remote `git`/`sh`/`find` are prerequisites, not bundled artifacts.
  Windows hosts and clients stay out of scope because multiplexing has no
  equivalent there (ADR).
- **Rationale**: Conventions require every new crate to be justified; none is
  needed. The existing `tokio` features already include `process` and `full`.
- **Alternatives considered**: `openssh`/`ssh2` crates (reimplement the client,
  lose the user's agent/config and host-key handling — the exact opposite of
  the product's promise); `shell-words` (only needed if the custom command were
  a single string; the field is documented as an argv-style command and parsed
  with a tiny in-repo splitter covered by tests).

## R12. Copy and states

- **Decision**: Every new surface is DE+EN and plain-language:
  machines = *Computer / Rechner*; local = *This computer / Dieser Computer*;
  `upToDate` = *Up to date / Aktuell*; `outOfDate` = *Last checked {time} /
  Zuletzt geprüft {time}*; `needsLogin` = *Sign-in needed / Anmeldung nötig*
  with the command to run; stale action = *Nothing changed — {names} changed in
  the meantime / Nichts wurde geändert — {names} haben sich inzwischen
  geändert*. No `ssh`, exit code, or raw stderr is shown; the command appears
  only in the one-time-action hint.
- **Rationale**: FR-019 and Principle IV. The user is a shop operator, not a
  Git/SSH power user.
- **Alternatives considered**: reusing Git wording as the default (only the
  existing opt-in overlay may show Git terms); showing a login dialog in-app
  (cannot work with `BatchMode` and would hang the list).

## R13. Deliberate seams in this increment

- **AI commit-message drafting stays local-only.** `generate_commit_messages`
  currently validates a local `.git` directory and reads diffs through local
  file reads in `commitgen/`; extending it over SSH would duplicate the sandbox
  and tool-budget rules for a feature the spec does not ask for. For a remote
  row, the Save dialog shows the normal message field without the *Suggest*
  action and a translated hint ("Suggestions are available for local computers
  only"); typing a message, saving, and the guard all work remotely.
- **The action log is coarser for remote actions.** A remote fetch, pull, push,
  or stash runs as one framed script, so it emits one `GitStepEvent` with the
  action's representative command and `machine` set, instead of local
  `GitRunner`'s per-step timeline. The drawer shows `[build-box] git pull
  --ff-only`; review reads are not streamed, exactly as ADR 261030-4 already
  requires for inspection commands.
- **No machine step in onboarding.** Machines are added from the machine list
  at any time; the first-run wizard keeps its current scope. This avoids
  blocking the existing flow on an optional SSH prerequisite.
- **Unsupported path shape:** a repository path containing a newline is
  rejected with `path-unsupported` because the remote request body is
  newline-delimited; spaces, quotes, and non-ASCII paths are supported and
  covered by tests.

