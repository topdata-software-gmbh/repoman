# Quickstart Validation: Repositories on Remote Machines

Use this guide to prove the feature end-to-end. It validates the user stories,
the freshness and load budgets, the read-only guarantee, the guard, and the
failure states. Implementation details live in `plan.md`, `data-model.md`, and
`contracts/`; this file is only the run/validation guide.

## Prerequisites

- RepoMan prerequisites as today: Rust 1.80+, Node.js 20+, pnpm 9+, Git on
  `PATH`, and the built TopData design system (`(cd ../topdata-design-system &&
  pnpm -r build)`).
- A machine to review, reachable with your existing SSH access and **no new
  software**: Linux or macOS with `git` ≥ 2.15 and a POSIX `sh`/`find`.
  `ssh <target> 'git --version'` must succeed without typing a password.
- For a fully local rehearsal, enable `sshd` on your own machine and add
  `localhost` as the machine; the code path is the same (multiplexed SSH).
- Optional live test host: `export REPOMAN_TEST_SSH_HOST=user@host` enables the
  ignored Rust integration test.

## Run the app

Desktop:

```bash
pnpm tauri dev
```

Browser (shared web server + Vite):

```bash
./scripts/dev-up.sh
# open http://localhost:5183
```

In browser mode, machines are reached **from the machine running
`repoman --web`**, not from the browser; this is documented for users and follows
the spec's "reachable from the computer running the app" assumption.

## Automated gates

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --all-features -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm typecheck
pnpm test
```

Expected: all pass. The vitest run includes the token-only styling guard and the
DE/EN key parity check. The parity tests execute the remote scripts through a
local `sh` transport, so they need no SSH host.

## Prepare a throwaway repository on the machine

Run on the machine (paths below are examples):

```bash
mkdir -p /srv/repoman-demo/theme/assets
cd /srv/repoman-demo/theme
git init -q && git config user.email demo@example.com && git config user.name Demo
printf 'body { color: black; }\n' > style.css
printf 'one\ntwo\nthree\n' > app.js
git add . && git commit -qm "initial"
```

Then make the four reviewable states:

```bash
printf 'body { color: rebeccapurple; }\n' > style.css      # changed, unstaged
git mv app.js app-renamed.js                               # renamed, staged
printf 'brand new\n' > new.txt                             # untracked
```

## Scenario 1 — Add a machine and see its repositories (US1, P1)

1. Open the machine list from the sidebar and choose **Add computer**.
2. Enter a name (`build-box`) and the target (`user@host` or an
   `~/.ssh/config` alias). Save.
3. Expect either **Up to date** or, if the host is down, the machine saved with
   **Last checked … / not reachable** and the next action — never a rejected add
   (FR-001).4. Add a folder for that machine: `/srv/repoman-demo`, depth 4, then start the
   search.
5. Expect the scan modal to show the machine name and the repository appear in
   the combined list with a **build-box** badge, next to local repositories
   (FR-005/FR-006).
6. Open the repository. Expect the same file list and before/after comparison as
   the machine's own `git status` / `git diff` shows, with the machine name in
   the header.
7. Filter the combined view by machine; both local and remote rows remain
   distinguishable. A repository that exists both locally and on the machine is
   listed twice, labelled (spec edge case).

**Read-only check** (run on the machine while the viewer is open):

```bash
cd /srv/repoman-demo/theme
git --no-optional-locks status --porcelain=v1 > /tmp/before.txt
find .git -newer /tmp/before.txt
# browse for a minute, then:
git --no-optional-locks status --porcelain=v1 | diff /tmp/before.txt -
git rev-parse HEAD
```

Expect no output from `find` and no diff: nothing was written, including the
index stat cache (FR-010/SC-003).

## Scenario 2 — Agent changes appear on their own (US2, P2)

Keep the repository row visible and the comparison open. On the machine:

```bash
cd /srv/repoman-demo/theme
printf 'body { color: navy; }\n' > style.css        # content edit to an already-dirty file
# observe the row + open comparison update within 5 s, then:
git add style.css && git commit -qm "tweak colour"  # staged + commit
```

1. Expect the open comparison to update within **5 s** without pressing
   anything (SC-001), and the row to keep showing the file as changed. The edit
   to an already-modified file is the important case: status alone would not
   change, so the content digest must catch it (R6).
2. Create an untracked file on the machine: it appears within **15 s** while the
   repository is on screen (FR-009).
3. Switch to another app for a minute, then return: every machine is checked
   immediately and no checks ran while hidden (FR-015). Confirm in the app log
   that no `refresh` events were emitted while hidden.
4. Scroll a repository out of view: its changes may take the slower adaptive
   cadence; scroll back and expect a priority check within 2 s.

## Scenario 3 — An unreachable machine never blocks the review (US3, P3)

1. With the list open, make the machine unreachable (`sudo systemctl stop sshd`
   on a test host, or drop the route). Wait for the next check.
2. Expect its rows marked **out of date** with the last successful time; local
   and other machines stay usable; the view renders within 2 s and no dialog
   blocks (SC-004).
3. Restore the machine. Expect rows to refresh without restart and without
   re-adding it (US3-AC3).
4. Point a machine at a host that requires an interactive login or has an
   unknown host key. Expect **Sign-in needed** with the one-time terminal
   command and **no in-app prompt** (FR-014); the app must not hang.

## Scenario 4 — Acting on a remote repository is safe (US4, P4)

1. From a current row, run **Get latest** (pull) and **Save**; each runs on the
   machine and the row reflects the result.
2. From a stale row: load the list, then on the machine commit or edit a tracked
   file:
   ```bash
   cd /srv/repoman-demo/theme && printf 'x\n' >> app-renamed.js
   ```
   Trigger a guided action from the still-displayed row. Expect refusal with
   "Nothing changed — … changed in the meantime", the changed names, and an
   automatic refresh (FR-011/SC-005).
3. Create a group with one local and one remote repository. Make the remote one
   stale, then run a group action. Expect the **whole group** refused, both
   members named as applicable, and nothing applied (clarification).
4. Drop the connection in the middle of an action (e.g. `pkill sshd` on the test
   host after triggering Save). Expect **outcome unknown**, followed by a state
   re-read — never "saved" (FR-012). Reconnect and confirm the true state.

## Scenario 5 — Load and scale (SC-006)

On a test machine, create 500 small repositories (or clone an existing list into
`/srv/repoman-scale/<n>`), add that folder as the machine's scan path, search
once, then leave the app idle on the combined view:

```bash
# on the machine, one-time setup example
for i in $(seq 1 500); do
  mkdir -p /srv/repoman-scale/r$i && cd /srv/repoman-scale/r$i
  git init -q && git config user.email d@e && git config user.name d
  printf "x\n" > f && git add f && git commit -qm init
done
```

Expect:

- the combined list stays responsive (filter, sort, open a comparison);
- the idle sweep interval settles at the adaptive value (≈45 s at 500
  repositories, longer above that) and the app states when checks are slower;
- one processor's load from `repoman` stays below 2 % while idle and a check
  transfers a few KB for mostly-clean repositories (SC-006);
- at most one SSH master per machine (`ps aux | grep 'ssh.*ControlMaster'`).

## Scenario 6 — Upgrade compatibility (SC-008)

1. Back up a pre-feature `config.json`, start the new build with it.
2. Expect the same scan paths, groups, onboarding state, and AI settings, plus an
   empty machine list; no hand editing and no error.
3. Add a machine, add a group spanning local + remote, restart the app: the
   combined list returns from cache in under 3 s, followed by one status check
   per machine — no tree walk (FR-004/SC-007).

## Live Rust test (optional)

```bash
REPOMAN_TEST_SSH_HOST=user@host cargo test --manifest-path src-tauri/Cargo.toml -- --ignored
```

Covers add → discover → review → guarded action against the real host and repeats
the read-only before/after assertion.

## Troubleshooting

| Symptom | Expected cause / next action |
|---|---|
| Machine saved as out of date right after adding | Host down, VPN off, or key not loaded; the message names the action. Fix access and press **Check now**. |
| "Sign-in needed" persists | Complete `ssh <target>` once in a terminal (password, 2FA, or host key), then check again. |
| Remote repository row says unavailable | Path moved/deleted on the machine; search the folder again. Nothing else fails. |
| Comparison shows the last state with a "stale" marker | The re-fetch failed; the marker and next action remain until the machine answers. |
| Checks feel slow on a big machine | The adaptive budget lowered the cadence (expected above 500 repositories); priority rows still refresh every 2 s. |
| Action says outcome unknown | The connection dropped mid-action; the row re-reads the true state before offering the action again. |
