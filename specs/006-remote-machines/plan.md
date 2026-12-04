# Implementation Plan: Repositories on Remote Machines

**Branch**: `006-remote-machines` | **Date**: 2026-12-03 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/006-remote-machines/spec.md`

**Decision record**: [ADR 261129-1](../../_ai/technical_decisions/ADR__261129-1__remote-machines-over-ssh-polling.md) —
one multiplexed SSH connection per machine, polled, no remote daemon. This plan
implements that decision and records the places where implementation detail
refines it (research R3, R5, R6, R7, R9). The ADR's approximate "~30 s" ceiling
is refined to the interval the 2 % success criterion implies (≈45 s at 500
repositories, growing beyond); the ADR should be amended when the feature lands.
See the [2026-12-03 amendment](../../_ai/technical_decisions/ADR__261129-1__remote-machines-over-ssh-polling.md#amendment-2026-12-03)
for the measured cadence and the two-lane monitor.

## Summary

Make RepoMan show, watch, and (with a guard) act on repositories that live on
other machines, in the **same list** as local repositories. A machine is a saved
connection target (an `~/.ssh/config` name, `user@host:port`, or a custom
connection command), not a service: nothing is installed on it, and no
credentials are stored. Repositories keep the existing read-only review path —
the same file list and before/after comparison — but the bytes come from the
machine, not the local disk.

Technical approach: a `RepositorySource` seam in the Rust core with a local and a
remote implementation. The local implementation keeps today's `GitRunner` and
inotify path; the remote implementation runs **one static POSIX shell script per
operation** over a multiplexed SSH master, streams raw Git output back, and
reuses the existing Rust parsers (`review/status.rs`, `review/text.rs`,
`review/saved.rs`). A background monitor owns the cadence: visible repositories
are checked every 2 s and an open comparison is refreshed within the 5 s window;
the off-screen sweep adapts to a measured 2 %-of-one-core budget, reaching
≈45 s at the 500-repository ceiling and slowing further beyond it. Both desktop
and web transports stay thin delegators, and live updates
ride the existing typed event bus (`repos-refreshed`, `machine-state`) instead of
new polling in the UI.

## Technical Context

**Language/Version**: Rust 2021, MSRV 1.80.0 (`src-tauri/Cargo.toml`) · TypeScript 5.5 + Vue 3.4 (`<script setup>`) + Pinia 2 — unchanged toolchain.

**Primary Dependencies**: existing backend `tokio` (process, sync, time), `serde`, `serde_json`, `uuid`, `axum`, `tauri`, `thiserror`; **no new Rust crates**. New *host* prerequisites: the OpenSSH client (`ssh`) on the computer running RepoMan, and `git` ≥ 2.15 plus a POSIX `sh`/`find` on each machine. Frontend: existing `@topdata-software-gmbh/ui-kit-web-vue3`, `lucide-vue-next`.

**Storage**: The existing atomic `config.json` gains `machines[]` (id, name, target, optional connect command, persisted last state, cached repository list). `scanPaths[]` gain an optional `machineId`; `groups[].repoPaths` may now contain remote keys. Every new field is `#[serde(default)]`, so existing configs load without a migration (SC-008). Live status, tokens, cadences, and connection handles stay in memory only.

**Testing**: `cargo test --manifest-path src-tauri/Cargo.toml` (unit tests for key parsing, config compatibility, script framing, cadence budget, guard/all-or-nothing, failure classification, and **local-vs-remote parity** by running the remote scripts through a local `sh` transport over the same `tempfile` Git fixtures) · `pnpm test` (store, filters, machine modal, badges, i18n parity) · `pnpm typecheck` · `cargo fmt --check` and `clippy -D warnings` per the constitution. A live-host test is `#[ignore]` and gated on `REPOMAN_TEST_SSH_HOST`.

**Target Platform**: Tauri v2 desktop window (Linux/macOS) and the same Vue build served by `repoman --web` (axum + SSE). Machines run Linux or macOS; Windows hosts and clients stay out of scope, as the product already is.

**Project Type**: Desktop application with an embedded web server; one shared Rust service, two thin transports.

**Performance Goals**: 95 % of changes on a viewed repository surface within 5 s without user action (SC-001); untracked files within 15 s (FR-009); combined view renders within 2 s with one machine unreachable (SC-004); a second machine's repositories are listed within 3 s on a typical office network (SC-007); the off-screen sweep stays under 2 % of one core at 500 repositories, and its status response is delta-only (at most a few KB per check; the request carries the bounded repository list) (SC-006).

**Constraints**: Zero installation on machines (FR-001/SC-002) · no passwords, keys, or tokens stored (FR-017) · review is strictly read-only, including no index stat-cache write (FR-010) · every Git call uses the machine's system `git` (Principle III) · no Tauri/axum business logic (Principle II) · every string DE+EN with a named next action (FR-019, Principle IV) · bounded concurrency, no lock across `.await`, atomic config writes (Principle V) · 500 repositories per machine is the supported ceiling; beyond it checks slow further and say so (FR-016) · paths may contain spaces and non-ASCII; paths containing newlines are unsupported and rejected with a stated reason · AI commit-message drafting stays local-only for this increment (R13); saving a remote repository still works with a typed message.

**Scale/Scope**: Typically 1–4 machines (design bound 10) with up to 500 repositories each. Scope: 1 new Rust module group (`machines/`, `sources/`, `monitor.rs`), ~10 new transport commands and the same number of HTTP routes, a machine DTO and identity scheme, 2 new typed events, 1 modal + 1 badge + 1 table column + 1 filter, and DE+EN copy. No new screen, no new navigation level (spec assumption).

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Against `.specify/memory/constitution.md` v1.0.0:

- **I. Spec-Driven Change**: **PASS** — the plan is produced from the accepted `specs/006-remote-machines/spec.md`; implementation follows plan → tasks.
- **II. One Core, Two Frontends**: **PASS** — every machine, discovery, polling, review, and action decision lives in `service.rs` + `machines/` + `sources/`. Tauri commands and axum handlers only resolve DTOs and delegate. The frontend reaches them solely through `src/lib/backend.ts`, and live updates are new `AppEvent` variants mapped to one Tauri event and one SSE event name each.
- **III. Git Only Through the System CLI**: **PASS** — local calls keep `GitRunner`; remote calls run the machine's own `git` via `ssh`. No Git library is added. `ssh` is a transport, not a Git implementation; the user's agent, credential helpers, and signing configuration keep working on both ends.
- **IV. Beginner-Friendly by Default**: **PASS** — new copy says *Rechner/Computer*, *zuletzt geprüft*, *nicht erreichbar*, *Anmeldung nötig*, and names the terminal command to run. No `ssh` jargon or exit codes reach the UI; stable error codes are mapped to DE+EN next actions. Raw commands stay inside the existing "What Git did" drawer (now prefixed with the machine name).
- **V. Bounded, Non-Destructive Action**: **PASS** — viewing issues only read-only Git (`--no-optional-locks`, `git hash-object` without `-w`, `git cat-file`, `git diff`, `git status`), never writes the index. Writes exist only in the user-initiated actions, are guarded by a state token re-read before execution, are all-or-nothing across a group, and report an unknown outcome on a dropped connection instead of success. Per-machine concurrency is bounded by a semaphore; the monitor is paused while the app is hidden; the config keeps its temp-file-rename write.
- **Security & Configuration Constraints**: **PASS** — no credential is stored; host-key checking stays strict (no silent accept); every remote path travels over stdin, never interpolated into a shell string; the target is a single `ssh` argv element; payloads and timeouts are bounded; the config change is additive and backward compatible.
- **Development Workflow & Quality Gates**: **PASS** — the plan adds unit, parity, and component tests including error paths, links the ADR instead of restating it, and schedules the `CHANGELOG.md` update with the behavior change.
- **Dependency justification** (`rust:dependencies`): **PASS** — zero new crates. Frame parsing reuses `tokio` I/O; the guard digest reuses the system Git (`git hash-object`) and `uuid`; no shell-quoting crate is needed because argv and stdin carry all user data.

**Gate result: PASS** (pre-research).

## Project Structure

### Documentation (this feature)

```text
specs/006-remote-machines/
├── plan.md              # This file
├── research.md          # Phase 0 output
├── data-model.md        # Phase 1 output
├── quickstart.md        # Phase 1 output
├── contracts/
│   ├── machine-config.md
│   ├── machine-repositories.md
│   ├── machine-events.md
│   └── remote-review-and-actions.md
└── tasks.md             # Phase 2 output (/speckit.tasks — NOT this command)
```

### Source Code (repository root)

```text
src-tauri/src/
├── machines/
│   ├── mod.rs           # NEW: MachineRegistry, MachineState, public machine API
│   ├── config.rs        # NEW: CRUD, name rules, rename/remove key rewrite, reports
│   ├── connection.rs    # NEW: multiplexed SSH master, timeout, failure classification
│   ├── discovery.rs     # NEW: user-triggered remote find + progress events
│   ├── scripts.rs       # NEW: static POSIX scripts (batch status, review, actions)
│   └── protocol.rs      # NEW: framed request/response sections + parsers
├── sources/
│   ├── mod.rs           # NEW: RepoKey, RepositorySource trait, SourceRegistry
│   ├── local.rs         # NEW: LocalSource over GitRunner/scanner/review
│   └── remote.rs        # NEW: RemoteSource over MachineConnection + protocol
├── monitor.rs           # NEW: cadence budget, visibility, retry ladder, priority lanes
├── service.rs           # MODIFY: resolve keys → sources; machine CRUD; visibility;
│                        #   discovery; guarded actions; list/review dispatch
├── models.rs            # MODIFY: Machine, MachineState, Repository.machine/stateToken,
│                        #   ScanPath.machineId, OperationResult.outcome
├── config.rs            # MODIFY: machines + defaults (no migration), atomic save unchanged
├── events.rs            # MODIFY: ReposRefreshed, MachineState variants
├── scanner.rs           # MODIFY: ScanProgressEvent.machine; key-aware inspect
├── git_runner.rs        # MODIFY: expose read-only helpers; key-aware local path
├── review.rs            # MODIFY: entry points accept keys; remote orchestration seam
├── commands/
│   ├── machine_commands.rs # NEW: thin #[tauri::command] delegators
│   └── git_commands.rs     # MODIFY: key + guard fields on action commands
├── main.rs              # MODIFY: register commands, start monitor, map new events
└── web.rs               # MODIFY: routes for machine commands, start monitor, SSE names

src/
├── types/domain.ts              # MODIFY: Machine, MachineState, RepoStatusUpdate,
│                                #   Repository.machine/stateToken, ScanPath.machineId,
│                                #   OperationResult.outcome, filter machine
├── lib/backend.ts               # MODIFY: machine commands, visibility lease, event handlers
├── lib/machines.ts              # NEW: key/label/state copy, retry countdown helpers
├── lib/repoFilters.ts           # MODIFY: machine filter + machine/name sort
├── stores/repoStore.ts          # MODIFY: machines slice, visibility + viewport reporting,
│                                #   live row updates, auto-refresh of the open comparison
├── components/
│   ├── MachinesModal.vue        # NEW: list/add/edit/remove, per-machine state + next action
│   ├── MachineBadge.vue         # NEW: machine name + state dot/label (local = "Computer")
│   ├── AddScanPathModal.vue     # MODIFY: optional machine selector
│   ├── Sidebar.vue              # MODIFY: machines entry + per-machine counts
│   ├── RepoListTable.vue        # MODIFY: machine column, viewport reporting hook
│   ├── AllReposPage.vue         # MODIFY: machine filter + machine/name sort
│   ├── Toolbar.vue              # MODIFY: refresh one machine / everything
│   ├── RepoTable.vue            # MODIFY: search includes machine name
│   ├── SaveChangesModal.vue     # MODIFY: no AI draft for remote rows; typed message only (R13)
│   └── reviews/…                # MODIFY: auto-refresh open comparison on a live change
└── lib/i18n/messages.{en,de}.ts # MODIFY: all new keys (typed parity)

CHANGELOG.md                     # MODIFY: feature entry, including the review auto-refresh change
README.md                        # MODIFY: machines section (add, search, freshness, failure states)
```

**Structure Decision**: Keep the existing single Rust service and Vue app; add
two domain modules (`machines/`, `sources/`) and one background `monitor.rs`
rather than a new crate or a second UI. `RepositorySource` is the seam the ADR
calls for, so local and remote behavior stay identical on screen and future
accelerators (an event-push helper) would slot in behind it.

## Phase 0 — Research

See [research.md](research.md). It resolves the identity scheme, cadence math,
zero-install discovery, the remote operation protocol, the guard token, failure
classification, backward compatibility, and the local/remote parity changes.
No NEEDS CLARIFICATION markers remain.

## Phase 1 — Design

See [data-model.md](data-model.md), [contracts/](contracts/), and
[quickstart.md](quickstart.md).

## Constitution Check (post-design)

Re-evaluated after the data model and contracts:

- **I–V**: still **PASS**. The design adds no business logic to transports, no
  Git library, no new user-facing string outside the dictionaries, and no
  unbounded loop or payload. The auto-refresh of the open comparison replaces
  004's "refresh on request" for visible repositories, as FR-007 requires; it is
  recorded in the changelog and the review contract.
- **Security**: the commands accept a machine id and a repository key, not a
  command line. Paths are validated (absolute, no NUL/newline) and sent over
  stdin; the custom connection command is parsed into argv locally and is the
  only user-supplied executable, which is the documented purpose of the field.
- **Quality gates**: parity tests between `LocalSource` and `RemoteSource`
  (scripts executed through a local `sh` transport) cover the most failure-prone
  seam without requiring a live host in CI.

**Gate result: PASS** (post-design).

## Complexity Tracking

| Violation / added complexity | Why needed | Simpler alternative rejected because |
|---|---|---|
| Remote Git calls bypass the local `GitRunner` helper | `GitRunner` is hard-wired to spawn a local `Command::new("git")` with a local `current_dir`; a remote repository has neither. Principle III's intent — drive the real system `git`, never a vendored library, and keep the user's agent/credentials/signing — is preserved on the machine. | Threading a process-executor trait through every `GitRunner` read (a larger, riskier refactor of 004's tested paths) or a daemon on the host (forbidden by the ADR). The `RepositorySource` seam isolates the difference, and parity tests pin both implementations to the same DTOs. |
| A second transport (SSH + framed scripts) in the core | The product forbids installing anything on the machine; SSH with the user's existing access is the only zero-install transport (ADR 261129-1) | A helper daemon (per-OS builds, installer, protocol versioning), SSHFS (stale FUSE caches, watchers miss remote edits, hangs), or a tunnel to `repoman --web` (service unit + version parity + still no worktree events) |
| Two review orchestrators (local + remote) over shared parsers | The existing review path is bound to `Path` and `GitRunner`; making every read generic in one change would touch all of 004's tested code | Threading a Git-backend trait through `review.rs`/`status.rs`/`saved.rs`/`image.rs` in the same step; the orchestrators are ~150 lines each and are pinned by parity tests |
| A background monitor with two cadence lanes | FR-007/FR-016 require both 5 s freshness and a bounded 2 % budget; a single cadence cannot satisfy both at 500 repositories | Frontend-only timers (stop when no tab is open, duplicate per transport, cannot be paused reliably, and cannot emit deltas when the window is hidden); one fixed interval (either violates freshness or the CPU budget) |
| Viewport-based visibility reporting (`IntersectionObserver`) | Only rows actually on screen earn the 2 s lane; a 500-row list must not all be treated as viewed | Polling the whole filtered list at 2 s (busts SC-006); no visibility distinction (busts SC-001) |
