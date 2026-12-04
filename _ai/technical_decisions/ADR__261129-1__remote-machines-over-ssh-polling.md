---
title: "Remote machines over one multiplexed connection, polled — no remote daemon"
status: Accepted
date: 2026-11-29
deciders: [Marc]
tags: [remote, polling, ssh, machines, read-only, performance, config]
adrId: 261129-1
---

# Remote machines over one multiplexed connection, polled — no remote daemon

## Context

RepoMan reviews repositories on the machine where it runs. Browser mode already
lets a Mac read repositories that live on a server, but only by running a full
`repoman server` there and opening one UI per host — there is no notion of a
*machine* inside a single app, so a user with repositories on two or three
servers has two or three UIs and no combined list.

That is now the normal case: coding agents work on remote servers as well as
locally, and their changes are exactly what this tool exists to review. The goal
for this ADR is one window that shows and acts on repositories on several
machines.

Prior art was read, not guessed: `herdr-core` models a machine as a saved SSH
target, runs one long-lived framed JSON-RPC connection to each (`ssh box 'exec
herdr-core connect'`), mirrors remote events locally, addresses objects as
`box/t3`, auto-copies its own binary to the host, and reports `needs_login` with
a 2/5/10-minute retry ladder. That is a sound shape, but most of `herdr-core` is
terminal relay machinery (holders, PTYs, credit windows, resize) that a
read-only repository viewer does not need, and it makes every machine a place
where a second binary must be installed and kept in version step.

Two measurements decided this ADR (Linux host, 34 repositories, largest 40,093
tracked files, LAN round trip ~28 ms):

| Operation | Cost |
|---|---|
| Connection, no multiplexing | 197–268 ms |
| Connection, multiplexed | 18–43 ms |
| Batched `git status --porcelain=v2 -uno -z`, 34 repos, 8 parallel on the host | 55 ms → 4.0 KB |
| Same, with `--no-optional-locks` (no index writes) | 64–79 ms → 4.0 KB |
| Batched full status (including untracked) | 156 ms |
| Largest repo alone, `-uno` / full | 22 ms / 108 ms |
| Walking the scan root to find repositories | 5.2 s |
| A `.git`-metadata fingerprint over the same repos | 107–340 ms → 653 KB |

The last two rows matter: discovering repositories is expensive enough that it
must not happen on a timer, and fingerprinting `.git` — the mechanism the local
watcher already uses as its polling fallback — is *more* expensive than simply
asking Git for the status, while returning less and missing worktree edits
entirely.

## Decision

1. **A machine is a saved connection target, not a service.** A machine record
   holds a name, the target as the user would type it (an `~/.ssh/config` name,
   `user@host:port`, or a full URL form), an optional custom connection command,
   and the last observed state. No agent, daemon, binary, package, listening
   port, protocol generation or installer. Repositories, Git and the user's
   existing credentials are already there; that is the whole requirement.
2. **One multiplexed connection per machine.** A single master connection is
   opened per machine with a private socket path, `BatchMode=yes`,
   `ConnectTimeout=10`, keepalives, and a persist window; every check and action
   reuses it. Multiplexing is not an optimisation here — it is a 10× difference
   (230 ms vs 30 ms) and therefore a correctness-of-feel requirement.
3. **Freshness is polling, not filesystem events.** Filesystem notifications
   are kernel-local; obtaining them remotely requires a process on the host,
   which decision 1 excludes. Instead, one check per machine runs a batched
   `git --no-optional-locks status --porcelain=v2 -uno -z` over all of that
   machine's repositories, NUL-delimited and parallelised *on the machine*
   (4–8 workers), with the script fed over stdin so quoting never depends on the
   caller's shell. `-uno` is the cheap steady state; a full status (untracked
   files included) runs on a slower cadence, for the repository being viewed,
   and immediately after any action.
4. **The interval adapts to a measured budget.** Each machine's check cost is
   measured, and its cadence is chosen to stay under a small CPU budget
   (target ≈2 % of one core), with a floor of 2 s while the window is visible and
   the machine is in view, a ceiling of ~30 s, pause when the window is hidden,
   and the existing backoff when a machine is unreachable. Nothing polls a
   machine nobody is looking at.
5. **Observation is strictly read-only.** Every check uses
   `--no-optional-locks`, and only read-only Git subcommands are ever issued for
   viewing. The review path must remain unable to stage, revert or write —
   including the index stat-cache write that a plain `git status` performs.
6. **Writes are explicit and guarded.** Actions (get latest, send changes,
   stash, save) run `git` on the machine, only from a user-initiated action, and
   only after re-reading the repository's head and index and confirming they are
   unchanged since the state the user saw. Otherwise the action is refused with
   a plain-language message and the list is refreshed. A network drop mid-action
   is reported as *unknown outcome* and followed by a state re-read, never as
   success.
7. **Identity is `machine:path`.** Local repositories keep bare paths, so stored
   configuration, groups and scan paths need no migration; a remote repository
   is `<machine>:<path>`. Machines are a new top-level list in `AppConfig`;
   scan paths and groups gain an optional machine reference. Groups may span
   machines; the virtual all-repositories view simply gains a machine column and
   filter.
8. **Discovery is user-triggered and remembered.** A machine's repository list is
   produced by the existing progress-reporting scan, run on the machine, and
   cached; application start re-reads the cached list and runs one status check,
   never a tree walk (5.2 s measured).
9. **One source abstraction, two implementations.** The service layer talks to a
   repository *source* (`list`, `status`, `changes`, `diff`, `act`) rather than
   to a local path. The local implementation keeps its inotify watcher for
   instant feedback but also runs the status check as a correctness backstop,
   because watching `.git` metadata alone never fires for an uncommitted worktree
   edit — the exact state agents leave behind. Remote and local therefore
   behave identically on screen.
10. **No secrets in configuration.** Authentication rests on the user's existing
    keys and agent; a machine record stores a target string and a command, never
    a password or key (constitution, *Security & Configuration Constraints*).
    A machine that demands an interactive login is reported as *needs login*
    with the one command to run in a terminal, and retried on the ladder
    borrowed from `herdr-core` (2, 5, then every 10 minutes).

## Consequences

Positive:

- No installation, version negotiation or protocol on any machine; adding a
  server is a name in a dialog, so a machine that exists for a week is worth
  adding.
- The implementation surface is a batched status call and one connection child
  per machine — no new binary, no new crate for a protocol, no second release
  pipeline.
- Polling returns the *answer* rather than a change signal, so a detected change
  costs no follow-up request, and uncommitted edits (the normal review subject)
  are visible by construction.
- Because the check is a Git call, it inherits the user's Git and credentials
  exactly, matching principle III of the constitution.
- The same source abstraction makes local and remote behaviour identical, and
  closes the existing local blind spot for worktree edits.
- Failure is cheap and localised: a machine that is down costs one failed check
  and shows its last known state; nothing else degrades.

Negative:

- Freshness is bounded by the cadence, not by an event: on a machine nobody is
  looking at, a change may surface minutes later. Accepted — the user is not
  looking.
- Cost scales with tracked files as well as repositories: a very large
  repository on a slow disk makes its own check expensive, which lowers the
  cadence for that machine. Mitigated by parallelising on the host and by the
  measured budget, not eliminated.
- Untracked files lag the tracked-file view by one slow tick.
- Interactive authentication (password, one-time code, unknown host key) cannot
  be answered from inside the app; the user must complete it in a terminal once.
- Windows hosts and Windows clients are out of scope: multiplexing has no
  equivalent there. Linux and macOS only, as the product already is.

Neutral:

- The local watcher stays. It is still the fastest signal for local repositories
  and the debounce already exists; the status check becomes the backstop rather
  than the replacement.
- A full `repoman server` behind a tunnel remains a legitimate answer for a
  permanent build box, but it is an alternative deployment, not the model.

## Alternatives Considered

| Alternative | Rejected because |
|---|---|
| A small read-only helper binary on each machine (the `herdr-core` shape, right-sized) | Permanent second artifact: per-OS builds, an installer, a version handshake and a protocol generation. Buys event-push latency that the measured cadence already makes imperceptible. Keep it behind the source abstraction as a future accelerator only if a real machine breaks the CPU budget. |
| Tunnel to a `repoman server` per machine | Requires a service unit, a tunnel and version parity per host, and still watches only Git metadata — so it pays the whole cost without fixing worktree freshness. |
| Mount the remote filesystem (SSHFS/NFS) and keep the local path model | Infrastructure the app cannot assume; watchers on FUSE mounts do not report remote changes, so it degrades to polling anyway, with worse failure modes (stale caches, hangs). |
| One connection per repository instead of per machine | Multiplies the handshake by the repository count (~230 ms each); the measured batch replaces 34 of them with one 55 ms call. |
| A `.git`-metadata fingerprint per repository, hashed on the host | Measured 107–340 ms and 653 KB for the same 34 repositories, returns no status, and misses worktree edits — strictly worse than asking Git. |
| Remote `inotifywait`/`fswatch` streamed over one connection | Needs a package on the host, absent on minimal containers and inconsistent across macOS; a potential accelerator behind the same abstraction, not the default. |
| Store per-machine credentials or tokens in `AppConfig` | Forbidden by the constitution; duplicates what SSH already does correctly. |
| Silent retry of a write after a failed check | Could apply an action to state the user never saw; the guard in decision 6 exists precisely to make that impossible. |

## Related Decisions

- [ADR 261028-1 — Shared service layer for Tauri desktop and browser access](ADR__261028-1__shared-service-tauri-desktop-and-axum-web.md)
- [ADR 261030-2 — Virtual all-repos view with curated groups](ADR__261030-2__virtual-all-repos-view-and-curated-groups.md)
- [ADR 261030-4 — Typed application event bus](ADR__261030-4__typed-event-bus-for-desktop-and-web.md)
- [ADR 261101-1 — Scan progress over the typed event bus](ADR__261101-1__scan-progress-streaming-over-typed-event-bus.md)
- Spec: `specs/006-remote-machines/spec.md`

## Amendment (2026-12-03)

The implementation refines the cadence in decision 4 with a two-lane monitor:

- **Priority lane** (app visible): on-screen rows run tracked status every 2 s;
  every 15 s the batch includes untracked files. The open comparison also
  computes a bounded 1 MiB diff digest so a content edit to an already-dirty
  file refreshes the viewer.
- **Background sweep** (per machine): `max(measured × 60, 5 s)`, with no hard
  ceiling. At the 500-repository ceiling the measured sweep is ≈0.75–0.8 s, so
  the interval lands at ≈45–48 s and idle CPU stays near the 2 % budget. Above
  500 repositories the interval keeps growing and `checksSlowed` tells the user
  the machine is large; it is never clamped.
- **Visibility**: the UI reports on-screen keys and the open key; leases expire
  after 30 s, a hidden window pauses all cadence, and the first fresh lease
  triggers an immediate check.

The rest of the ADR stands: one multiplexed `ssh` master per machine, no remote
artifact, strict host-key checking, and the 2/5/10-minute retry ladder.
