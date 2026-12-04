---

description: "Task list for Repositories on Remote Machines"
---

# Tasks: Repositories on Remote Machines

**Input**: Design documents from `specs/006-remote-machines/`

**Prerequisites**: plan.md (required), spec.md (required for user stories), research.md, data-model.md, contracts/, quickstart.md

**Tests**: Included. The plan, the constitution's quality gates, and contracts C6/R10 explicitly require unit, parity, store, and component tests covering error paths.

**Organization**: Tasks are grouped by user story so each story is independently implementable and testable. The Rust core is shared by desktop and web; every transport task stays a thin delegator.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: Which user story this task belongs to (US1, US2, US3, US4)
- Every task names the exact file(s) it touches

## Path Conventions

- Rust core and transports: `src-tauri/src/`
- Vue app: `src/`
- Feature docs: `specs/006-remote-machines/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Create the new module seams and pure frontend helpers without changing behavior.

- [X] T001 Create the Rust module skeletons `src-tauri/src/machines/mod.rs`, `src-tauri/src/machines/config.rs`, `src-tauri/src/machines/connection.rs`, `src-tauri/src/machines/discovery.rs`, `src-tauri/src/machines/scripts.rs`, `src-tauri/src/machines/protocol.rs`, `src-tauri/src/sources/mod.rs`, `src-tauri/src/sources/local.rs`, `src-tauri/src/sources/remote.rs`, and `src-tauri/src/monitor.rs`; declare `mod machines;`, `mod monitor;`, and `mod sources;` in `src-tauri/src/main.rs`
- [X] T002 [P] Add the pure frontend helpers `parseRepoKey`, `formatRepoKey`, `machineDisplayName`, and `machineStateCopyKey` in `src/lib/machines.ts`, with tests in `src/lib/__tests__/machines.test.ts` covering local keys (bare absolute paths → "This computer"), `machine:path` keys, and unknown/empty keys

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Shared identity, DTOs, event types, source seam, and session state that every user story consumes.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T003 [P] Implement `RepoKey` parsing/formatting/validation in `src-tauri/src/sources/mod.rs`: local keys are bare absolute paths; remote keys are `machine:absolute-path`; the first `:` splits name from path; reject empty, relative, NUL-containing, or newline-containing keys (`path-unsupported`); unit-test round-trips and ambiguity
- [X] T004 [P] Add `Machine`, `CachedRepository`, `MachineState`, and `MachineReason` DTOs to `src-tauri/src/models.rs` with `#[serde(rename_all = "camelCase")]`; encode the data-model rules `name` trimmed 1–64 chars with no `:` or control characters and not starting with `/`, `target` non-empty ≤512 chars with no newline/NUL and not starting with `-`, and `connectCommand` optional
- [X] T005 Extend existing DTOs in `src-tauri/src/models.rs`: `Repository` gains `machine: Option<String>`, `machine_id: Option<String>`, and `state_token: String` (all `#[serde(default)]`); `ScanPath` gains `machine_id: Option<String>`; `OperationResult` gains `outcome` (`success | failed | unknown`) and `error_code: Option<String>`; `AppConfig` gains `machines: Vec<Machine>` with `#[serde(default)]`
- [X] T006 [P] Add a config-compatibility test in `src-tauri/src/config.rs` proving a pre-feature payload (`{"scanPaths":[],"groups":[]}`) loads with an empty `machines` list and defaulted new fields (SC-008), and that save/reload preserves machines and their cached repositories
- [X] T007 [P] Add `AppEvent::ReposRefreshed` and `AppEvent::MachineState` plus `ReposRefreshedEvent`, `RepoStatusUpdate`, and `MachineStateEvent` structs in `src-tauri/src/events.rs` (`machine_id`, `machine_name`, `at`, `updates[]`; state event fields per contracts C3)
- [X] T008 [P] Extend `GitStepEvent` in `src-tauri/src/git_log.rs` with `machine: Option<String>`, `ScanProgressEvent` in `src-tauri/src/scanner.rs` with `machine: Option<String>`, and `ProjectComparison` in `src-tauri/src/review.rs` with `machine: Option<String>` and `content_token: String`, all `#[serde(default)]` where the field is new
- [X] T009 [P] Mirror every new/changed DTO and event in `src/types/domain.ts`: `Machine`, `CachedRepository`, `MachineState`, `MachineReason`, `RepoStatusUpdate`, `ReposRefreshedEvent`, `MachineStateEvent`, `Repository.machine/machineId/stateToken`, `ScanPath.machineId`, `OperationResult.outcome/errorCode`, and `ProjectComparison.machine/contentToken`
- [X] T010 Define `RepositorySource` (discover, status/refresh, changes, review project/file, branches), a `SourceRegistry` resolving a `RepoKey` to a source, and a stable `SourceError` carrying the R7 codes in `src-tauri/src/sources/mod.rs`
- [X] T011 [P] Implement `LocalSource` in `src-tauri/src/sources/local.rs` by delegating to `RepoScanner`, `GitRunner`, and `review.rs`, returning the same DTOs as today; assert in a unit test that a local key is unchanged and `machine`/`machineId` stay `null`
- [X] T012 [P] Implement the session-only `MachineRegistry` skeleton in `src-tauri/src/machines/mod.rs`: machine id → live state, connection handle slot, last state/timestamps, and a command channel hook for monitor wake-ups (no persistence here)
- [X] T013 [P] Implement `VisibilityRegistry` in `src-tauri/src/monitor.rs` with per-client leases (30 s TTL), `appVisible`, `visibleRepoKeys` capped at 1,000 (unknown keys ignored), `openRepoKey` accepted only when it is in the visible set, and unit tests for TTL expiry, cap, pause, and immediate-resume flag
- [X] T014 [P] Add every transport method and event handler signature in `src/lib/backend.ts`: `getMachines`/`addMachine`/`updateMachine`/`removeMachine`/`checkMachine`, `discoverMachineRepositories`, `listRepositories`, `setVisibility`, and `onReposRefreshed`/`onMachineState` in `AppEventHandlers`; Tauri and HTTP paths must both be declared
- [X] T015 [P] Add the foundational DE+EN i18n groups (`machines.*`, `machineState.*`, `freshness.*`) to `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`; keep key sets identical because the existing parity test enforces it

**Checkpoint**: Identity, DTOs, config compatibility, event contract, source seam, and visibility state compile and are tested. User stories can start.

---

## Phase 3: User Story 1 — Every machine's repositories in one list (Priority: P1) 🎯 MVP

**Goal**: Add/edit/remove a machine, search it, list its repositories beside local ones with a machine label, and open the same read-only review path.

**Independent Test**: Add a machine by name, run a search on one of its folders, see the repositories in the combined list with the machine badge, and compare a file's before/after view with the machine's own `git status`/`git diff`; nothing is installed on the machine.

### Tests for User Story 1

> Write these first and confirm they fail for the expected reason.

- [X] T016 [P] [US1] Unit-test machine-name/target validation and folded uniqueness in `src-tauri/src/machines/config.rs` (`Build Box`, `build-box`, and `build_box` collide; duplicate returns `machine-name-conflict`; invalid names/targets return `machine-name-invalid` / `machine-target-invalid`)
- [X] T017 [P] [US1] Unit-test the argv splitter for `connectCommand`, `{target}`/`{socket}` substitution, ControlPath selection (`$XDG_RUNTIME_DIR/repoman/ssh-<machine-id>`, `/tmp/repoman-<uid>/ssh-<8hex>` fallback), and failure classification in `src-tauri/src/machines/connection.rs`
- [X] T018 [P] [US1] Unit-test the frame reader/writer in `src-tauri/src/machines/protocol.rs`: partial reads, login-banner bytes before `@@meta` (≤64 KiB), exact length-prefixed binary payloads, oversized/truncated sections, and a missing `@@meta` treated as a transport failure
- [X] T019 [P] [US1] Build `src-tauri/src/sources/parity_tests.rs` with a `LocalShTransport` that runs the same static scripts through the host `sh` over `tempfile` Git fixtures; assert `LocalSource` and `RemoteSource` produce equal `Repository`, `ProjectComparison`, and `FilePreview` values (R10)
- [X] T020 [P] [US1] Add frontend store tests in `src/stores/__tests__/machines.test.ts` for loading machines, adding an unreachable machine (saved as out-of-date, not rejected), removing a machine (rows pruned), and merging local + remote rows by key
- [X] T021 [P] [US1] Add component tests in `src/components/__tests__/machines-modal.test.ts` and `src/components/__tests__/machine-badge.test.ts` for the list/add/edit/remove flow, probe spinner, duplicate-name message, and badge labels (local = "This computer")
- [X] T022 [P] [US1] Add parity/read-only assertions in `src-tauri/src/sources/parity_tests.rs`: after every remote read path, `git status --porcelain=v1` and `git rev-parse HEAD` are unchanged and no file under `.git` has a newer mtime (contract C6, FR-010)

### Implementation for User Story 1

- [X] T023 [US1] Implement machine config CRUD and validation in `src-tauri/src/machines/config.rs`: add/update/remove records, `fold(name)` uniqueness, rename rewrites the `old:` prefix in every `group.repoPaths` and regenerates cached keys in one atomic save, removal deletes the machine's cached repositories and machine-owned scan paths and returns a `MachineRemovalReport`
- [X] T024 [US1] Implement `add_machine` in `src-tauri/src/service.rs`: validate, persist, then run one immediate probe (Git version + trivial read, 12 s cap); success → `upToDate`, transport failure → saved `outOfDate{reason}`, auth/host-key failure → `needsLogin{reason}`; the add always succeeds for a valid name/target (FR-001)
- [X] T025 [US1] Implement `update_machine` and `remove_machine` in `src-tauri/src/service.rs`: preserve server-side `id`, cache, and state fields on update; reject duplicate names; return `{ config, report }` on removal; close the SSH master best-effort and delete its socket directory
- [X] T026 [US1] Implement the multiplexed SSH connection manager in `src-tauri/src/machines/connection.rs`: `-T -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -o StrictHostKeyChecking=yes`, one `ControlMaster`/`ControlPersist` (~10 min) per machine, 0700 socket directory, target as one argv element after `--`, custom command parsed locally into argv, and a per-machine async semaphore (4)
- [X] T027 [US1] Implement the framed protocol reader/writer in `src-tauri/src/machines/protocol.rs`: `@@<section> <byte-length>\n` headers, exact-length reads, skip to `@@meta` within 64 KiB, `meta` first and `done` last, and payload caps (status 1 MiB, diff 4 MiB, text blob 2 MiB, image blob 10 MiB) with `meta.truncated`
- [X] T028 [US1] Add the static POSIX discovery script in `src-tauri/src/machines/scripts.rs`: `find <root> -maxdepth <n> ... -name .git -print0` with pruned `node_modules`/`vendor`/etc.; root and depth arrive over stdin, output is NUL-delimited, and the script reports `theme.json` / Shopware plugin `composer.json` so `RepoKind` matches local behavior
- [X] T029 [US1] Add the static POSIX read scripts in `src-tauri/src/machines/scripts.rs` for `status_batch` (porcelain v2, HEAD, branch, upstream counts, remotes), `refresh`, `changes`, `review_project` (status/numstat/name-status/HEAD/operation state), `review_file` (diff/old blob/new worktree bytes), and `branches`; cap payloads before sending and never interpolate a path into the script
- [X] T030 [US1] Implement remote discovery in `src-tauri/src/machines/discovery.rs`: roots from enabled `scanPaths` with the machine id, stream `ScanProgressEvent` with `machine` set (`found` as paths arrive, `inspected` per repository, `done` last), classify each repository through the same status parser, persist the cache in one atomic save, and return `machine-has-no-scan-paths` when no enabled root exists
- [X] T031 [US1] Implement `RemoteSource` reads in `src-tauri/src/sources/remote.rs` over `MachineConnection` + `protocol`: discover/list/refresh/changes/review_project/review_file/branches, reusing `review/status.rs`, `review/text.rs`, and `review/saved.rs` parsers; a machine outage returns the last known row instead of hanging
- [X] T032 [US1] Wire `SourceRegistry` into `src-tauri/src/service.rs` so `refresh_repository`, `list_repo_changes`, `list_group_branches`, `review_project`, and `review_file` resolve a key to local or remote; local behavior and DTOs stay byte-identical
- [X] T033 [US1] Add service machine APIs in `src-tauri/src/service.rs`: `get_machines` (from config), `list_repositories` (cached remote rows + local rows), `discover_machine_repositories`, `check_machine`, and the removal report; every mutation wakes the monitor command channel
- [X] T034 [US1] Create thin `#[tauri::command]` delegators in `src-tauri/src/commands/machine_commands.rs` for add/update/remove/check/discover/list and register them in `src-tauri/src/main.rs`
- [X] T035 [US1] Add axum handlers and routes in `src-tauri/src/web.rs`: `POST /api/machines`, `PUT /api/machines/{id}`, `DELETE /api/machines/{id}`, `POST /api/machines/{id}/check`, `POST /api/machines/{id}/discover`, and `GET /api/repositories`, all behind `require_token` and delegating to `service::*`
- [X] T036 [US1] Make existing action/review transports key-aware: `src-tauri/src/commands/git_commands.rs` and the request structs in `src-tauri/src/web.rs` pass the repository key unchanged, never parse it, and preserve the existing local request shapes
- [X] T037 [US1] Persist and merge discovery correctly in `src-tauri/src/service.rs`: cached repositories are keyed by the machine, returned with `groupIds` derived from `group.repoPaths` (`machine:path`), and a repository whose `machineId` no longer exists is dropped during frontend merge
- [X] T038 [US1] Extend `src/stores/repoStore.ts` with the machines slice and remote list: `machines`, `machineStates` (empty for now), remote rows from `list_repositories`, merge local + remote by key, add/update/remove/check actions, and prune rows on removal
- [X] T039 [US1] Build `src/components/MachinesModal.vue`: list machines with name/target/state, add and edit forms with validation and a probe spinner, remove confirmation showing the removal report counts and affected groups, and per-machine "Check now" / "Search this computer" actions
- [X] T040 [US1] Build `src/components/MachineBadge.vue`: machine name plus state dot/label, local rows labelled "This computer", with a compact variant for table cells
- [X] T041 [US1] Add the optional machine selector to `src/components/AddScanPathModal.vue`: `machineId = null` keeps today's local folder check, a machine-owned path skips the local `is_dir` test, and saving triggers discovery on that machine with the existing progress modal
- [X] T042 [US1] Add the machines entry and per-machine repository counts to `src/components/Sidebar.vue`, opening `MachinesModal.vue`; no new navigation level
- [X] T043 [US1] Add the machine column and `MachineBadge` to `src/components/RepoListTable.vue`; a remote row shows `machine:path` and an inaccessible row names the next action
- [X] T044 [US1] Add the machine filter (`all | local | machineId`) and the explicit **by machine** (default) / **by name** sort to `src/lib/repoFilters.ts` and `src/components/AllReposPage.vue`; search includes the machine name
- [X] T045 [US1] Include the machine name in `src/components/RepoTable.vue` search text and add "refresh one machine" / "refresh everything" affordances to `src/components/Toolbar.vue`
- [X] T046 [US1] Label the machine and map machine-originated errors in `src/components/ReviewViewer.vue` and `src/components/reviews/ReviewNotice.vue` (`machine-unreachable`, `machine-auth-required`, `machine-host-key-unknown`, `machine-timeout`), keeping navigation usable
- [X] T047 [US1] Add the complete US1 DE+EN copy to `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`: Computers/Rechner, This computer/Dieser Computer, add/edit/remove, search this computer, unavailable repository, and next actions
- [X] T048 [US1] Run `cargo test --manifest-path src-tauri/Cargo.toml` for the new machines/sources tests and fix divergences until the parity test passes both sources against the same fixtures

**Checkpoint**: US1 is independently demoable: one combined list, machine labels, remote discovery, and read-only review with zero installation.

---

## Phase 4: User Story 2 — Agent changes appear on their own (Priority: P2)

**Goal**: On-screen rows and the open comparison refresh within 5 s (untracked files within 15 s); off-screen repositories use the adaptive sweep; everything pauses while hidden.

**Independent Test**: With the app visible, edit an already-modified tracked file on a machine; the row and open comparison update within 5 s without any user action, and the update preserves the selected file and scroll position.

### Tests for User Story 2

- [X] T049 [P] [US2] Add cadence unit tests in `src-tauri/src/monitor.rs` with an injected clock: 2 s priority lane, 15 s full/untracked lane, `max(measured × 60, 5 s)` sweep (5 s floor, grows past 45 s at 1,000 repositories and never clamps), pause on hidden, immediate resume on the first visible lease
- [X] T050 [P] [US2] Add store tests in `src/stores/__tests__/review-auto-refresh.test.ts` for an open comparison: a delta marks it stale, re-fetches comparison + selected preview, swaps atomically, and keeps the selected file and scroll position; a failed re-fetch leaves the stale marker
- [X] T051 [P] [US2] Add visibility tests in `src/stores/__tests__/visibility.test.ts`: a 300 ms debounce, a 10 s lease renewal while visible, `appVisible=false` stops the renewal lease, and `openRepoKey` is sent only when visible
- [X] T052 [P] [US2] Add an event-mapping test in `src/lib/__tests__/events.test.ts` asserting `AppEvent::ReposRefreshed` → Tauri `repos:refreshed` / SSE `repos-refreshed` and `AppEvent::MachineState` → `machine:state` / `machine-state`, and that delta application is idempotent

### Implementation for User Story 2

- [X] T053 [US2] Compute the bounded `contentToken` in the refresh/review scripts and parse it in `src-tauri/src/machines/protocol.rs`: `git diff --no-ext-diff --no-textconv HEAD | head -c 1 MiB | git hash-object --stdin`; keep it out of `stateToken` and emit it only for the open comparison (R6)
- [X] T054 [US2] Implement the monitor in `src-tauri/src/monitor.rs`: per-source priority lane (2 s tracked status for visible keys, 15 s full status), per-machine background sweep (`max(measured × 60, 5 s)`), batched `-uno` status per machine, and `checksSlowed` above 45 s
- [X] T055 [US2] Implement delta computation and `ReposRefreshed` emission in `src-tauri/src/monitor.rs`: changed rows only, a changed `contentToken` emits even with an unchanged `stateToken`, empty `updates` is a heartbeat, and at most one event per machine per 500 ms with same-key folding
- [X] T056 [US2] Implement `set_visibility` in `src-tauri/src/service.rs` using `VisibilityRegistry`: validate/cap keys, accept unknown clients silently, pause when no lease is fresh, and trigger an immediate full check on the first visible lease (FR-015)
- [X] T057 [US2] Add the `set_visibility` Tauri command in `src-tauri/src/commands/machine_commands.rs` and `POST /api/visibility` in `src-tauri/src/web.rs`
- [X] T058 [US2] Start the monitor on desktop and web startup in `src-tauri/src/main.rs` and `src-tauri/src/web.rs`, wake it on every machine mutation, and pause/resume from visibility leases
- [X] T059 [US2] Map the new events in the desktop emitter in `src-tauri/src/main.rs` and the SSE stream in `src-tauri/src/web.rs`; keep one subscription and one teardown per transport
- [X] T060 [US2] Extend `subscribeToEvents` in `src/lib/backend.ts` with `onReposRefreshed` and `onMachineState` for both Tauri and SSE; a malformed frame must never break the live view
- [X] T061 [US2] Apply live deltas in `src/stores/repoStore.ts`: replace the matching row's `state`/`isAccessible`/`stateToken`, fold `contentToken` into the open comparison, mark the open comparison stale, and never duplicate a row
- [X] T062 [US2] Implement visibility reporting from the UI: an `IntersectionObserver` over list rows in `src/components/RepoListTable.vue`, debounced 300 ms, plus `openRepoKey` from the review store and `document.visibilityState` with a 10 s lease renewal
- [X] T063 [US2] Implement atomic open-comparison refresh in `src/stores/repoStore.ts` and `src/components/ReviewViewer.vue`: mark stale, re-fetch the comparison and selected preview, swap together, and preserve file selection and scroll; never show mixed old/new content
- [X] T064 [US2] Make `LocalSource` participate in the same priority lane in `src-tauri/src/sources/local.rs` so local rows emit the same `ReposRefreshed` deltas (inotify stays the fast signal); FR-008 requires identical freshness behavior
- [X] T065 [US2] Add the US2 DE+EN copy to `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`: freshness window, "updated automatically", "this view is out of date", and the 15 s new-file window

**Checkpoint**: On-screen changes (including same-status content edits) and untracked files appear without a refresh; hidden windows stop checking; local and remote feel identical.

---

## Phase 5: User Story 3 — An unreachable machine never blocks the review (Priority: P3)

**Goal**: Show last-known rows as out of date, keep the rest of the app usable, retry quietly, and recover without restart.

**Independent Test**: Add a machine, make it unreachable; its rows show the last-seen time, local and other-machine rows keep working, the combined view renders within 2 s, and recovery happens without restarting or re-adding.

### Tests for User Story 3

- [X] T066 [P] [US3] Unit-test failure classification in `src-tauri/src/machines/connection.rs` from recorded stderr/exit data: `machine-unreachable`, `machine-timeout`, `machine-auth-required`, `machine-host-key-unknown`, `machine-git-missing`, `machine-folder-unreadable`, and the state each maps to
- [X] T067 [P] [US3] Unit-test the retry ladder and state transitions in `src-tauri/src/machines/mod.rs`: 2 min → 5 min → 10 min, reset on success, explicit check bypasses the ladder, `lastOkAt` survives failures, and `needsLogin` → `upToDate` on recovery
- [X] T068 [P] [US3] Add store/component tests in `src/stores/__tests__/machine-states.test.ts`: out-of-date rows keep the last known row state, other machines stay usable, the combined view renders without waiting, and recovery updates rows without re-adding (SC-004, US3-AC1/AC3/AC4)

### Implementation for User Story 3

- [X] T069 [US3] Implement machine state transitions and persistence in `src-tauri/src/machines/mod.rs` and `src-tauri/src/config.rs`: persist `lastState`/`lastReason` on transition and `lastCheckedAt` at most every 5 minutes; live `lastCheckedAt`/`nextRetryAt` travel via `MachineStateEvent` only
- [X] T070 [US3] Implement the backoff ladder in `src-tauri/src/monitor.rs`: failed machines retry at 2/5/10 minutes, success resets, `check_machine` and `refresh_all_repositories` bypass and reset it
- [X] T071 [US3] Implement per-check overall timeout handling in `src-tauri/src/machines/connection.rs` (20 s): expiry returns `machine-timeout`, marks the machine `outOfDate`, and never leaves a hanging request (FR-018)
- [X] T072 [US3] Make startup cache-first and non-blocking: `service::list_repositories` returns cached rows immediately, `initialize` in `src/stores/repoStore.ts` renders local cache + remote cache before checks, and no startup path waits on an unreachable machine (FR-004/SC-007)
- [X] T073 [US3] Map `needsLogin` to a no-prompt state in `src/components/MachinesModal.vue`, `src/components/MachineBadge.vue`, and `src/lib/machines.ts`: `machine-auth-required` and `machine-host-key-unknown` render "Sign-in needed / Anmeldung nötig" with the one-time `ssh <target>` action and never open an in-app prompt (FR-014)
- [X] T074 [US3] Finish `src/components/MachineBadge.vue` and the machine list for US3: up-to-date, last checked time, last successful time, retry countdown from `nextRetryAt`, and the "checks are slower" note when `checksSlowed` is true
- [X] T075 [US3] Keep row accessibility stable across a machine outage in `src/stores/repoStore.ts` and `src-tauri/src/service.rs`: a machine-level failure keeps `isAccessible` and the last row state, while a repository-level removal sets `isAccessible=false` with the next action
- [X] T076 [US3] Implement `check_machine` semantics in `src-tauri/src/service.rs`: one probe + one status check of cached rows outside the monitor cadence, never a command error for transport trouble, and wake the monitor afterwards
- [X] T077 [US3] Add the complete US3 DE+EN copy to `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`: not reachable, last checked, sign-in needed, host identity changed, Git missing, folder unreadable, and the slower-check statement; no `ssh`, exit code, or raw stderr outside the one-time action

**Checkpoint**: One dead machine degrades to labelled stale rows; the rest of the list, review, and actions stay usable; recovery needs no restart.

---

## Phase 6: User Story 4 — Acting on a remote repository is safe (Priority: P4)

**Goal**: Run existing guided actions on a remote repository only when its state matches what the user saw; refuse the whole group when any member changed; report unknown outcomes honestly.

**Independent Test**: Change a remote repository on the machine after the list was displayed, then trigger an action from the stale row: nothing is applied, the changed names are shown, and the row refreshes.

### Tests for User Story 4

- [X] T078 [P] [US4] Unit-test `stateToken` computation in `src-tauri/src/machines/protocol.rs`: HEAD + branch + `git ls-files -s -z` + porcelain `-uno -z`, stable across identical reads, changes on a staged edit or a branch switch, and works on an unborn branch
- [X] T079 [P] [US4] Unit-test guard validation and all-or-nothing refusal in `src-tauri/src/service.rs`: missing/duplicate/unknown guard keys rejected, empty token is a mismatch, one changed member refuses the whole group with `results = []` and every changed member named
- [X] T080 [P] [US4] Unit-test outcome mapping in `src-tauri/src/sources/remote.rs`: complete exit 0 → `success`, non-zero → `failed` with its friendly message, dropped/short stream after dispatch → `unknown` with `action-outcome-unknown`, followed by a re-read
- [X] T081 [P] [US4] Add frontend tests in `src/stores/__tests__/action-guard.test.ts`: callers send the row's `stateToken`, a refusal surfaces the changed names, an `unknown` outcome re-reads before re-offering, and no success toast is shown for `unknown`
- [X] T082 [P] [US4] Add a `SaveChangesModal` test in `src/components/__tests__/save-changes-rows.test.ts` (extend the existing file) that a remote row hides the AI *Suggest* action and shows the localized local-only hint, while a typed message still submits

### Implementation for User Story 4

- [X] T083 [US4] Emit and parse `stateToken` for every row in `status_batch`/`refresh` (`src-tauri/src/machines/scripts.rs`, `src-tauri/src/machines/protocol.rs`); empty before the first check, never written to `config.json`
- [X] T084 [US4] Add `ActionGuard { repoKey, stateToken }` DTOs and validation in `src-tauri/src/service.rs`: guards must cover every `repoPaths` entry exactly once; missing/duplicate/unknown → `action-guard-missing` / `action-guard-duplicate` / `repo-not-found` and nothing runs
- [X] T085 [US4] Add the static POSIX write scripts in `src-tauri/src/machines/scripts.rs` and `RemoteSource` action/commit methods in `src-tauri/src/sources/remote.rs` for fetch/pull/push/stash/stash_pop and commit; reads stay read-only and writes use the machine's own `git`
- [X] T086 [US4] Make `execute_group_action`, `switch_group_branch`, and `commit_repo_changes` guard-aware in `src-tauri/src/service.rs`: re-read every member's token first, validate all machines, run each member's action on its own machine, and return `{ results, refused }` with all-or-nothing semantics (FR-011)
- [X] T087 [US4] Implement the unknown-outcome rule in `src-tauri/src/sources/remote.rs` and `src-tauri/src/service.rs`: a complete frame is authoritative; a dropped/timeout/short frame after dispatch is `unknown`, immediately followed by a state re-read and a `ReposRefreshed` delta (FR-012)
- [X] T088 [US4] Add guard fields to the Tauri commands in `src-tauri/src/commands/git_commands.rs` and the axum request structs/handlers in `src-tauri/src/web.rs`; payloads always carry `outcome` and `errorCode`
- [X] T089 [US4] Update `src/lib/backend.ts` signatures for `executeGroupAction`, `switchGroupBranch`, and `commitRepoChanges` to carry guards/`expectedStateToken`, and update `src/types/domain.ts` with `ActionGuard` and the `{ results, refused }` response
- [X] T090 [US4] Update `src/stores/repoStore.ts` action callers to pass the displayed `stateToken` for every member, including a group spanning machines; refresh all members after a run
- [X] T091 [US4] Update `src/components/SaveChangesModal.vue`: remote rows show the normal message field without AI drafting, with the translated "suggestions are available for local computers only" hint (R13); typed save still sends `expectedStateToken`
- [X] T092 [US4] Surface refusals and unknown outcomes in `src/stores/repoStore.ts` and the relevant components: name the changed repositories, show "Nothing changed — {names} changed in the meantime", refresh automatically, and never report an unknown action as success
- [X] T093 [US4] Add the complete US4 DE+EN copy to `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`, and enforce bounded per-machine action concurrency (semaphore 4) with no lock held across `.await` in `src-tauri/src/service.rs`

**Checkpoint**: Remote writes are opt-in and guarded; a stale member refuses the whole group; a dropped connection reports unknown and re-reads.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Documentation, ADR alignment, and the full quality gate across all stories.

- [X] T094 [P] Add the machines section to `README.md`: add/search/freshness/failure states, browser-mode note that the server reaches machines (not the browser), and the zero-install requirement
- [X] T095 [P] Add the feature entry to `CHANGELOG.md` under `[Unreleased] / Added`, including the review auto-refresh behavior change and the no-credentials guarantee
- [X] T096 [P] Amend `_ai/technical_decisions/ADR__261129-1__remote-machines-over-ssh-polling.md` with the measured cadence (≈45–48 s at the 500-repository ceiling, growing beyond) and the two-lane monitor, then link the amendment from `specs/006-remote-machines/plan.md`
- [X] T097 [P] Audit every new string for DE+EN parity, plain language, and a named next action in `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts`; confirm no `ssh`/exit-code/raw-stderr jargon reaches the UI outside the documented one-time hint
- [X] T098 Run `cargo fmt --manifest-path src-tauri/Cargo.toml --check` and `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings`; fix all findings
- [X] T099 Run `cargo test --manifest-path src-tauri/Cargo.toml` including parity tests; fix failures and confirm the live test stays `#[ignore]` and gated on `REPOMAN_TEST_SSH_HOST`
- [X] T100 Run `pnpm typecheck` and `pnpm test`; fix failures and confirm the existing i18n key-parity and token-only styling guards still pass
- [X] T101 Execute `specs/006-remote-machines/quickstart.md` Scenarios 1–6 and record the results, including the read-only before/after check and the browser-mode path
- [X] T102 Measure the 500-repository machine behavior from `specs/006-remote-machines/quickstart.md` Scenario 5: idle CPU below 2 % of one core, delta-only responses of a few KB, one `ControlMaster` per machine, and the adaptive interval ≈45 s with `checksSlowed` above 500
- [X] T103 Perform the final security and scope audit in `specs/006-remote-machines/plan.md` against `.specify/memory/constitution.md`: no credentials in config/logs/UI, strict host-key checking, paths only over stdin, no Git library, no Tauri/axum business logic, atomic config writes, and no AI drafting for remote rows

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: can start immediately.
- **Foundational (Phase 2)**: depends on Setup and blocks every user story.
- **US1 (Phase 3)**: depends on Foundational; no dependency on US2–US4.
- **US2 (Phase 4)**: depends on Foundational and benefits from US1's `RemoteSource`/monitor data; the open-comparison refresh can be demoed with local rows alone.
- **US3 (Phase 5)**: depends on Foundational and US1's machine records; retry/state work is independent of US2.
- **US4 (Phase 6)**: depends on Foundational and US1 (remote rows) and uses the `stateToken` produced by the status reader; it does not require US2.
- **Polish (Phase 7)**: depends on all stories that ship.

### User Story Dependencies

- **US1 (P1)**: MVP. No dependency on other stories.
- **US2 (P2)**: can start after Foundational; reuses US1's remote reads in practice, but its cadence/visibility tests run without a live host.
- **US3 (P3)**: can start after Foundational; uses US1's machine records, independent of US2.
- **US4 (P4)**: can start after Foundational + US1; independent of US2/US3, though it uses the same `stateToken` path.

### Within Each User Story

- Tests first, then models/types, then services, then transports, then UI, then copy.
- Rust core behavior lands before thin Tauri/axum delegators.
- Contracts C1–C7 are the source of truth for request/response shapes.

### Parallel Opportunities

- Setup: T002 runs beside T001 (different files).
- Foundational: T003, T004, T006, T007, T008, T009, T011, T012, T013, T014, T015 are file-disjoint; T005 follows T004 and T010 follows T003 because they share a file.
- US1 tests T016–T022 are all parallel; within implementation, script tasks (T028/T029) and UI tasks (T039–T046) can be split across developers once T023–T027 land.
- US2 tests T049–T052 are parallel; T053 and T054 can split protocol vs monitor, then T060–T063 split UI/store.
- US3 tests T066–T068 are parallel; T069–T071 split state/backoff/timeouts, T073–T075 split UI/copy.
- US4 tests T078–T082 are parallel; T083/T084 split token vs guard, T085/T086 split scripts vs orchestration.
- Polish T094–T097 are parallel documentation/copy tasks.

---

## Parallel Example: User Story 1

```bash
# Launch all US1 tests together (different files):
Task: "Unit-test machine validation in src-tauri/src/machines/config.rs"
Task: "Unit-test connection splitter in src-tauri/src/machines/connection.rs"
Task: "Unit-test frame parser in src-tauri/src/machines/protocol.rs"
Task: "Build parity harness in src-tauri/src/sources/parity_tests.rs"
Task: "Add store tests in src/stores/__tests__/machines.test.ts"
Task: "Add component tests in src/components/__tests__/machines-modal.test.ts"

# After T023–T027, split implementation:
Task: "Write discovery script in src-tauri/src/machines/scripts.rs"
Task: "Write status/review scripts in src-tauri/src/machines/scripts.rs"
Task: "Build MachinesModal.vue"
Task: "Add machine column in RepoListTable.vue"
```

## Parallel Example: User Story 2

```bash
Task: "Add cadence tests in src-tauri/src/monitor.rs"
Task: "Add review auto-refresh tests in src/stores/__tests__/review-auto-refresh.test.ts"
Task: "Add visibility tests in src/stores/__tests__/visibility.test.ts"
Task: "Add event-mapping test"

# Then:
Task: "Implement delta emission in src-tauri/src/monitor.rs"
Task: "Implement set_visibility in src-tauri/src/service.rs"
Task: "Wire IntersectionObserver in src/components/RepoListTable.vue"
Task: "Implement atomic refresh in src/stores/repoStore.ts"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1: Setup.
2. Complete Phase 2: Foundational (critical — blocks everything).
3. Complete Phase 3: US1.
4. **STOP and VALIDATE**: add a machine, search it, review a file, and run the read-only before/after check from quickstart Scenario 1.
5. Deploy/demo the combined list as the MVP.

### Incremental Delivery

1. Setup + Foundational → identity, DTOs, and config compatibility pass.
2. US1 → combined list and remote review (MVP).
3. US2 → live refresh and hidden-window pause.
4. US3 → graceful unreachable-machine behavior.
5. US4 → guarded writes.
6. Polish → docs, ADR, and all gates.

### Parallel Team Strategy

1. Team completes Setup + Foundational together.
2. After Foundational:
   - Developer A: US1 backend (`machines/`, `sources/remote.rs`, service/transports).
   - Developer B: US1 frontend (store, modal, badge, table, filters).
   - Developer C: US2 monitor/cadence tests; later US3 state/retry.
3. US4 starts once US1's remote rows and tokens exist; it touches mostly `service.rs`, scripts, and action callers.

---

## Notes

- `[P]` means different files and no dependency on an incomplete task; do not parallelize two tasks that edit the same file.
- Every user story ends at a checkpoint that can be validated without a live SSH host, except the optional `#[ignore]` live test.
- Keep `stateToken` out of `config.json`; persist only `lastState`/`lastReason` on transitions and `lastCheckedAt` at most every 5 minutes.
- Contract rules that must be quoted into implementation: name 1–64 chars/folded-unique, target ≤512/no leading `-`, remote key `machine:path`, visible keys capped at 1,000, 30 s lease TTL, 2 s/15 s priority lanes, `max(measured × 60, 5 s)` sweep, 20 s check timeout, and 2/5/10 min retries.
- Commit after each task or logical group.
