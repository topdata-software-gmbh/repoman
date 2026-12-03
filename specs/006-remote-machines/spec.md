# Feature Specification: Repositories on Remote Machines

**Feature Branch**: `006-remote-machines`

**Created**: 2026-11-29

**Status**: Draft

**Input**: User description: "Have one web UI or GUI and manage git repos on multiple servers with a single UI." Context from the design discussion: changes are made by AI agents running on remote servers as well as on the local PC; the servers must not need extra software installed; the reviewer should not have to press refresh to see what an agent just did.

## Clarifications

### Session 2026-11-30

- Q: When a machine holds many repositories, which of its repositories must meet the 5-second freshness window — all of them, or only the ones the user is currently looking at? (FR-016, SC-001) → A: Only what the user is looking at: the open comparison and the rows visible in the list are guaranteed within 5 seconds, while off-screen repositories refresh on the slower adaptive cadence.
- Q: When the user runs a guided action on a group that spans several machines and one of its repositories has changed since it was displayed, should the whole action be refused, or should it run for the unchanged repositories and skip only the changed one? (FR-011, US1-4) → A: All-or-nothing: the whole group action is refused, the user is told which repositories changed, and the group refreshes; no member is partly applied.
- Q: When the user removes a machine, should the app also forget the repositories and scan paths it remembered for that machine, or keep them listed as unavailable? (FR-001, FR-004) → A: Forget them: removal deletes that machine's remembered repositories and scan paths, groups keep their other members, and the app reports which repositories were removed from which group; nothing on the machine itself is modified.
- Q: May the user save a machine that cannot be reached at the moment of adding, or must the first connection succeed before the machine is kept? (FR-001, FR-013) → A: Save it: the app attempts a first check immediately and, if that fails, keeps the machine as out of date with the reason and the next action, so setup can be finished later.
- Q: What is the largest number of repositories on a single machine the app must stay responsive for — is there a supported ceiling, or is "hundreds" deliberately open-ended? (FR-016, SC-006) → A: 500 repositories per machine is the supported ceiling; the app must stay responsive and bounded at that size, and beyond it checks slow down further with the app saying so.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Every machine's repositories in one list (Priority: P1)

A reviewer adds a server they can already reach from their computer, and from then on that server's repositories appear in the same list as the local ones, marked with the machine they live on. Opening one shows the same change list and the same before/after comparison as a local repository.

**Why this priority**: This is the feature. Without a combined list the user keeps one window per server, which is what they have today. Everything else in this specification makes that list trustworthy and live, but this slice alone already replaces two UIs with one.

**Independent Test**: Add a machine by name, confirm its repositories appear with a machine label, open one, and compare the change list and a file's before/after view with what the machine itself reports. Nothing is installed on the machine.

**Acceptance Scenarios**:

1. **Given** a machine the user can reach, **When** the user adds it and starts a search for repositories, **Then** its repositories appear in the combined list within seconds, each labelled with the machine name.
2. **Given** a repository on another machine, **When** the user opens it, **Then** the changed files and the before/after comparison match what that machine's own Git reports, with no file written anywhere.
3. **Given** repositories on two machines and locally, **When** the user opens the combined view, **Then** all three sets are listed together and can be sorted and filtered by machine.
4. **Given** a group that contains repositories from two machines, **When** the user opens that group, **Then** both machines' repositories are shown and the group's actions apply to each repository on its own machine.
5. **Given** a repository that was deleted or moved on the machine, **When** the list is next checked, **Then** the row is shown as unavailable with the next action to take, and nothing else in the app fails.

---

### User Story 2 - Agent changes appear on their own (Priority: P2)

While the reviewer is looking at the app, a change made on a server by an agent or a colleague — a commit, a staged file, or simply an edited file that nobody has staged — shows up without pressing anything.

**Why this priority**: Agents on servers are the main source of changes now. A combined list that only updates when the user remembers to refresh is a list the user cannot trust, and an uncommitted edit is exactly the state worth reviewing.

**Independent Test**: With the app visible, edit one tracked file on a machine without staging it; the repository's change indicator and the open comparison update within the freshness window without any user action.

**Acceptance Scenarios**:

1. **Given** a repository on a machine, **When** an agent commits or stages a file there, **Then** its row while on screen, and any open view of it, reflect the change within the freshness window without user action; an off-screen row catches up on the slower adaptive cadence.
2. **Given** a repository on a machine, **When** an agent edits a file without staging it, **Then** the change is visible within the same freshness window when the repository is on screen.
3. **Given** a repository on a machine that is on screen, **When** a new untracked file appears, **Then** it is listed within the longer window reserved for new files, without user action.
4. **Given** the app is not in the foreground, **When** the user returns to it, **Then** every machine is brought up to date immediately rather than after a wait, and no checking happened while it was hidden.
5. **Given** a repository on a machine and the equivalent repository available locally, **When** both are listed, **Then** each is labelled by its machine and the local one updates with local immediacy.

---

### User Story 3 - An unreachable machine never blocks the review (Priority: P3)

A server is switched off, the VPN is down, or the machine now wants a login the app cannot type. The list keeps showing what was last known, marked as out of date, the rest of the app stays fully usable, and the app keeps retrying quietly and tells the user the one thing they can do.

**Why this priority**: Multi-machine means more failure modes than one machine. Without this, one unreachable server turns the whole list into a spinner, which is worse than not having added it.

**Independent Test**: Add a machine, then make it unreachable; confirm its rows show as out of date with the last-seen time, local and other-machine repositories keep working, and recovery happens without restarting the app.

**Acceptance Scenarios**:

1. **Given** a machine that became unreachable, **When** a check fails, **Then** its repositories are marked out of date with the last successful check time, and other machines' rows are unaffected.
2. **Given** a machine that needs an interactive login, **When** the app checks it, **Then** the app states that the login must be completed once outside the app and names the action to take, and never opens a prompt the user cannot answer.
3. **Given** an unreachable machine, **When** it becomes reachable again, **Then** its rows refresh without restarting the app or re-adding the machine.
4. **Given** an unreachable machine, **When** the user opens the combined view, **Then** the view renders within the normal time with the unavailable rows marked, never waiting on that machine.

---

### User Story 4 - Acting on a remote repository is safe (Priority: P4)

The reviewer runs one of the existing guided actions (get latest, send changes, stash, save) on a repository that lives on a machine, and the app refuses rather than guesses when the repository changed since the user looked at it.

**Why this priority**: Reading across machines delivers the value; writing across machines is where a mistake costs work. It stays last and is only allowed with an explicit guard.

**Independent Test**: With a repository on a machine, change its state on the machine after the list was displayed, then trigger an action from the stale row; the action is refused with a plain explanation and the row refreshes.

**Acceptance Scenarios**:

1. **Given** an unchanged remote repository, **When** the user triggers a guided action, **Then** it runs on that machine and the row reflects the result.
2. **Given** a remote repository whose state changed since it was displayed, **When** the user triggers an action, **Then** the action is not applied, the user is told the repository changed meanwhile, and the row refreshes.
3. **Given** a connection that drops while an action is running, **When** the app regains the machine, **Then** the outcome is reported as unknown rather than as success, and the true state is re-read before anything else is offered.
4. **Given** any amount of browsing, **When** repositories are only being viewed, **Then** no file, index, or metadata on any machine is modified.

### Edge Cases

- The machine's host identity is not yet known or has changed — the app must not silently accept or silently fail; it names the one-time action to take.
- The machine has no Git installed, or the user's account cannot read a configured folder — reported as a machine problem with the next action, not as an empty list.
- A machine is added while it is unreachable — it is saved as out of date with the reason instead of being rejected.
- Repository paths contain spaces or non-ASCII characters — discovery, listing, viewing and actions all keep working.
- The same repository is reachable both locally and on a machine — the two are listed separately and labelled, never merged.
- A machine holds up to 500 repositories, or one very large repository on a slow disk — the app stays responsive and reduces how often it checks, instead of blocking or flooding; above 500 it slows further and says so.
- Two machines are added with names that differ only by case or punctuation — accepted only if they are unambiguous to the user.
- The user renames or removes a machine that still has repositories in a group — renaming keeps them; removing forgets them, the group keeps its other repositories, and the app names which repositories left the group.
- An agent rewrites a file while the user is reading its comparison — the view is marked out of date and refreshed rather than showing a mix.
- A group that spans machines is acted on while one member is stale — the whole action is refused before anything runs, and the changed members are named.
- The machine becomes slow or unresponsive mid-check — the check times out and marks the machine out of date instead of hanging the list.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Users MUST be able to add a machine by the name or address they already use to reach it, with an optional custom way of connecting, and edit or remove it later. Adding MUST NOT require the machine to be reachable: the app attempts a first check immediately and, if it fails, keeps the machine with an out-of-date state, the reason, and the next action. Removing a machine MUST also forget the repositories and scan paths remembered for it, MUST leave everything on the machine itself untouched, and MUST tell the user which group memberships were removed.
- **FR-002**: System MUST keep machine names unique and reject a duplicate or ambiguous name with a message naming the conflict.
- **FR-003**: Users MUST be able to search a machine for repositories on demand, with the same progress feedback as a local search.
- **FR-004**: System MUST remember the repositories found on a machine and MUST NOT search for repositories again on application start.
- **FR-005**: Every repository MUST display the machine it belongs to; local repositories MUST remain distinguishable without changing their stored identity.
- **FR-006**: System MUST allow a guided group to contain repositories from more than one machine, and the combined view MUST include every machine plus the local ones.
- **FR-007**: Changes in a repository the user is currently looking at (an open comparison or a row visible in the list) MUST become visible without user action within the freshness window while the app is visible; repositories that are off screen MAY refresh on the slower adaptive cadence allowed by FR-016.
- **FR-008**: The freshness window MUST be the same for every machine and for local repositories.
- **FR-009**: Newly created untracked files MUST become visible within a longer, stated window without user action for a repository the user is looking at; off-screen repositories may take longer.
- **FR-010**: Viewing MUST NOT modify any repository, nor leave anything behind on a machine that changes what Git reports there.
- **FR-011**: Guided actions MUST be user-initiated, MUST run on the machine that owns the repository, and MUST NOT be applied when the repository's state changed since it was displayed. For a group action spanning several repositories or machines, this check is all-or-nothing: if any member changed since display, the whole action is refused, every changed member is named to the user, and no member is partly applied.
- **FR-012**: When an action's outcome cannot be established (for example a dropped connection), the system MUST report the outcome as unknown and re-read the state before offering the action again.
- **FR-013**: Each machine MUST expose its state — up to date, out of date, or needing a login — with the last successful check, and MUST be retried in the background without blocking the interface.
- **FR-014**: System MUST NOT present an interactive prompt for a login, password, or unknown host identity; it MUST instead state the one-time action the user has to take outside the app.
- **FR-015**: Checks MUST pause while the application is not visible and MUST resume immediately when it becomes visible again.
- **FR-016**: The steady-state load a machine experiences because of the app MUST stay bounded regardless of how many repositories it holds, adapting how often it is checked rather than growing without limit. 500 repositories on one machine is the supported ceiling at which the app MUST stay responsive; beyond it the app MUST keep working while slowing checks further and stating that it is doing so.
- **FR-017**: System MUST NOT store passwords, keys, or tokens for a machine; reaching it MUST rely on the access the user already has.
- **FR-018**: A check that takes longer than its allowed time MUST end as an out-of-date machine rather than as a hanging interface.
- **FR-019**: All new user-facing text MUST exist in both German and English and MUST state the next action on failure.
- **FR-020**: The existing explicit refresh MUST work for a single machine and for everything at once, with the same progress feedback as today.

### Key Entities

- **Machine**: A computer whose repositories the user reviews, identified by a user-chosen name and the way the user reaches it; carries an optional custom connection method, the last known state, and the time of the last successful check. Holds no credentials. Removing a machine forgets its repositories and scan paths on the app's side only.
- **Repository**: A version-controlled project. Gains an owning machine; its identity is the machine plus its path, while local repositories keep their path-only identity. Keeps its existing attributes (name, kind, group membership, change state).
- **Scan path**: A folder to search for repositories. Gains an optional owning machine, so a search can target a remote folder.
- **Group**: A named, curated set of repositories used for guided actions. May now span machines.
- **Machine state**: Up to date, out of date (with last-seen time), or needing a login. Drives labels, refresh behaviour and retry timing.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: While the app is visible, 95 % of changes made by another person or agent on a machine appear without user action within 5 seconds in a repository the user is looking at (an open comparison or a row visible in the list); off-screen repositories converge on the slower adaptive cadence.
- **SC-002**: Adding a machine and seeing its repositories takes under one minute and installs zero additional software on that machine.
- **SC-003**: A ten-minute review session leaves every repository on every machine byte-for-byte unchanged, apart from changes made by the user's own explicit actions.
- **SC-004**: With one machine unreachable, the combined view renders within 2 seconds and no dialog blocks the user; the other machines stay fully usable.
- **SC-005**: 100 % of guided actions either run against the state the user saw or are refused with an explanation — zero silent overwrites.
- **SC-006**: A machine holding 500 repositories experiences less than 2 % of one processor core of load from the app while idle, and the app transfers no more than a few kilobytes per check.
- **SC-007**: Repositories on a second machine are listed within 3 seconds on a typical office network.
- **SC-008**: Existing users upgrade without editing configuration by hand and keep every existing repository, group, and preference.

## Assumptions

- The user can already reach the machines from the computer running the app, with the accounts and access they have today; this feature adds no new accounts and no new credentials.
- Machines run Linux or macOS. Windows machines and a Windows client are out of scope, consistent with current product support.
- Installing nothing on the machine is a product constraint, not an implementation nicety: a server that must not be modified is exactly the case this feature is for.
- Reviewing stays read-only. The only writes are the existing guided actions, each explicitly confirmed by the user.
- Each machine belongs to a single user; no multi-user permissions or shared review state.
- A machine's repository list changes rarely, so searching for repositories is a deliberate action rather than something that happens on a timer.
- The freshness window is 5 seconds while the app is visible; new untracked files may take up to three times as long. Both are stated in the interface, not hidden.
- The same freshness behaviour applies to local repositories, so a reviewer cannot tell local from remote by how stale the list is.
- The combined view keeps its current organisation (all repositories, curated groups); machines add a label, a filter and a column rather than a new navigation level.
