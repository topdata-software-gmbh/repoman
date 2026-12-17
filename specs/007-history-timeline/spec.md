# Feature Specification: Commit History Timeline

**Feature Branch**: `007-history-timeline`

**Created**: 2026-12-17

**Status**: Draft

**Input**: User description: "Bring a `gll`-style history timeline into RepoMan: a flat chronological list of commits available for a single repository, a single repository group, and all repositories, with the repository name as a column when more than one repository is in scope. Selecting an entry shows that commit's diff in the existing read-only change viewer. The first user is a senior developer, while RepoMan's plain-language defaults, read-only guarantees, and German/English completeness still apply."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Browse and inspect one repository's history (Priority: P1)

A developer working in one repository wants to scan its recent saves and look at any of them without opening a terminal. From the repository's row they open **History** and see a flat list, newest first, of commit messages with author, relative time, and a muted short hash. Clicking an entry keeps them in the same workspace and shows the files and before/after comparison for that commit on the right. They can step through entries with the keyboard, return to any entry, and close the workspace; nothing in the repository is changed.

**Why this priority**: This is the vertical slice that proves the list, the scope model, and the commit-diff handoff. Without it the other scopes are only wider versions of an unproven view.

**Independent Test**: On a repository with several commits (including a merge and a root commit), open History from its row, verify the newest-first flat list and its columns, select two entries and confirm the right side updates to each commit's changed files and comparison, walk the list with the keyboard, and close. Compare repository state before and after to confirm nothing changed.

**Acceptance Scenarios**:

1. **Given** a repository with history, **When** the user opens History from its row, **Then** a flat list appears with commits newest first and each row shows the message, author, relative time, and muted short hash, with no repository name column because the scope is that one repository.
2. **Given** a history entry is selected, **When** the user selects another entry, **Then** the right-hand detail shows that commit's changed files and before/after comparison without opening another window and the newly selected row is visibly selected.
3. **Given** a merge commit in the list, **When** the user selects it, **Then** the row is marked as a merge and the comparison shows the change against the branch's previous state, with a plain-language explanation.
4. **Given** the oldest commit in the repository is a root commit, **When** the user selects it, **Then** its comparison shows its files as newly added rather than failing.
5. **Given** History is open, **When** the user closes it, **Then** the workspace closes and no file, index, branch, or history in the repository was modified.
6. **Given** a repository with no commits yet, **When** the user opens History, **Then** an empty state says there is nothing saved yet and names the next action.

---

### User Story 2 - Browse the history of a repository group (Priority: P2)

The same developer wants to see what changed across the repositories in one curated group, such as a customer's or a product's projects. Opening **History** for the group shows one flat chronological timeline across all current members, with a repository-name column so each entry is attributable without showing long filesystem paths. Selecting an entry opens its diff as in the single-repository view.

**Why this priority**: Group history is the bridge between one repository and every repository, and it is where the curated group concept becomes useful for reading rather than only for actions. It reuses the same list, ordering, and diff workspace as Story 1.

**Independent Test**: With a group containing repositories on at least two machines, open History for that group, confirm entries from all currently reachable members appear in one flat newest-first order with repository names in the column, select entries from different repositories and confirm each diff is correct, then try a group with an unreachable member and confirm the rest still load with a clear notice.

**Acceptance Scenarios**:

1. **Given** a group with several repositories, **When** the user opens History for the group, **Then** the list merges their commits into one flat newest-first timeline and each row shows the repository name in its own column.
2. **Given** a repository belongs to more than one group, **When** its commits appear in a group timeline, **Then** each commit appears once, not duplicated.
3. **Given** a group contains local and remote repositories, **When** the user opens its history, **Then** entries from both appear in the same timeline, and remote entries carry a machine label.
4. **Given** a repository was removed from a group, **When** the user reloads that group's history, **Then** that repository's commits no longer appear in that group's scope.
5. **Given** one group member cannot be read or its machine is unreachable, **When** the timeline loads, **Then** entries from the other members still appear and a notice names the unavailable member(s) and the next action.
6. **Given** the same repository name exists in two different folders in the group, **When** both appear in the timeline, **Then** only the colliding names are visually disambiguated without showing full paths in the row text.

---

### User Story 3 - Browse history across all repositories (Priority: P3)

The developer wants a single cross-project view of recent activity across every discovered repository, local or on another machine. They open **History** from the sidebar and see one flat chronological timeline with repository names, machine labels where remote, and group filter chips to narrow the feed. First results appear quickly with a bounded page; more can be loaded on demand.

**Why this priority**: The all-repositories feed is the widest and most expensive scope, so it depends on the scoping, fan-out, and pagination proven in Stories 1 and 2. It delivers the "what happened lately across my work?" view once those foundations exist.

**Independent Test**: With several local repositories and at least one remote machine, open History from the sidebar, confirm a flat newest-first list across them with repository names, apply a group filter and reset it, load a second page and confirm no duplicates or skipped entries, and simulate one unreachable machine and confirm the rest still load with a notice.

**Acceptance Scenarios**:

1. **Given** multiple discovered repositories, **When** the user opens History from the sidebar, **Then** the workspace opens on the all-repositories scope and lists entries from all currently reachable repositories in one flat newest-first order.
2. **Given** the all-repositories scope is open, **When** the user selects a group filter, **Then** only entries from repositories currently in the selected group(s) remain, showing no duplicates for overlapping groups; clearing the filter restores the full timeline.
3. **Given** the first page is shown, **When** the user activates **Load more**, **Then** older entries are appended without duplicating or skipping commits, including when new commits arrived meanwhile.
4. **Given** no repository is discovered or no repository has commits, **When** the user opens History, **Then** a plain-language empty state explains the state and names the next action.
5. **Given** a group has no repositories in the current workspace, **When** it is chosen as a filter, **Then** an empty state says the group has no repositories rather than showing an error.
6. **Given** the workspace is open and a new commit is made in a repository in scope, **When** the list is not explicitly refreshed, **Then** the existing rows do not shift; a quiet notice offers to show the new saves.

---

### User Story 4 - Walk the timeline by keyboard and understand every state (Priority: P4)

A developer who prefers the keyboard can open a history scope, move the selection with the arrow keys while the detail pane follows, jump back to the scope/filter controls, and close the workspace with Escape. Screen-reader users hear the active scope, the selected entry, and loading, empty, stale, and partial-failure states in plain language, in both German and English.

**Why this priority**: RepoMan's existing viewer sets this accessibility bar; a power-user history view that only works by mouse would be a regression. It is separable from the core list and diff behavior and can be verified last.

**Independent Test**: Open History from the keyboard, move through entries with Up/Down and confirm the detail pane follows and focus remains visible, inspect every control with a screen reader, switch language to German and back, and close with Escape.

**Acceptance Scenarios**:

1. **Given** the timeline has focus, **When** the user presses Down or Up, **Then** the selection moves by one entry and the detail pane shows the newly selected entry.
2. **Given** an entry is selected, **When** the user tabs through controls, **Then** focus order reaches the scope selector, group filter, entry list, detail pane, and close control with a visible focus indicator.
3. **Given** the workspace is open and focus is not trapped in an input, **When** the user presses Escape, **Then** the workspace closes and focus returns to the control that opened it.
4. **Given** the language is German, **When** any history label, state, or action is shown, **Then** it appears in German; switching to English shows the equivalent English text with no missing strings.
5. **Given** an empty, stale, partial-failure, or loading state appears, **When** a screen reader reaches it, **Then** the state and next action are announced with appropriate status/region labels.

### Edge Cases

- **Repository with no commits (unborn branch)**: an empty state saying nothing is saved yet with the next action; never an error.
- **Detached head or worktree**: history shows the commits reachable from the checked-out commit; no attempt to show other branches.
- **Shallow or partially fetched repository**: only the available commits are listed, with no fabricated entries; ending the list says there are no older entries visible.
- **Root commit**: compared against an empty state so all its files appear as new, not as a missing-parent error.
- **Merge commit**: clearly marked, compared against the first parent (target branch's previous state), with an explanation; no surprising combined-diff or silent failure.
- **Rename, delete, binary, image, whitespace-only, oversized text, oversized/corrupt image**: handled by the existing change viewer's plain-language notices and bounds, never by a broken preview.
- **Commit that is no longer resolvable** (history rewritten or garbage collected while open): selecting it shows a plain-language unavailable notice naming the next action instead of failing the whole workspace.
- **Duplicate repository names in the visible scope**: names remain bare unless a collision exists; collide only then and add a short disambiguator (parent folder name, or machine name when the folder also matches). Full path stays in tooltip/accessible description only.
- **Repository name with generic folder name `plugin`/`api` on two machines**: disambiguated by machine name; never merged into one row identity.
- **A machine holding no repositories or no history**: skipped without error; other machines' entries render.
- **An unreachable, slow, or login-required machine**: its repositories are reported as unavailable in a partial-results notice; local and other reachable machines still render within the time target, and the timeline never waits indefinitely.
- **A repository disappears while history is open**: its rows remain until refresh; refresh shows a plain-language notice and keeps other repositories' entries.
- **New commit arrives while reading**: list does not reorder or prepend automatically; a quiet **New saves available · Refresh** notice appears; refreshing keeps the selected entry and scroll position when it still exists, otherwise selects the nearest surviving entry or shows an empty detail state.
- **History rewritten while open**: after refresh, removed commits disappear with a notice that the history changed; the workspace does not silently show stale data as current.
- **Load more after new commits arrive**: no duplicate or skipped entries across pages; per-repository progress does not lose entries from repositories with sparse history.
- **Overlapping group filters**: selecting two groups shows a repository once; excluding is not part of this version.
- **Narrow browser window or long commit message / author name**: row text truncates without hiding repository name, time, or selection; secondary columns may collapse, and full text is available on hover/focus.
- **Very large history / repository**: first page is bounded and returns quickly; older commits load only on request; no hard cap on available history.
- **A commit with an empty subject** (possible via plumbing or unusual tools): row shows a localized placeholder rather than a blank unclickable line.
- **Clock differences between machines**: order uses commit timestamps with a deterministic tie-break; a small cross-machine skew is accepted and does not break pagination.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The feature MUST be strictly read-only. Browsing, scrolling, selecting, filtering, loading more, refreshing, copying a hash, or closing MUST NOT modify any repository, working tree, index, branch, reflog, or remote state and MUST NOT offer actions that save, stage, discard, revert, reset, or check out anything.
- **FR-002**: The system MUST provide one History workspace supporting exactly three scopes: one repository, one repository group, and all discovered repositories. The scope MUST determine which repositories are queried, without separate presentation or behavior models per scope.
- **FR-003**: A single-repository scope MUST show that repository's commits only and MUST hide the repository-name column; group and all-repository scopes MUST show a repository-name column.
- **FR-004**: The timeline MUST be a single flat chronological list ordered newest first by commit time, with no branch graph and no day/date grouping in this version. Ordering MUST be deterministic when timestamps tie so pages are stable.
- **FR-005**: Each row MUST show the commit message as primary content, the author, the relative time (with exact timestamp available on hover/focus), and a muted copyable short hash. Repository name appears in group/all scopes; machine label appears only for entries from a non-local machine. Commit-message text is user content and MUST NOT be translated.
- **FR-006**: Group membership for a scope MUST use RepoMan's existing curated groups and their current members. A repository belonging to multiple selected groups MUST appear once (deduplicated by repository identity). No new persisted group type and no live dependency on another tool's repository registry or selectors is introduced by this feature.
- **FR-007**: The all-repositories scope MUST allow narrowing by one or more existing groups and clearing that filter. Filtering MUST apply to the currently resolved repositories and MUST produce an empty state when nothing matches.
- **FR-008**: The all-repositories scope MUST combine local and remote repositories into the same flat chronological listing, with remote rows labelled by machine; it MUST include all discovered repositories, including those not in any group.
- **FR-009**: Selecting a history entry MUST show that commit's changed files and before/after comparison in a detail pane in the same workspace, without stacking a second modal or dialog. Moving the selection MUST update the detail pane.
- **FR-010**: Commit comparison MUST reuse the existing read-only change viewer's language, labels, display modes, file statuses, collapse/expand behavior, image previews, binary/whitespace notices, preview bounds, and unavailable state. The comparison base MUST be the commit's first parent (the branch's previous state); a root commit compares against an empty state; merge entries MUST be labelled as merges.
- **FR-011**: History MUST be reachable from: a **History** action on each repository row (both group workspace and all-repos page), a **History** action for a group, and a top-level **History** navigation entry for the all-repositories scope. Each entry point MUST start in its corresponding scope.
- **FR-012**: The workspace header MUST always name the active scope and MUST let the user change scope without leaving the workspace: between all repositories and any existing group, and between the originating repository and groups/all when opened from a repository. Changing scope MUST reload the list for the new scope while preserving a clear selection or showing the appropriate empty state.
- **FR-013**: History queries MUST be bounded: an initial page MUST be requested for every repository in scope, merged and sorted; more entries MUST load only on explicit **Load more**. The initial page size MUST be a stated default (50 entries), and history depth MUST have no hard cap. Paging MUST NOT duplicate or skip entries when multiple repositories, uneven histories, or newly arriving commits are involved.
- **FR-014**: In group and all-repositories scopes, cooperation with many repositories and machines MUST be bounded and partial-failure tolerant: slow, unreadable, unreachable, or login-required repositories/machines MUST NOT block other results indefinitely. Entries from available repositories MUST appear with a plain-language notice naming unavailable sources and the next action; no single failing repository may fail the entire timeline.
- **FR-015**: The workspace MUST be operable by keyboard and screen readers: Up/Down moves selection and updates the detail pane; Tab reaches scope, filter, list, detail, and close controls with visible focus; Escape closes the workspace and returns focus to its opener; scope, selection, list position, and loading/empty/partial/stale states expose accessible names, roles, and polite status announcements. Target is WCAG 2.1 AA within the workspace.
- **FR-016**: Every user-facing string introduced by this feature MUST exist in German and English, with German as the primary voice, and MUST avoid unexplained Git shorthand in default row text. The short hash is presented as secondary technical detail. Empty, loading, partial-failure, stale, and unavailable states MUST each name the next action the user can take.
- **FR-017**: While History is open, newly arriving commits MUST NOT move, insert, or reorder entries automatically. The workspace MUST show a quiet notice offering an explicit refresh. Refresh MUST preserve the selected commit and scroll position if it still exists; if it disappeared, the workspace MUST show a notice and select the nearest surviving entry or an empty detail state.
- **FR-018**: Repository names in multi-repository scopes MUST be the repository's name only, never the full path. When two repositories in the visible result share a name, the system MUST disambiguate only those colliding names using a short qualifier (parent folder name, or machine name when needed); full path/machine details MUST remain available in tooltip and accessible description.
- **FR-019**: History MUST show clear plain-language empty states for: no repositories discovered, a repository with no commits yet, a group with no repositories, and a filter that matches no repositories. Unreadable or vanished repositories MUST show an unavailable notice rather than an empty list disguised as healthy.
- **FR-020**: The workspace MUST work identically in desktop and browser access, including repositories on remote machines, using the same existing access and transport assumptions; it MUST NOT require new software on remote machines and MUST NOT store credentials.
- **FR-021**: Selecting a commit whose diff cannot be loaded or whose object has vanished MUST show the existing viewer's unavailable notice in the detail pane without breaking the rest of the list or clearing the scope.
- **FR-022**: Existing review flows (unsaved changes from a row, review from Save Changes, saved-change review from the activity panel) MUST continue to behave as before; History adds entry points and a list workspace rather than replacing them.
- **FR-023**: The feature MUST NOT persist new repository metadata: history is read from the repositories on demand and scope/filter/selection state is session-only. Existing saved configuration format stays valid.

### Key Entities

- **History scope**: What set of repositories a timeline covers — one repository, one curated repository group, or all discovered repositories. Resolved against current membership at open/refresh time.
- **History entry**: One commit shown in the timeline. Carries its repository identity, message, author, commit time, short hash, and merge/root nature; selecting it identifies the comparison to show.
- **Repository identity**: A repository as distinguished by its path and owning machine (local or remote); two same-named repositories on different machines or folders are distinct identities. Display name is the repository name only.
- **Timeline page**: The bounded newest-first slice of entries, together with whether more entries exist, per-source availability, and notices for unavailable sources; further pages append older entries under the same scope and filter.
- **Scope filter**: The optional selection of one or more existing groups applied in the all-repositories scope to narrow included repositories.
- **Commit comparison**: The read-only set of changed files and before/after preview for the selected history entry, using the existing change viewer's bounded content model and notices.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: For a local repository, the first page of History is visible within 2 seconds of opening; for group and all-repositories scopes over local and reachable machines, the first page (or available entries plus a partial-results notice) is visible within 5 seconds.
- **SC-002**: For any commit whose change is within the existing viewer's bounds, selecting it shows its changed files and comparison within 2 seconds without leaving the History workspace.
- **SC-003**: A full browse session — open, filter/scope changes, select at least five entries, load more, refresh, and close — results in zero modifications to repository state verified before and after.
- **SC-004**: In group and all-repositories scopes, 100% of rows display only the repository name (no full filesystem path) in default row text; 100% of visible same-name collisions are disambiguated.
- **SC-005**: With one repository or machine made unreachable in a multi-repository scope, all other available sources still produce entries within the 5-second target and a single clear partial-results notice names the unavailable source(s) and next action.
- **SC-006**: Loading successive pages over repositories with different commit densities produces zero duplicated and zero skipped entries across at least five pages, including when new commits arrive while reading.
- **SC-007**: 100% of new user-facing strings exist in both German and English, verified by the app's translation completeness check.
- **SC-008**: Keyboard-only users can open History from each entry point, change scope and group filter, move through at least ten entries with the detail pane following, and close with Escape; screen-reader inspection finds no WCAG 2.1 AA violations in the workspace.
- **SC-009**: Existing review flows pass their existing regression tests unchanged; only additive History behavior appears in the UI.
- **SC-010**: Every listed edge case (unborn repository, root commit, merge commit, rename/delete/binary/image/oversized file, stale commit, unreachable machine, empty group/filter, new commit while open, duplicate names) reaches a labelled plain-language state without an unhandled error dialog or a hanging spinner.

## Assumptions

- The first user of this feature is a senior developer who knows Git, but RepoMan's plain-language default, bilingual completeness, single-window simplicity, and read-only guarantees still apply to every user-facing surface; technical details like the short hash stay secondary and copyable rather than dominating rows.
- Only the currently checked-out branch/commit history is in scope; all-branches views, branch graphs, cherry-pick/rebase visualisation, and commit search/filter by author or message are out of scope for this version.
- Timeline presentation is flat chronological only; date/day separators and group-by-repository presentation are deferred.
- Repository groups remain RepoMan's existing curated groups. Adopting selector/glob-based computed membership or reading another tool's group registry is a separate future decision and not required here.
- Scope membership is evaluated at open/refresh time against the current group and discovered-repository sets; historic membership (which repositories were in a group at commit time) is not modelled.
- Ordering uses commit timestamps supplied by the repositories; differences between machine clocks are accepted if deterministic and do not break paging.
- The existing change viewer's preview bounds, supported image formats, plain-language statuses, and unavailable-state behavior are reused unchanged; History does not raise them.
- Existing access paths to remote machines and their no-install/no-stored-credential constraints apply unchanged.
- History, scope, filter, and selection are not persisted across restarts; only the existing configuration and saved-state references stay as they are.
- Initial page size 50 is a product default chosen to fit large screens and be tunable later without changing the described experience.
- The short hash is a public revision identifier and never a secret; copy-to-clipboard is the only technical convenience offered from a row.
