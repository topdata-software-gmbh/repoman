# Implementation Plan: Commit History Timeline

**Branch**: `007-history-timeline` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/007-history-timeline/spec.md`

**Decision record**: [ADR 261217-1](../../_ai/technical_decisions/ADR__261217-1__scoped-commit-history-reusing-review-viewer.md) —
one scoped history query, a flat chronological timeline, and a master-detail
workspace that reuses the existing read-only review body and saved-state
comparison. This plan implements that decision; research R3 and R5 refine the
pagination cursor and workspace-shell details without changing the ADR's
scope or read-only guarantees.

## Summary

Bring a `gll`-style **History** view into RepoMan for three scopes: one
repository, one curated group, or all discovered repositories. One read-only
service query resolves the scope to repository identities, asks each occupied
local/remote source for a bounded page of commits from the checked-out history,
and returns one flat newest-first timeline with per-source progress cursors,
partial-failure statuses, and 50 entries per page by default. **Load more**
appends older entries using per-repository keyset cursors anchored at each
source's first-page `HEAD`, so uneven histories and newly arriving commits do
not duplicate or skip rows.

The UI is one master-detail workspace with a flat commit list on the left and a
detail pane on the right. Selecting a row requests the existing saved-state
comparison (`review_project` / `review_file` with `mode: save` and
`commitHash`), so root commits, first-parent merge comparisons, file statuses,
previews, bounds, notices, and display modes come from the existing viewer. The
presentational body of `ReviewViewer.vue` is extracted into a shared
`ReviewContent.vue` component used by both the modal and the History workspace.
Entry points are added without changing existing review flows: a **History**
row action on `RepoListTable`, a **History** action per group in the sidebar, and
a top-level **History** sidebar entry. All strings are DE+EN, the workspace is
keyboard/screen-reader operable, and no repository, index, config, or persisted
state is modified.

## Technical Context

**Language/Version**: Rust 2021, MSRV 1.80.0 (`src-tauri/Cargo.toml`) · TypeScript 5.5 + Vue 3.4 (`<script setup lang="ts">`) + Pinia 2 — unchanged toolchain.

**Primary Dependencies**: existing backend `tokio` (process, sync, time, `JoinSet`/tasks), `serde`, `serde_json`, `uuid`, `async-trait`, `thiserror`, `axum`, `tauri`; **no new Rust crates**. Existing static POSIX-script + SSH-multiplexed transport for remote repositories; **no new software or credentials on remote machines**. Frontend: existing `@topdata-software-gmbh/ui-kit-web-vue3`, `@topdata-software-gmbh/design-tokens`, `lucide-vue-next`; **no new npm dependencies**.

**Storage**: No new persisted data. `config.json` keeps its existing schema and atomic-write behavior; history is read on demand from repositories through the system `git` binary. Scope, group filter, selection, loaded pages, cursors, comparison/preview caches, stale state, and scroll restoration are session-only in the frontend store.

**Testing**: `cargo test --manifest-path src-tauri/Cargo.toml` (unit tests for history DTO parsing, scope resolution/dedupe/filtering, deterministic ordering, keyset/anchor pagination, unborn/root/merge/shallow/empty-subject cases, timeout/partial-failure isolation, read-only assertions, local-vs-remote parity through `LocalShTransport`, and saved-review merge/root regression tests) · `pnpm test` (Vitest for history helper formatting/disambiguation/empty states, `historyStore` session/scoping/paging/stale/refresh behavior, workspace/list/detail component behavior, keyboard/focus/ARIA, i18n key parity, and unchanged `ReviewViewer` regressions) · `pnpm typecheck` · `cargo fmt --check` · `cargo clippy --all-targets --all-features -- -D warnings`.

**Target Platform**: Tauri v2 desktop window (Linux/macOS) and the same Vue build served by `repoman --web` (axum + SSE). Remote repositories live on Linux/macOS machines reachable with the user's existing SSH access; Windows hosts and clients stay out of scope as in 006.

**Project Type**: Desktop application with an embedded web server; one shared Rust service and two thin transports (Tauri commands + axum routes).

**Performance Goals**: SC-001 — local repository first page visible within 2 s; group/all scopes with local and reachable machines within 5 s including a partial-results notice when a source is slow/unreachable. SC-002 — selecting a commit shows its changed files/comparison within 2 s for in-bounds changes. Initial page size 50 entries; bounded fan-out (per-source fetch limit `pageSize + 1`, bounded concurrency, overall collection deadline under 5 s); history depth has no hard cap.

**Constraints**: Strictly read-only Git (`git log`, `rev-parse`, and the existing review read path only; no index writes, no `--no-locks` violations, no branch/ref/working-tree changes) · all Git through the system CLI (`GitRunner` locally, machine `git` through the static remote script; no Git library) · one core with thin transports · no new persisted metadata or external group registry · every user-facing string in DE+EN with a next action in empty/loading/stale/partial/unavailable states · commit subject/author are user content and are never translated · WCAG 2.1 AA within the workspace · bounded concurrency/payload/timeouts and no lock across `.await` · session-only history state · existing review flows unchanged.

**Scale/Scope**: Typical workspaces have 1–4 machines and up to hundreds of repositories; design bound 500 repositories per machine from 006. The first page fetches at most `pageSize + 1` commits per repository in scope under bounded concurrency and a collection deadline; deeper history loads only on explicit **Load more**. One new Rust domain module (`history.rs`), one source-trait method, one static remote script, one service query, one Tauri command / HTTP route, one shared review content component, one history workspace (list + detail), one session-only Pinia history store, three entry points, and DE+EN copy.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

Against `.specify/memory/constitution.md` v1.0.0:

- **I. Spec-Driven Change**: **PASS** — this plan is produced from the accepted `specs/007-history-timeline/spec.md` and the accepted ADR 261217-1; implementation follows plan → tasks.
- **II. One Core, Two Frontends**: **PASS** — scope resolution, repository fan-out, ordering, pagination/cursors, timeout/partial-failure handling, and the review comparison handoff live in `service.rs` + `history.rs` + `sources/`. The Tauri command and axum handler are thin delegators; the frontend reaches the new query only through `src/lib/backend.ts`; DTOs are typed and camelCase like existing commands. History reuses the existing `review_project` / `review_file` contract instead of adding a second diff engine, and stale signaling reuses the existing typed event bus (`repo:fs-changed` / `repos:refreshed`) rather than a new ad-hoc channel.
- **III. Git Only Through the System CLI**: **PASS** — local history uses new read-only `GitRunner` helpers invoking the system `git`; remote history uses a new statically assembled POSIX script in `machines/scripts.rs` running the machine's own `git` over the existing transport. No libgit2/git2-rs or vendored Git is introduced; the user's Git configuration, SSH agent, and signing setup stay untouched.
- **IV. Beginner-Friendly by Default**: **PASS** — all new labels, states, notices, and actions live in `src/lib/i18n/messages.{en,de}.ts`; commit subject/author are raw user content. Plain-language defaults apply ("History/Verlauf", "saves", "compare"), technical detail (short hash) is muted and secondary, and every empty/loading/stale/partial/unavailable state names the next action. The workspace is announced in DE+EN with locale-aware relative/exact time formatting.
- **V. Bounded, Non-Destructive Action**: **PASS** — history queries are read-only and never write repositories, index, refs, reflog, config, or persisted metadata. Fan-out is bounded by concurrency and an overall deadline; each request fetches at most `pageSize + 1` per repository; no lock is held across `.await`; tasks are cancelled on timeout; the first page is 50 entries and older history loads only on explicit user action. No destructive action is offered in the workspace.
- **Security & Configuration Constraints**: **PASS** — no credentials are introduced or stored; remote repository paths travel over stdin into a constant script, never interpolated into shell code; cursor hashes/timestamps and page sizes are validated/clamped; payloads and output are bounded; `config.json` format is unchanged with no migration.
- **Development Workflow & Quality Gates**: **PASS** — the plan includes unit, parity, read-only, component, store, accessibility, and regression tests covering error/edge paths; ADR 261217-1 is linked rather than restated; `CHANGELOG.md` is updated in the same change; the existing 004 review flows keep their tests and receive the extracted content component without behavior changes.

**Gate result: PASS** (pre-research).

## Project Structure

### Documentation (this feature)

```text
specs/007-history-timeline/
├── plan.md              # This file
├── research.md          # Phase 0 output
├── data-model.md        # Phase 1 output
├── quickstart.md        # Phase 1 validation guide
├── contracts/
│   ├── history-query.md     # Backend command/HTTP/source query, paging, failure model
│   └── history-workspace.md # UI workspace, entry points, review reuse, a11y/i18n contract
└── tasks.md             # Phase 2 output (/speckit.tasks — NOT created by this command)
```

### Source Code (repository root)

```text
src-tauri/src/
├── history.rs               # NEW: history DTOs, source log parser, scope/order/cursor/page helpers + tests
├── git_runner.rs            # MODIFY: read-only history log helper (anchor/cursor/limit) through system git
├── machines/
│   └── scripts.rs           # MODIFY: constant POSIX history script (meta/state/anchor/commits/done)
├── sources/
│   ├── mod.rs               # MODIFY: RepositorySource::history_page + shared history types/errors
│   ├── local.rs             # MODIFY: LocalSource history implementation over GitRunner
│   ├── remote.rs            # MODIFY: RemoteSource history implementation over framed script
│   └── parity_tests.rs      # MODIFY: local/remote history DTO parity + read-only proof + paging fixtures
├── service.rs               # MODIFY: query_history orchestration: scope resolution, fan-out bounds,
│                            #   deadlines, partial failures, merge/sort/page/cursor advancement
├── commands/
│   └── git_commands.rs      # MODIFY: thin #[tauri::command] query_history delegator (alongside review commands)
├── web.rs                   # MODIFY: POST /api/repositories/history thin handler
├── main.rs                  # MODIFY: register query_history command
└── review/
    └── saved.rs             # VERIFY/TEST: first-parent merge + root empty-tree comparison via commitHash

src/
├── types/domain.ts               # MODIFY: HistoryScope, HistoryRequest/Page, HistoryEntry, HistorySource,
│                                 #   HistoryCursor, HistorySourceStatus, HistoryContinuation
├── lib/
│   ├── backend.ts                # MODIFY: backend.queryHistory(history request) for Tauri + HTTP
│   ├── history.ts                # NEW: relative/exact time formatting, short hash/copy helpers,
│   │                             #   display-name collision disambiguation, empty/partial state derivations
│   └── i18n/messages.{en,de}.ts  # MODIFY: all DE+EN history copy (typed key parity)
├── stores/
│   └── historyStore.ts           # NEW: session-only history workspace state/actions (open/scope/filter/
│                                 #   select/loadMore/refresh/stale/detail cache/close)
├── components/
│   ├── HistoryWorkspace.vue      # NEW: master-detail workspace shell, scope switcher/filter chips,
│   │                             #   keyboard/Escape/close/focus restoration, notices
│   ├── history/
│   │   ├── HistoryList.vue       # NEW: flat newest-first table, columns, selection, copy hash, merge mark
│   │   └── HistoryDetailPane.vue # NEW: selected commit header, merge/root explanation, mounts ReviewContent
│   ├── reviews/
│   │   └── ReviewContent.vue     # NEW: extracted presentational review body shared by modal + history
│   ├── ReviewViewer.vue          # MODIFY: mount ReviewContent; keep existing header/nav/stale/footer behavior
│   ├── RepoListTable.vue         # MODIFY: History row action in group and all-repos tables
│   ├── Sidebar.vue               # MODIFY: top-level History navigation entry + per-group History action
│   └── App.vue                   # MODIFY: mount HistoryWorkspace; wire live-change stale marker
└── lib/__tests__/history.test.ts, stores/__tests__/history-store.test.ts,
    components/__tests__/history-*.test.ts, components/__tests__/review-viewer.test.ts (existing regression)

CHANGELOG.md                  # MODIFY: user-visible History feature entry
README.md                     # MODIFY: feature overview + HTTP API table row for history route
```

**Structure Decision**: Keep the existing single Rust service and Vue app. Add
one small domain module (`history.rs`) with DTOs and pure ordering/pagination
helpers, extend the existing `RepositorySource` seam with one read-only method,
and add one service query used by both transports. On the frontend, keep
History state in a dedicated session-only Pinia store and reuse the existing
review body via `ReviewContent.vue`; do not fold history entries into the
existing review session or add a second diff renderer. No new crate, package,
persisted schema, or remote component is introduced.

## Phase 0 — Research

See [research.md](research.md). It resolves all technical decisions:
scope resolution and the discovered-repository snapshot (R1), per-repository
anchored keyset pagination and deterministic ordering (R2), service/transport
boundaries (R3), remote script/parity/read-only proof (R4), review comparison
reuse and extraction without regression (R5), bounded concurrency/timeouts and
partial failures (R6), stale detection and refresh reconciliation (R7),
repository display-name collision rules and empty states (R8), bilingual copy
and relative/exact time (R9), keyboard/screen-reader/focus/narrow layout (R10),
and frontend session/store/test architecture (R11). No NEEDS CLARIFICATION
markers remain.

## Phase 1 — Design

See [data-model.md](data-model.md), [contracts/history-query.md](contracts/history-query.md),
[contracts/history-workspace.md](contracts/history-workspace.md), and
[quickstart.md](quickstart.md).

## Constitution Check (post-design)

Re-evaluated after the data model, contracts, and quickstart:

- **I. Spec-Driven Change**: **PASS** — every FR/SC from `spec.md` maps to a
  query contract rule, data-model entity/transition, or workspace contract
  behavior; no feature behavior is deferred.
- **II. One Core, Two Frontends**: **PASS** — scope resolution, sorting, paging,
  timeout, and partial-failure policy stay in Rust service/history/source code;
  Tauri and axum only deserialize and delegate; the frontend calls only
  `backend.queryHistory` plus the existing `reviewProject`/`reviewFile`
  commands. History session state is presentation state, not repository logic.
- **III. Git Only Through the System CLI**: **PASS** — local history uses
  `GitRunner` and the system `git`; remote history uses the existing
  multiplexed SSH transport with a static POSIX script invoking the machine's
  `git`. No library, daemon, or new remote dependency is added.
- **IV. Beginner-Friendly by Default**: **PASS** — all labels/notices/actions
  are dictionary-backed DE+EN; raw subjects/authors are untouched; states name
  next actions; short hashes stay secondary and copy is optional.
- **V. Bounded, Non-Destructive Action**: **PASS** — read-only commands only,
  bounded fan-out and deadlines, fixed default page size with explicit Load
  more, no writes to repositories/config, no lock across await, and no
  destructive affordance. Query expiry/cancellation is explicit and reported as
  a partial-results notice.
- **Security & Configuration Constraints**: **PASS** — no secrets, static
  remote script with stdin data, validated keys/hashes/limits, no config change.
- **Development Workflow & Quality Gates**: **PASS** — contracts define test
  obligations (parity, read-only before/after, pagination edge cases, merge/root
  comparison, keyboard/ARIA, i18n parity, existing review regressions);
  CHANGELOG/README updates are part of the change.

**Gate result: PASS** (post-design).

## Complexity Tracking

| Added complexity / violation | Why needed | Simpler alternative rejected because |
|---|---|---|
| Extracting `ReviewContent.vue` from `ReviewViewer.vue` | One read-only change-viewer body must be mounted by both the existing modal and the new workspace without duplicating notices, bounds, images, and display modes (FR-010, ADR 261217-1 §3). | Duplicating the review rendering in a History detail component would drift from the viewer's bounds, labels, binary/image/whitespace handling, and accessibility; stacking the modal over a drawer was rejected by the ADR for focus/Escape conflicts. |
| Per-repository anchored keyset pagination (cursors + `pageSize + 1` fan-out + merge/sort) instead of one global offset or timestamp cut | Multi-repository histories have uneven depths and new commits can arrive while reading; FR-013/SC-006 demand zero duplicates/skips and no auto-insertion. | A single global timestamp cursor can duplicate or skip same-second commits and sparse repositories; a global `--skip` offset shifts when new commits arrive. Anchoring each source at its first-page `HEAD` and using exclusive `(timestamp, hash)` boundaries keeps pages stable and bounded. |
| New remote history script and source method | History must work identically on remote repositories with no new software or credentials (FR-020, 006 constraints). | Local-only history or a remote daemon violates FR-020/006; a new protocol endpoint duplicates the existing framed-script transport. The static script reuses the same parser and has parity/read-only tests. |
| Dedicated session-only `historyStore` separate from the review session | History has its own scope, filters, loaded pages, cursors, selection, comparison cache, and stale/refresh reconciliation; sharing the modal review session would mix lifecycles and risk regressing 004 flows (FR-022). | Extending the existing `reviewOpen/reviewProjects/reviewComparisons` session with history fields couples two workspaces and makes closing/navigating one affect the other. A small dedicated store keeps state isolated and testable, with no persistence. |
| Overall collection deadline plus per-source timeout on the query fan-out | SC-001/FR-014 require first results within 2–5 s and partial results when a source is slow/unreachable, never an indefinite wait. | Awaiting every source with only the existing 20 s transport timeout would miss the 5 s target and let one unreachable machine stall the whole timeline; unbounded fan-out would violate Principle V. |
