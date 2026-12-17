---

description: "Task list for Commit History Timeline implementation"
---

# Tasks: Commit History Timeline

**Input**: Design documents from `/specs/007-history-timeline/`

**Prerequisites**: plan.md (required), spec.md (required for user stories), research.md, data-model.md, contracts/history-query.md, contracts/history-workspace.md, quickstart.md

**Tests**: Included — the plan, contracts (C9/C10), and constitution require tests for every story, edge/error path, parity, read-only proof, accessibility, and regression.

**Organization**: Tasks are grouped by user story so each story can be implemented and verified independently after the shared foundation.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1, US2, US3, US4)
- Include exact file paths in descriptions

## Path Conventions

- Rust backend: `src-tauri/src/` with inline unit/fixture tests in the owning module and parity tests in `src-tauri/src/sources/parity_tests.rs`
- Vue/TypeScript frontend: `src/` with tests in `src/lib/__tests__/`, `src/stores/__tests__/`, and `src/components/__tests__/`
- Feature docs/contracts: `specs/007-history-timeline/`

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify the baseline and add the new Rust module entry point.

- [X] T001 Run the existing baseline gates (`cargo test --manifest-path src-tauri/Cargo.toml`, `pnpm test`, `pnpm typecheck`) and record that `src-tauri/Cargo.toml` and `package.json` need no new Rust crates or npm dependencies
- [X] T002 Add `pub mod history;` to `src-tauri/src/main.rs` and create `src-tauri/src/history.rs` with a module doc comment stating it owns read-only history DTOs, parser, and pure scope/order/cursor helpers

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Shared backend query, local/remote sources, transports, typed frontend contract, and parity/read-only proof required by all four user stories.

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [X] T003 Implement all camelCase history DTOs in `src-tauri/src/history.rs`: `HistoryScope` (`kind: repo|group|all`, `repoKey`, `groupId`), `HistoryRepositoryRef`/`HistorySource` (`key`, `name`, `parentName`, `path`, `machine`), `HistorySourceStatus` (`state: ok|empty|unavailable`, `errorCode`), `HistoryEntry` (`repoKey`, `repoName`, `machine`, `hash`, `shortHash`, `message`, `author`, `timestamp`, `isMerge`, `isRoot`), `HistoryCursor` (`anchor`, `lastTimestamp`, `lastHash`), `HistorySourceCursor`, `HistoryContinuation`, `HistoryRequest` (`scope`, `groupFilterIds` default `[]`, `repositories` default `[]`, `continuation`, `pageSize` default 50 clamped to `1..=200`), and `HistoryPage`; enforce command errors `path-unsupported`, `group-not-found`, and `history-cursor-invalid` (hex hash 7–64 chars, positive timestamp, `lastTimestamp`/`lastHash` paired) with serde round-trip/validation unit tests in `src-tauri/src/history.rs`
- [X] T004 Implement the shared Git-log parser in `src-tauri/src/history.rs` for full hash (`%H`), short hash (`%h`, fallback `hash.slice(0,7)`), raw subject (`%s`, may be empty/unicode), author (`%an`), committer Unix timestamp (`%ct`), and parent count (`%P`), deriving `isMerge = parentCount > 1` and `isRoot = parentCount == 0`; reject/skip malformed records without fabricating entries; add unit tests for unicode, empty subject, root, merge, tabs/spaces, and malformed records
- [X] T005 Implement pure helpers and unit tests in `src-tauri/src/history.rs` for source descriptor derivation (`name` last non-empty path segment, `parentName` last parent segment or `null`, `path` absolute path without `machine:` prefix, `machine` name or `null`), scope resolution (repo exact; group current `repoPaths` deduped/key-sorted and missing group → `group-not-found`; all deduped/key-sorted snapshot, group filter union of current `repoPaths` intersected with snapshot, unknown filter id → `group-not-found`, overlaps deduped), total ordering `timestamp DESC, hash ASC, repoKey ASC`, merge/dedupe by `(repoKey, hash)`, page slicing with `hasMore = merged.len() > pageSize`, and cursor advancement (contributed sources advance to last consumed `(timestamp, hash)`, zero-consumed sources keep previous cursor, `empty`/`unavailable` sources emit no cursor)
- [X] T006 [P] Implement read-only history helpers in `src-tauri/src/git_runner.rs` invoking only the system `git` binary with `GIT_OPTIONAL_LOCKS=0`: resolve checked-out `HEAD` anchor (unborn branch returns `Ok` empty chunk), log reachable commits from the fixed anchor with exclusive `(lastTimestamp DESC, lastHash ASC)` keyset boundary and `limit + 1` cap, detached HEAD/worktree uses `HEAD`, shallow repo yields only available commits; add local fixture unit tests for unborn, root, merge, detached HEAD, shallow, same-second ties, empty subject, and boundary filtering without writing refs/index/working tree
- [X] T007 [P] Add static POSIX `history_script()` in `src-tauri/src/machines/scripts.rs` using the existing `PREAMBLE` framing (`@@meta`, `@@state`/`@@anchor`/`@@commits`/`@@error`, `@@done`) and stdin lines `<repo path>\n<anchor or ->\n<lastTimestamp or ->\n<lastHash or ->\n<limit>`; verify repo, handle unborn (`state=unborn`), reject unresolvable explicit anchor with `history-changed`, run read-only `git log` against the anchor with timestamp/hash boundary filtering and `limit + 1` cap, never interpolate user data into shell source, and add script unit tests for framing, no path interpolation, validation, and error codes in `src-tauri/src/machines/scripts.rs`
- [X] T008 [P] Add `RepositorySource::history_page(&self, key: &RepoKey, cursor: Option<&HistoryCursor>, limit: usize) -> Result<HistorySourceChunk, SourceError>` plus shared `HistorySourceChunk` and source-error-to-stable-code mapping (`not-a-repository`, `machine-unreachable`, `machine-auth-required`, `machine-host-key-unknown`, `machine-timeout`, `machine-git-missing`, `machine-folder-unreadable`, `history-changed`, `history-timeout`) in `src-tauri/src/sources/mod.rs`
- [X] T009 [P] Implement `LocalSource::history_page` in `src-tauri/src/sources/local.rs` over the new read-only `GitRunner` helpers, returning the resolved anchor, commit records, or `empty` chunk for unborn branches; add local source fixture tests for paging boundaries and unborn/root/merge behavior
- [X] T010 [P] Implement `RemoteSource::history_page` in `src-tauri/src/sources/remote.rs` over the framed static script and shared parser from `history.rs`, sending path/anchor/cursor/limit over stdin and mapping `@@meta`/`@@state`/`@@error`/`@@anchor`/`@@commits`/`@@done` to `HistorySourceChunk` or stable `SourceError` codes; add remote parsing/error tests
- [X] T011 Implement `service::query_history(config, registry, request) -> Result<HistoryPage, String>` in `src-tauri/src/service.rs`: resolve scope or use frozen continuation sources/cursors, fan out with semaphore `HISTORY_CONCURRENCY = 8` (remote per-machine ≤ existing 4), fetch `pageSize + 1` per source, enforce per-source timeout `HISTORY_SOURCE_TIMEOUT = 4 s` and overall collection deadline `HISTORY_COLLECT_DEADLINE = 4.5 s` with task cancellation, convert each failure/timeout to `HistorySourceStatus { state: "unavailable", errorCode }` without failing the page, mark unborn sources `empty`, merge/sort/dedupe/slice/cursors, and expose injectable limits for tests; add service unit tests for partial failure isolation, deadline/timeout with synthetic slow source, `empty`/`unavailable` statuses, no config/repo writes, and no lock held across `.await`
- [X] T012 [P] Extend `src-tauri/src/sources/parity_tests.rs` with local-vs-remote history parity through `LocalShTransport` on the same tempfile fixtures (anchors, chunks/entries, statuses, same-timestamp clusters, root/merge, empty subject, multi-page walk) and before/after read-only assertions on `git status --porcelain=v1`, `git rev-parse HEAD`, and `.git` mtime
- [X] T013 [P] Add thin `#[tauri::command] query_history(request: HistoryRequest) -> Result<HistoryPage, String>` delegating to `service::query_history` in `src-tauri/src/commands/git_commands.rs` and register it in `src-tauri/src/main.rs`
- [X] T014 [P] Add thin `POST /api/repositories/history` JSON handler in `src-tauri/src/web.rs` behind the existing `require_token` middleware, delegating to `service::query_history` and returning `200 HistoryPage` or `400` stable command error strings
- [X] T015 [P] Add TypeScript history DTO types in `src/types/domain.ts`: `HistoryScope`, `HistoryRepositoryRef`/`HistorySource`, `HistorySourceStatus`, `HistoryEntry`, `HistoryCursor`, `HistorySourceCursor`, `HistoryContinuation`, `HistoryRequest`, and `HistoryPage` matching the camelCase Rust shapes
- [X] T016 Add `backend.queryHistory(request: HistoryRequest): Promise<HistoryPage>` to `src/lib/backend.ts` choosing Tauri `invoke('query_history', { request })` or HTTP `POST /api/repositories/history` with the existing auth/token handling; no component calls `invoke`/`fetch` directly

**Checkpoint**: Foundation ready — all scopes/transports compile, history query works locally and remotely, parity/read-only tests pass, and user story work can begin.

---

## Phase 3: User Story 1 — Browse and inspect one repository's history (Priority: P1) 🎯 MVP

**Goal**: Open History from a repository row, browse a flat newest-first commit list, select commits to view changed files/comparison in the same workspace via the shared review content, and close without modifying anything.

**Independent Test**: On a repository with several commits including a merge and a root commit, open History from its row, verify the newest-first list and columns (no repository column), select two entries and confirm the detail updates with each commit's files/comparison, verify merge/root handling and unavailable commit notice, close, and confirm repository state is unchanged.

### Tests for User Story 1 ⚠️

> **NOTE: Write these tests FIRST and ensure they FAIL before implementation.**

- [X] T017 [P] [US1] Add saved-review explicit `commitHash` regression tests in `src-tauri/src/review/saved.rs` proving merge commit base = first parent, root commit base = empty tree with files shown as new, and vanished commit returns the existing `save-not-found` unavailable result
- [X] T018 [P] [US1] Add helper tests in `src/lib/__tests__/history.test.ts` for locale-aware relative/exact time formatting in DE/EN with a fixed clock, short-hash fallback, empty-subject placeholder, `entryKey(repoKey, hash)` stability, and copy-hash fallback
- [X] T019 [P] [US1] Add store tests in `src/stores/__tests__/history-store.test.ts` for opening repo scope, loading entries/sources, selecting an entry and caching comparison/preview per entry key/file, request-id guards for out-of-order detail responses, merge/root detail requests using `mode: "save"` + `commitHash`, close clearing the session, and no writes to `localStorage`/config
- [X] T020 [P] [US1] Add shared-content tests in `src/components/__tests__/review-content.test.ts` and extend `src/components/__tests__/review-viewer.test.ts` regression coverage for loading/unavailable/unreadable/empty/ready states, file selection, image/binary/text previews, notices, display-mode switch, and unchanged modal header/nav/stale/refresh/footer behavior
- [X] T021 [P] [US1] Add `HistoryList` single-repo tests in `src/components/__tests__/history-list.test.ts` for newest-first rows, message/author/relative time/exact timestamp on hover-focus, muted copyable short hash, repository column hidden in repo scope, merge mark, empty-subject placeholder, and click selection highlight
- [X] T022 [P] [US1] Add `HistoryDetailPane` tests in `src/components/__tests__/history-detail.test.ts` for commit header context, merge/root plain-language explanations, mounting shared `ReviewContent`, loading state, and unavailable/empty-commit detail states while the list remains usable
- [X] T023 [P] [US1] Add `HistoryWorkspace`/entry tests in `src/components/__tests__/history-workspace.test.ts` for opening History from a repository row in both group and all-repos tables, repo scope header naming the repository, master-detail update on selection, close behavior, and no stacked modal

### Implementation for User Story 1

- [X] T024 [P] [US1] Extract the presentational review body from `src/components/ReviewViewer.vue` into `src/components/reviews/ReviewContent.vue` with props `comparison`, `preview`, `selectedPath`, `displayMode`, `loadingProject`, `loadingFile`, and optional empty-state title/text slots; emits `select-file` and `update:display-mode`; move loading/unavailable/unreadable/empty/ready states, `ReviewFileList`, image/binary/text previews, notices, bounds, and display-mode switch; refactor `src/components/ReviewViewer.vue` to mount `ReviewContent` while keeping its modal header, project navigation, stale banner, refresh, footer, and store calls unchanged
- [X] T025 [P] [US1] Implement `src/lib/history.ts` helpers for `Intl.RelativeTimeFormat`/`Intl.DateTimeFormat` in active `de`/`en` locale, short-hash fallback `hash.slice(0,7)`, localized empty-subject placeholder derivation, copy-hash helper, and stable `entryKey(repoKey, hash)` (`repoKey + "\0" + hash`)
- [X] T026 [US1] Implement the session-only Pinia store in `src/stores/historyStore.ts` with `open`/`close`, `originRepoKey`, `scope`, `catalogKeys`, `sources` map, `entries`, `cursors`, `hasMore`, `loadedPages`, `selectedEntryKey`, `selectedFileByEntry`, `comparisons`, `previews`, `displayMode`, loading flags, `stale`, `historyChanged`, `listError`, `copyFeedback`, and request-id counters; call `backend.queryHistory` for lists and existing `backend.reviewProject`/`backend.reviewFile` with `mode: "save"` + `commitHash` for detail; reset all state on close and never persist
- [X] T027 [P] [US1] Implement `src/components/history/HistoryList.vue` flat newest-first table with Message (raw subject or localized empty-subject placeholder), Author, Time (relative text with exact timestamp title/accessible description), and muted copyable Hash columns, localized merge badge, selection highlight, and repository column hidden when scope is `repo`
- [X] T028 [P] [US1] Implement `src/components/history/HistoryDetailPane.vue` with selected commit header (message/placeholder, repository name, author, relative/exact time, short hash), localized merge/root explanations, shared `ReviewContent` mount using history-owned comparison/preview state, and existing unavailable/empty-commit notices without a second modal
- [X] T029 [US1] Implement `src/components/HistoryWorkspace.vue` master-detail workspace shell with header naming the active scope, explicit close control, `HistoryList` and `HistoryDetailPane`, opener element capture and focus restoration on close, and mount it once from `src/App.vue` alongside `ReviewViewer` without altering existing review state
- [X] T030 [US1] Add the **History** row action to `src/components/RepoListTable.vue` for both group-workspace and all-repos tables, opening repo scope for that row's key with `originRepoKey = repo.path`, keyboard reachable with localized accessible name, without changing `selectedGroupId` or an existing review modal
- [X] T031 [US1] Add US1 DE+EN copy in `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts` (History labels, columns, row action/close accessible names, copy-hash feedback, merge/root explanations, empty-subject placeholder, loading/empty/unavailable states with next actions) keeping typed key parity

**Checkpoint**: User Story 1 works end-to-end and is independently testable; repository state remains unchanged.

---

## Phase 4: User Story 2 — Browse the history of a repository group (Priority: P2)

**Goal**: Open History for a curated group from the sidebar, see one flat newest-first timeline across current members with repository-name/machine/collision rules, and tolerate unavailable members with a clear partial-results notice.

**Independent Test**: With a group containing repositories on at least two machines, open History for the group from the sidebar, confirm entries from all reachable members merge newest-first with a repository-name column, select entries from different repositories and confirm each diff, verify remote machine labels and collision disambiguation, and verify an unreachable member still leaves other entries plus a clear notice.

### Tests for User Story 2 ⚠️

- [X] T032 [P] [US2] Add group-scope backend tests in `src-tauri/src/service.rs` for current group `repoPaths` dedupe/key-sort, missing group → `group-not-found`, empty group → empty source set, member absent from discovered snapshot still reported as a source/unavailable, local+remote group merge, and one failing member isolated from available entries
- [X] T033 [P] [US2] Add collision-disambiguation tests in `src/lib/__tests__/history.test.ts` for unique bare name, distinct `parentName` qualifier, parent+machine fallback when parents collide, same generic name `plugin`/`api` on two machines, never showing full paths in default labels, and full path/machine present in tooltip/accessible description
- [X] T034 [P] [US2] Add store group-scope tests in `src/stores/__tests__/history-store.test.ts` for opening group scope, reloading after group membership changes, merging source statuses by key while preserving prior statuses, derived `unavailableSources`/`visibleSourceCount`/`displayNameByKey`, and keeping `originRepoKey` available across scope changes
- [X] T035 [P] [US2] Add group-scope UI tests in `src/components/__tests__/history-group.test.ts` for the Sidebar group History action opening group scope without changing `selectedGroupId`, repository column shown in group scope, bare names + remote-only machine labels, collision labels only for colliding names, partial-unavailable notice naming unavailable members and next action, and group-empty state

### Implementation for User Story 2

- [X] T036 [P] [US2] Implement `HistoryDisplaySource` derivation in `src/lib/history.ts` over the full resolved source set: unique name → bare `name`; colliding names with distinct parents → localized `name · parent`; colliding parents → add machine label (`machines.thisComputer` for local or machine name); `showMachine` true only for remote; `tooltip` includes full path and machine; never put paths in default row text
- [X] T037 [US2] Extend `src/stores/historyStore.ts` with group scope opening/`changeScope` requests (fresh anchors, reload list, preserve selected entry if same `(repoKey, hash)` survives else first/empty), source status merging preserving statuses not returned by continuation, derived `displayNameByKey`/`unavailableSources`/`visibleSourceCount`, and `originRepoKey` scope option
- [X] T038 [P] [US2] Add the per-group **History** action to `src/components/Sidebar.vue` visible on hover and `focus-within`, using `@click.stop`, keyboard reachable with visible focus and localized `aria-label` naming the group, opening group scope without changing `selectedGroupId`
- [X] T039 [P] [US2] Update `src/components/history/HistoryList.vue` to show the Repository column only in group/all scopes using collision-aware bare labels from `HistoryDisplaySource`, machine label only for remote rows, full path/machine in tooltip/accessible description, and group-empty/partial-unavailable states naming unavailable member display names and next action
- [X] T040 [US2] Add the scope switcher to `src/components/HistoryWorkspace.vue` header with options `all`, every existing group, and the originating repository when `originRepoKey` is set; always name the active scope in plain language; changing scope reloads with fresh anchors/cursors, preserves selection when the same `(repoKey, hash)` exists else selects first/empty, and resets scroll to top
- [X] T041 [US2] Add US2 DE+EN copy in `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts` for group scope header, scope switcher labels, repository column, machine/collision templates, partial-unavailable/group-empty notices with next actions, and accessible names/descriptions

**Checkpoint**: User Stories 1 and 2 both work independently; group history spans local and remote members with partial-failure tolerance.

---

## Phase 5: User Story 3 — Browse history across all repositories (Priority: P3)

**Goal**: Open History from the sidebar on all discovered repositories, filter by one or more groups, load more pages without duplicates/skips under new commits, and get explicit stale/refresh/history-changed behavior.

**Independent Test**: With several local repositories and at least one remote machine, open History from the sidebar, confirm the all-repositories newest-first list with repository names/machine labels, apply and clear group filters, load a second/subsequent page with zero duplicates/skips even after making a new commit, confirm rows do not shift until explicit Refresh, simulate an unreachable machine and confirm available entries plus one notice.

### Tests for User Story 3 ⚠️

- [X] T042 [P] [US3] Add all-scope/pagination backend tests in `src-tauri/src/service.rs` and `src-tauri/src/git_runner.rs` fixtures for all discovered local+remote scope, group-filter union/dedupe/unknown group/empty match, `pageSize` default 50/clamp `1..=200`, multi-page walk across ≥5 pages with uneven/sparse repos and same-second ties with zero duplicates/skips, new commit between pages excluded by anchor, anchor loss → `history-changed`, malformed continuation cursor → `history-cursor-invalid`, and truthful `hasMore` to history end
- [X] T043 [P] [US3] Add empty/partial-state helper tests in `src/lib/__tests__/history.test.ts` for every FR-019 case (no repositories discovered, unborn repository, group with no repositories, filter group has no repositories in workspace, filter matches no repositories, single unavailable source vs healthy empty list), partial notice source-name derivation, and end-of-list/`hasMore` states
- [X] T044 [P] [US3] Add all-scope/store tests in `src/stores/__tests__/history-store.test.ts` for opening all scope, multi-select group filters union/dedupe/clear, `loadMore` append with defensive duplicate skipping and anchored load more ignoring new commits, `markStaleIfHeadChanged` not mutating rows/cursors/selection, refresh reloading the loaded window walking continuation until the selected old sort position/end, selection+scroll preservation, removed selection → `historyChanged` + cache clear + nearest/empty selection, source unavailable/timeout merging, close clearing all state, and no `localStorage`/config writes
- [X] T045 [P] [US3] Add all-scope UI tests in `src/components/__tests__/history-all.test.ts` for the Sidebar top-level History entry opening all scope, group filter chips `aria-pressed` multi-select + clear, Load more button/loading-more/`aria-busy`/end-of-list, quiet stale notice + Refresh with no automatic row movement, history-changed notice, every empty state with next action, list error retry/close, and partial-unavailable notice

### Implementation for User Story 3

- [X] T046 [P] [US3] Extend `src/lib/history.ts` with empty/partial state derivation helpers covering no repositories, unborn repo, empty group, filter group without workspace repositories, filter matching none, single unavailable source, partial-unavailable source names, and end-of-list, returning localized next-action keys
- [X] T047 [US3] Extend `src/stores/historyStore.ts` with all scope + `groupFilterIds` multi-select union/dedupe/clear, `loadMore` using frozen continuation cursors and defensive `(repoKey, hash)` dedupe, `markStaleIfHeadChanged(key, newHead)` leaving entries/cursors/selection untouched, explicit `refresh` re-resolving scope/filter/catalog with fresh anchors and reloading the loaded window (walking continuation until old selected sort position/end), `historyChanged`/nearest-or-empty selection/cache clearing, source status/timeout merging, `listError`, loading flags, and request-id guards
- [X] T048 [P] [US3] Add the top-level **History** navigation entry to `src/components/Sidebar.vue` opening all scope with empty `groupFilterIds`, keyboard reachable, localized label/active state, without changing `selectedGroupId`
- [X] T049 [P] [US3] Update `src/components/HistoryWorkspace.vue` with all-scope group filter chips (one per existing config group, `aria-pressed`, multi-select, clear control only when selected, reload on toggle) and notices/actions for stale **Refresh**, history-changed, partial-unavailable, and command error with retry/close next actions
- [X] T050 [P] [US3] Update `src/components/history/HistoryList.vue` with loading skeleton/labelled `aria-busy` status, inline loading-more status, **Load more** button calling `store.loadMore`, end-of-list “no older entries visible” state, and localized empty/unavailable/filter/group-empty states with next actions while preserving selection/scroll
- [X] T051 [P] [US3] Wire live stale detection in `src/App.vue` and `src/stores/repoStore.ts` event handling: local `repo:fs-changed` refresh and remote `repos-refreshed` deltas compare changed `state.headCommitHash` for keys in the frozen history source set and call `historyStore.markStaleIfHeadChanged`; ensure no auto-insert/reorder and no new ad-hoc event channel
- [X] T052 [US3] Add US3 DE+EN copy in `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts` for all-scope/filter chips/clear, Load more/loading/end-of-list, stale new-saves + Refresh, history-changed, partial/timeout/unavailable, all empty states with next actions, and error retry/close

**Checkpoint**: All three scopes work independently; paging is stable across uneven histories and new commits; stale/refresh reconciliation is explicit.

---

## Phase 6: User Story 4 — Walk the timeline by keyboard and understand every state (Priority: P4)

**Goal**: Make the workspace fully keyboard/screen-reader operable in DE+EN with visible focus, correct Tab order, Escape close + opener focus restore, polite live announcements, and a narrow list-first/detail-on-selection layout.

**Independent Test**: Open History from the keyboard at each entry point, move through ≥10 entries with Up/Down while detail follows, Tab through scope → filters → list → detail → close, inspect ARIA/live regions, switch DE/EN, resize narrow with list-first/detail + back control, and close with Escape returning focus to the opener.

### Tests for User Story 4 ⚠️

- [X] T053 [P] [US4] Add keyboard/ARIA/narrow component tests in `src/components/__tests__/history-a11y.test.ts` for keyboard open at each entry point, Up/Down/Home/End selection with detail following, Enter/Space, key handlers ignoring editable inputs, Tab order scope → group filters (all scope) → list → detail controls → close, visible focus, Escape close + opener focus restore, `aria-selected`/roving tabindex/table-grid semantics/accessible row names, polite live regions for scope/selection/loading/loading-more/empty/stale/history-changed/partial/copy, copy-hash success/failure feedback, narrow list-first/detail-on-selection + back control, and full text via hover/focus
- [X] T054 [P] [US4] Extend i18n/formatting tests in `src/lib/__tests__/i18n.test.ts` and `src/lib/__tests__/history.test.ts` to assert DE/EN key parity and coverage for every history label/state/action, raw commit subject/author never passed through `t()`, and locale-aware relative/exact time with fixed clock in both languages

### Implementation for User Story 4

- [X] T055 [US4] Implement the complete keyboard/focus/ARIA shell in `src/components/HistoryWorkspace.vue`: accessible workspace name including active scope, Escape close unless focus is in an editable input, focus restoration to the captured opener, logical Tab order, visible focus styles using design tokens, polite `role="status"`/`aria-live` announcements for scope/selection/loading/empty/stale/partial/history-changed/copy, and narrow list-first/detail-on-selection layout with localized back control and no horizontal scroll trap
- [X] T056 [P] [US4] Implement accessible list semantics in `src/components/history/HistoryList.vue`: table/grid caption and column headers, row accessible names including repository (when shown), message or empty-subject placeholder, author, time, merge state, and short hash; `aria-selected` and roving `tabindex`; ArrowUp/Down/Home/End/Enter/Space handlers that do not hijack editable inputs; localized copy-hash accessible name and live success/failure feedback; full text on hover/focus; narrow collapse of secondary columns while keeping repository name/time/selection visible
- [X] T057 [P] [US4] Implement detail-pane region semantics in `src/components/history/HistoryDetailPane.vue`: labelled region naming the selected entry (message, repository, timestamp, short hash), polite selection announcement, shared `ReviewContent` display modes side-by-side/unified/raw and existing preview bounds/notices/a11y preserved, and history-specific empty-commit slot copy
- [X] T058 [US4] Complete the DE+EN copy pass in `src/lib/i18n/messages.en.ts` and `src/lib/i18n/messages.de.ts` for all aria labels/descriptions, status announcements, back control, copy success/failure, keyboard hints, narrow layout, merge/root explanations, and empty-subject placeholder; verify German primary voice, plain language with no unexplained Git shorthand, every state names a next action, and no hard-coded user-facing literals remain

**Checkpoint**: All user stories are complete and independently testable; keyboard/screen-reader and DE/EN requirements pass.

---

## Phase 7: Polish & Cross-Cutting Concerns

**Purpose**: Documentation, invariant checks, full quality gates, and end-to-end validation.

- [X] T059 [P] Add a user-visible History feature entry to `CHANGELOG.md` per the constitution
- [X] T060 [P] Update `README.md` with the History feature overview and the HTTP API table row for `POST /api/repositories/history`
- [X] T061 Verify no new Rust/npm dependencies or persisted metadata/schema changes in `src-tauri/Cargo.toml`, `package.json`, `src-tauri/src/config.rs`, and `src-tauri/src/history.rs`; review all history/source/review paths to confirm strictly read-only Git commands (`git log`/`rev-parse` and existing review read path), no index/ref/worktree writes, no new credentials, and session-only frontend state
- [X] T062 Run and fix all automated gates across `src-tauri/Cargo.toml` and `package.json`: `cargo fmt --check --manifest-path src-tauri/Cargo.toml`, `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings`, `cargo test --manifest-path src-tauri/Cargo.toml`, `pnpm test`, and `pnpm typecheck`
- [X] T063 Execute the manual validation scenarios in `specs/007-history-timeline/quickstart.md` against scratch repositories in `/tmp/opencode` (single-repo merge/root/unborn, group local+remote partial failure, all-scope filter/load-more/new commits/refresh, keyboard/screen-reader/DE-EN/narrow), including before/after `git status --porcelain=v1` and `git rev-parse HEAD` checks confirming zero repository modifications

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: No dependencies — starts immediately (T001 → T002).
- **Foundational (Phase 2)**: Depends on Setup completion — **BLOCKS all user stories** (T003–T016).
- **User Stories (Phases 3–6)**: All depend on Foundational completion.
  - US1 (Phase 3) is the MVP vertical slice; T024/T025–T030 build the workspace and shared content.
  - US2 (Phase 4) depends on US1 workspace/store/helpers being present for group scope and scope switching.
  - US3 (Phase 5) depends on US2 scope/store/helper groundwork and adds all-scope, filtering, paging, stale/refresh.
  - US4 (Phase 6) depends on US1–US3 components being present and adds keyboard/ARIA/narrow/language hardening.
- **Polish (Phase 7)**: Depends on all desired user stories being complete.

### User Story Dependencies

- **US1 (P1)**: Starts after Phase 2; no dependency on US2–US4. Delivers MVP.
- **US2 (P2)**: Starts after Phase 2 + US1 workspace/store foundation; independently testable via group entry/scope.
- **US3 (P3)**: Starts after Phase 2 + US2 scope/store groundwork; independently testable via all-scope entry/filter/paging.
- **US4 (P4)**: Starts after US1–US3 UI exists; independently testable via keyboard/ARIA/DE-EN/narrow checks.

### Within Each User Story

- Tests are written first and must fail before implementation.
- Backend DTO/parser/helpers before source implementations; source implementations before service query; service before transports/parity.
- Frontend helpers/types/store before components; shared `ReviewContent` before detail pane; list/detail before workspace; entry points after store actions.
- Copy tasks land after the components that consume the keys (and before final i18n tests).
- Story checkpoint validation before moving to the next priority.

### Parallel Opportunities

- Setup/Foundation: after T004, T005, T006, T007, T008 are parallelizable across different files; after T011, T012–T015 are parallelizable; T009/T010 are parallelizable.
- US1: all test tasks T017–T023 are parallelizable; T024/T025 are parallelizable; T027/T028 are parallelizable.
- US2: T032–T035 are parallelizable; T036 is parallelizable with T037 groundwork where no shared file; T038/T039 are parallelizable.
- US3: T042–T045 are parallelizable; T046 is parallelizable; T048–T051 are parallelizable after T047.
- US4: T053/T054 are parallelizable; T056/T057 are parallelizable; T055 is independent of T056/T057 once T053 is done.
- Polish: T059/T060 are parallelizable.

---

## Parallel Example: User Story 1

```bash
# Launch all US1 tests first (different files):
Task: "Add saved-review explicit commitHash regression tests in src-tauri/src/review/saved.rs"
Task: "Add helper tests in src/lib/__tests__/history.test.ts"
Task: "Add store tests in src/stores/__tests__/history-store.test.ts"
Task: "Add shared-content tests in src/components/__tests__/review-content.test.ts and src/components/__tests__/review-viewer.test.ts"
Task: "Add HistoryList single-repo tests in src/components/__tests__/history-list.test.ts"
Task: "Add HistoryDetailPane tests in src/components/__tests__/history-detail.test.ts"
Task: "Add HistoryWorkspace/entry tests in src/components/__tests__/history-workspace.test.ts"

# Then launch independent implementations:
Task: "Extract ReviewContent.vue in src/components/reviews/ReviewContent.vue and refactor src/components/ReviewViewer.vue"
Task: "Implement history formatting helpers in src/lib/history.ts"

# After store exists, launch list and detail panes together:
Task: "Implement src/components/history/HistoryList.vue"
Task: "Implement src/components/history/HistoryDetailPane.vue"
```

## Parallel Example: User Story 2

```bash
# Backend group tests and frontend group/collision tests can run together:
Task: "Add group-scope backend tests in src-tauri/src/service.rs"
Task: "Add collision-disambiguation tests in src/lib/__tests__/history.test.ts"
Task: "Add store group-scope tests in src/stores/__tests__/history-store.test.ts"
Task: "Add group-scope UI tests in src/components/__tests__/history-group.test.ts"

# After store/helper extensions:
Task: "Add Sidebar per-group History action in src/components/Sidebar.vue"
Task: "Update HistoryList repository column/machine/collision display in src/components/history/HistoryList.vue"
```

## Parallel Example: User Story 3

```bash
# Tests first:
Task: "Add all-scope/pagination backend tests in src-tauri/src/service.rs and src-tauri/src/git_runner.rs"
Task: "Add empty/partial-state helper tests in src/lib/__tests__/history.test.ts"
Task: "Add all-scope/store tests in src/stores/__tests__/history-store.test.ts"
Task: "Add all-scope UI tests in src/components/__tests__/history-all.test.ts"

# After store extension T047:
Task: "Add Sidebar top-level History entry in src/components/Sidebar.vue"
Task: "Update HistoryWorkspace filter chips/notices in src/components/HistoryWorkspace.vue"
Task: "Update HistoryList loading/load-more/empty states in src/components/history/HistoryList.vue"
Task: "Wire live stale detection in src/App.vue and src/stores/repoStore.ts"
```

## Parallel Example: User Story 4

```bash
# Tests first:
Task: "Add keyboard/ARIA/narrow component tests in src/components/__tests__/history-a11y.test.ts"
Task: "Extend i18n/formatting tests in src/lib/__tests__/i18n.test.ts and src/lib/__tests__/history.test.ts"

# After T053:
Task: "Implement keyboard/focus/ARIA shell in src/components/HistoryWorkspace.vue"
Task: "Implement accessible list semantics in src/components/history/HistoryList.vue"
Task: "Implement detail-pane region semantics in src/components/history/HistoryDetailPane.vue"
```

---

## Implementation Strategy

### MVP First (User Story 1 Only)

1. Complete Phase 1: Setup (T001–T002).
2. Complete Phase 2: Foundational (T003–T016) — **CRITICAL**, blocks all stories.
3. Complete Phase 3: User Story 1 (T017–T031).
4. **STOP and VALIDATE**: Run US1 independent test scenarios (single repo with merge/root/unborn, selection detail update, close, read-only before/after) and the automated gates.
5. Deploy/demo the single-repository History workspace as the MVP.

### Incremental Delivery

1. Setup + Foundational → shared query/source/transport foundation ready.
2. US1 → single-repository History workspace + shared `ReviewContent` + row entry point → test independently → MVP.
3. US2 → group History entry/scope, repo column/machine/collision rules, partial failures → test independently.
4. US3 → all-repositories entry, group filter chips, anchored Load more, stale/refresh/history-changed → test independently.
5. US4 → keyboard/ARIA/DE-EN/narrow hardening → test independently.
6. Polish → CHANGELOG/README, invariant checks, full gates, quickstart manual validation.

### Parallel Team Strategy

With multiple developers:

1. Team completes Setup + Foundational together; parallelize T005–T008 and T012–T015 as marked.
2. Once Foundational is done:
   - Developer A: US1 (MVP) end-to-end.
   - Developer B: after US1 store/workspace interfaces exist, US2 group scope/UI.
   - Developer C: after US2 scope/store groundwork, US3 all-scope/paging/stale.
   - Developer D: after US1–US3 components exist, US4 accessibility/i18n/narrow hardening.
3. Keep shared files (`history.rs`, `historyStore.ts`, `HistoryWorkspace.vue`, `HistoryList.vue`, `messages.*.ts`) sequenced within a phase to avoid conflicting edits.

---

## Notes

- [P] tasks touch different files and have no dependency on other incomplete tasks.
- [Story] labels map tasks to spec.md user stories for traceability; setup, foundational, and polish tasks carry no story label.
- Tests are written first and must fail before implementation.
- Commit after each task or logical group; stop at each checkpoint to validate the story independently.
- Keep every task strictly read-only with respect to repositories, config, and persisted state; all Git goes through the system CLI (`GitRunner` locally, static script remotely).
- Avoid vague tasks, same-file conflicts within parallel batches, and cross-story dependencies that break independence.
