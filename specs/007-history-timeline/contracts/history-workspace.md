# Contract: History Workspace (UI, Entry Points, Accessibility)

This contract defines the user-visible History workspace, its entry points, and
its reuse of the existing read-only change viewer. Query/DTO details are in
[history-query.md](history-query.md) and [../data-model.md](../data-model.md).

## C1. Entry points

All entry points open the same `HistoryWorkspace` mounted once from `App.vue`
(alongside `ReviewViewer`, not dependent on the current main page) and preserve
the underlying app/page state. Each entry point starts in its named scope:

| Entry point | Location | Starting scope | Origin repo option |
|---|---|---|---|
| Repository row **History** action | `RepoListTable.vue` row actions (both `group` and `browse` lists, i.e. group workspace and all-repos page) | `repo` scope for that row's key | yes (`originRepoKey = repo.path`) |
| Group **History** action | `Sidebar.vue` per-group action (visible on hover/focus, `@click.stop`) | `group` scope for that group id | no |
| Top-level **History** navigation entry | `Sidebar.vue` top-level navigation | `all` scope with no group filter | no |

- Entry controls have visible labels where appropriate and localized
  `aria-label`s naming the repo/group when icon/text is compact; they are
  keyboard reachable with visible focus. Nothing in the row/group action is
  hidden from keyboard focus (use `focus-within` in addition to hover).
- Before opening, the store captures the opener element (`document.activeElement`)
  so closing restores focus exactly to the control that opened the workspace.
- Opening History does not change `selectedGroupId`, does not close/alter an
  existing review modal session (History and review sessions are separate), and
  does not mutate config or repository state.

## C2. Workspace shell and header

- One master-detail workspace (full-size dialog/overlay using the existing UI
  kit shell, with the built-in unlocalized close hidden or replaced so every
  label is DE+EN) containing:
  - header with active-scope name and **scope switcher**;
  - all-scope **group filter chips** (multi-select; clear control);
  - notices (stale/refresh, history-changed, partial-unavailable, command error);
  - left/top **entry list** (`HistoryList.vue`) and right **detail pane**
    (`HistoryDetailPane.vue`);
  - explicit close control.
- **Scope switcher** options:
  - always `all` and every existing group (current `config.groups`);
  - plus the originating repository when `originRepoKey` is set (stays available
    across scope changes while open).
  - header always names the active scope (repository name, group name, or all
    repositories) in plain language; never just an unlabeled select.
  - changing scope reloads the list for the new scope (fresh anchors/cursors),
    preserves the selected entry if the same `(repoKey, hash)` exists in the new
    result, otherwise selects the first entry or shows the appropriate empty
    detail state; scroll resets to top for the new scope.
- **Group filter chips** are shown/active only in `all` scope:
  - one toggle chip per existing group; `aria-pressed` reflects selected;
    selecting/deselecting reloads the all-scope list with union/dedupe of
    selected groups' current members intersected with discovered repos;
  - show a clear control when any chip is selected; clearing restores the full
    all-repositories timeline;
  - filter state is session-only (cleared on close; preserved while switching
    scopes within the open workspace).
- Narrow widths: the workspace switches to a list-first/detail-on-selection
  layout with a back control; repository name, time, and selection remain
  visible; secondary columns may collapse with full text available via
  tooltip/focus; no horizontal scroll trap.

## C3. Entry list (`HistoryList.vue`)

- Flat, newest-first timeline; no branch graph, day/date grouping, search, or
  range selection in this version.
- Columns:
  - **Repository** — shown only in group/all scopes; hidden in single-repo
    scope (FR-003). Default row text contains the bare repository name only
    (never full path), with a short collision qualifier only for colliding
    names (C6). Remote rows carry a machine label; local rows do not (FR-005).
  - **Message** — primary content, commit subject rendered raw (never
    translated); empty subject shows a localized placeholder; truncates
    without hiding repo/time/selection and exposes full text on hover/focus.
  - **Author** — raw author name; secondary/truncatable.
  - **Time** — locale-aware relative time; exact timestamp is available on
    hover/title and in the accessible description/focus text.
  - **Hash** — muted, copyable short hash with a localized accessible name
    (e.g. “Copy short hash”); copies the short hash via clipboard with a
    transient localized status/live feedback; copy failure is announced without
    breaking selection.
- Merge rows are visibly marked with a localized merge label/badge (not color
  alone). Root rows expose their root nature to the detail explanation.
- Loading state shows skeleton rows or a labelled status with `aria-busy`;
  loading more shows an inline status/spinner at the list end; list errors show
  a plain-language notice with a retry/close next action.
- End of list: when `hasMore` is false and entries exist, a plain-language
  “no older entries visible” state may be shown; when `hasMore` is true, a
  **Load more** button requests the next page via the continuation cursors,
  appends without duplicates/skips, keeps selection/scroll, and updates
  sources/notices. Load more after new commits arrived uses the frozen anchors
  and never inserts the new commits.
- Empty/partial/unavailable states (derived in `src/lib/history.ts`):
  - no repositories discovered (all scope, no filter) → empty state naming the
    next action (add/find projects);
  - repository has no commits yet (unborn) → “nothing saved yet” empty state
    naming the next action, never an error;
  - group with no repositories (`repoPaths` empty) → group-empty state naming
    the next action (add projects to the group);
  - selected filter group has no repositories in the current workspace →
    group-has-no-repositories empty state, never an error;
  - filter matches no repositories → filtered empty state with a clear-filter
    action;
  - unreadable/vanished repository/machine → unavailable/partial notice naming
    the unavailable source display names and next action; other available
    entries still render; a single unavailable source in repo scope shows an
    unavailable state rather than an empty healthy-looking list.

## C4. Selection, detail, and shared review content

- `ReviewViewer.vue` is split into:
  - `ReviewViewer.vue` (modal shell: existing header, project navigation,
    stale banner, refresh, footer, existing store/session behavior unchanged);
  - `src/components/reviews/ReviewContent.vue` (presentational body shared with
    History): props `comparison`, `preview`, `selectedPath`, `displayMode`,
    `loadingProject`, `loadingFile`, optional empty-state title/text slots;
    emits `select-file` and `update:display-mode`. It renders the existing
    loading/unavailable/unreadable/empty/ready states, `ReviewFileList`,
    image/binary/text previews, notices, and display-mode switch exactly as
    `ReviewViewer.vue` does today.
- `HistoryDetailPane.vue` renders commit context (message or empty-subject
  placeholder, repository display name, author, relative/exact time, short
  hash, merge/root explanation) and mounts `ReviewContent` with the
  history-owned comparison/preview state. It is a region inside the same
  workspace (no second modal/dialog).
- Selecting a row immediately marks it selected and shows loading in the detail
  pane; requests use request-id guards so fast Up/Down movement cannot display
  a stale comparison. Comparisons/previews are cached per entry key/file for
  the session (back/forward selection reuses cache). Moving selection updates
  the detail to the new entry's changed files and before/after comparison.
- Detail loads via existing `review_project`/`review_file` with `mode: "save"`,
  `commitHash: entry.hash`, and the repository key. Merge commits use the
  existing first-parent base and show the localized merge explanation; root
  commits use the empty-tree base and show the localized root explanation;
  unavailable/vanished commits show the existing viewer unavailable notice in
  the detail while the list remains usable (FR-021). Empty commits (no changed
  files) show a history-specific localized empty detail state via the slot
  override instead of the unsaved-changes copy.
- Detail pane keeps the existing viewer display modes (side-by-side default,
  unified, raw) and all existing preview bounds/notices.

## C5. Live behavior: stale notice and explicit refresh

- While History is open, new commits in any current source never move, insert,
  or reorder rows automatically. The store marks `stale` when the repository's
  head commit changes (local `repo:fs-changed` refresh or remote
  `repos-refreshed` delta) for a key in the frozen source set; entries,
  cursors, selection, and detail stay untouched.
- The workspace shows a quiet notice (plain DE+EN, e.g. “New saves available”)
  with an explicit **Refresh** action. When stale and while entries exist, the
  selected detail remains valid until refresh (open comparison still follows
  existing review staleness rules).
- Refresh re-resolves scope/filter against current config + discovered snapshot
  and reloads the previously loaded window with fresh anchors (walking further
  continuation pages until it passes the selected entry's old sort position or
  history ends). Then:
  - clears `stale`;
  - if selected `(repoKey, hash)` survives, keeps it selected and restores
    scroll/keeps it visible;
  - if it disappeared, sets `historyChanged`, clears its detail cache, and
    selects the nearest surviving entry (clamped old index or last) or shows the
    empty detail state;
  - if any previously loaded entry disappeared, sets `historyChanged` and shows
    a plain-language notice that history changed; removed commits are never
    shown as current;
  - merges new source statuses (unavailable/partial/timeout notices) and keeps
    available entries.
- If a scope/filter change or refresh fails at command level, show a localized
  error notice with a retry/close next action; never leave a hanging spinner.

## C6. Display names and tooltips (FR-018)

- In group/all scopes the repository column uses bare names unless a name
  collides in the visible resolved source set:
  1. colliding names with distinct parent folder names → show bare name plus
     short parent-folder disambiguator (localized template);
  2. if parent folder also collides → add machine label
     (`t('machines.thisComputer')` for local, machine name for remote);
  3. never put full paths in default row text.
- Tooltip/title and accessible description include the full path (and machine
  for remote) so identical names remain distinguishable without cluttering the
  default row text. Same-named repos on different machines/folders always remain
  separate rows/identities; duplicate keys are deduped.

## C7. Keyboard, focus, and screen-reader contract (WCAG 2.1 AA)

- Keyboard:
  - When the entry list has focus, `ArrowDown`/`ArrowUp` move selection by one
    entry and the detail pane follows; `Home`/`End` move to first/last; rows
    are selectable by click and `Enter`/`Space` where applicable; key handlers
    do not fire while focus is in editable inputs.
  - `Tab` order reaches scope selector → group filter chips (all scope) → entry
    list → detail pane controls → close control; every control has a visible
    focus indicator using design tokens (no outline removal).
  - `Escape` closes the workspace (when focus is not in an editable input) and
    restores focus to the captured opener; the workspace never traps focus
    after closing.
- Screen reader/ARIA:
  - workspace has an accessible name (active scope/History); list has table/
    grid semantics with accessible caption/column headers and row accessible
    names including repo (when shown), message or empty-subject placeholder,
    author, time, merge state, and short hash;
  - selected row exposes `aria-selected` and roving `tabindex`; scope selector,
    filter chips (`aria-pressed`), copy-hash control, Load more, Refresh, Close,
    and back control have explicit accessible names in DE+EN;
  - polite live regions/status announcements cover active scope, selected entry,
    loading/loading-more/detail loading, empty states, stale notice,
    history-changed notice, partial/ unavailable sources, timeout, and copy
    feedback; loading regions expose `aria-busy`;
  - detail pane is a labelled region naming the selected entry; image/binary/
    text content retains existing viewer accessibility labels.

## C8. Internationalization and wording

- Every new string lives in `src/lib/i18n/messages.en.ts` and
  `messages.de.ts`; key sets remain identical (compile-time enforced by
  `MessageKey` + existing i18n test). German is the primary voice.
- Never translate commit subject, author, repository/machine names, or paths.
  Technical short hashes are secondary/muted; copy is optional convenience.
- Relative time uses active locale (`de`/`en`) `Intl.RelativeTimeFormat`; exact
  timestamp uses `Intl.DateTimeFormat` date+time on hover/focus/accessible
  description.
- Empty, loading, stale, history-changed, partial-failure, timeout, unavailable,
  and error states each state what happened and the next action in plain
  language; Git jargon stays out of default copy (existing wording overlay may
  later map operation labels if applicable, but commit data is never touched).

## C9. Session and read-only contract

- History state is session-only in `useHistoryStore`; closing clears entries,
  sources, cursors, caches, selection, filters, stale/history-changed notices;
  nothing is written to `config.json`, `localStorage`, or repositories.
- Browsing, scrolling, selecting, copying a hash, filtering, loading more,
  refreshing, and closing issue only read-only backend queries/commands.
- No stage/save/discard/revert/reset/checkout actions exist in the workspace.
- Existing review flows (unsaved row review, Save Changes review, activity saved
  review, review auto-stale/refresh) keep their current behavior and tests;
  History adds entry points/components rather than replacing them.

## C10. Test obligations

- Helpers (`src/lib/history.ts`): relative/exact time formatting in DE/EN with
  fixed clock, short hash/copy fallback, empty-subject placeholder, collision
  disambiguation (unique, parent, parent+machine, same name across machines),
  tooltip/accessible description contains path, empty/partial state derivation
  for every FR-019 case.
- Store (`historyStore`): open from each entry point/scope; origin repo option;
  scope/filter reload and selection retention; all-scope filter union/dedupe and
  clear; load more append no duplicates/skips, anchored load more ignores new
  commits; stale marking does not mutate rows; refresh reloads window, preserves
  selection/scroll anchor, handles removed selection/history-changed, source
  unavailable/timeouts; close clears state and never writes config/localStorage.
- Components: columns hidden/shown by scope; repository bare name/machine label
  rules; merge mark; keyboard Up/Down + detail follow; Tab order; Escape close
  and opener focus restore; ARIA roles/names/live announcements; copy hash
  feedback; loading/empty/error/partial/stale/history-changed states; narrow
  layout; shared `ReviewContent` renders both modal and history states;
  existing `review-viewer.test.ts` and `review-session.test.ts` remain green.
