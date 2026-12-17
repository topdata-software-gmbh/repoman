//! Static POSIX scripts (research R4/R5).
//!
//! Every script is a constant string. User data (roots, depths, repository
//! paths, actions, messages) arrives over stdin, never interpolated into the
//! script, so quoting and locale cannot corrupt it. Framing is emitted with
//! exact byte lengths; `meta` is first and `done` is last.

/// Shared helpers: temp dir, byte-accurate section emitter.
const PREAMBLE: &str = r#"
set -u
export GIT_OPTIONAL_LOCKS=0
tmp=$(mktemp -d 2>/dev/null) || exit 1
trap 'rm -rf "$tmp"' EXIT
emit_file() {
  n=$(wc -c < "$2" | tr -d ' ')
  printf '@@%s %s\n' "$1" "$n"
  cat "$2"
}
emit_str() {
  printf '%s' "$2" > "$tmp/str"
  emit_file "$1" "$tmp/str"
}
emit_cmd() {
  section=$1
  shift
  "$@" > "$tmp/cmd" 2>/dev/null || true
  emit_file "$section" "$tmp/cmd"
}
meta_ok() {
  gitver=$(git --version 2>/dev/null | sed -n 's/^git version //p')
  [ -n "$gitver" ] || gitver=-
  emit_str meta "exit=0 git=$gitver truncated=0"
}
finish() {
  emit_str done ""
  exit 0
}
"#;

/// Prepends the shared preamble without re-parsing the body as a format string.
fn assemble(body: &str) -> String {
    let mut script = String::from(PREAMBLE);
    script.push_str(body);
    script
}

/// Full discovery script assembled below.
pub fn discovery_script() -> String {
    assemble(
        r#"
IFS= read -r depth || depth=4
case "$depth" in ''|*[!0-9]*) depth=4;; esac
: > "$tmp/repos"
while IFS= read -r root; do
  [ -n "$root" ] || continue
  [ -d "$root" ] || continue
  find "$root" -maxdepth "$depth" \
    \( -name node_modules -o -name vendor -o -name target -o -name dist \
       -o -name build -o -name .cache -o -name .venv -o -name venv \
       -o -name .tox -o -name __pycache__ -o -name .next -o -name .nuxt \
       -o -name .idea -o -name .vscode \) -prune -o \
    -name .git -exec sh -c '
      for git; do
        repo=${git%/.git}
        if [ -f "$repo/src/Resources/theme.json" ]; then
          kind=theme
        elif [ -f "$repo/composer.json" ] && grep -q "shopware-platform-plugin" "$repo/composer.json" 2>/dev/null; then
          kind=plugin
        else
          kind=other
        fi
        printf "%s\t%s\n" "$kind" "$repo"
      done
    ' sh {} + >> "$tmp/repos" 2>/dev/null
done
emit_file repos "$tmp/repos"
finish
"#,
    )
}

/// Trivial probe: prove the connection works and `git` exists (12 s cap is the
/// transport timeout; contract C2).
pub fn probe_script() -> String {
    assemble("git --version\n")
}

/// One repository status refresh (also used for the batched sweep).
pub fn refresh_script() -> String {
    assemble(
        r#"
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
if ! git rev-parse --git-dir >/dev/null 2>&1; then
  emit_str meta "exit=2 git=- truncated=0"
  finish
fi
meta_ok
branch=$(git rev-parse --abbrev-ref HEAD 2>/dev/null)
[ -n "$branch" ] || branch=HEAD
emit_str branch "$branch"
emit_cmd status git --no-optional-locks status --porcelain=v1
emit_cmd statusuno git --no-optional-locks status --porcelain=v1 -uno -z
emit_cmd revhead git rev-parse HEAD
emit_cmd headlog git log -1 --format=%h%x09%s
emit_cmd remotes git remote -v
emit_cmd lsfiles git ls-files -s -z
up=$(git rev-parse --abbrev-ref --symbolic-full-name '@{upstream}' 2>/dev/null)
[ -n "$up" ] || up="origin/$branch"
emit_cmd aheadbehind git rev-list --left-right --count "$up...HEAD"
gitdir=$(git rev-parse --git-dir 2>/dev/null)
case "$gitdir" in /*) ;; *) gitdir="$repo/$gitdir";; esac
op=idle
[ -f "$gitdir/MERGE_HEAD" ] && op=merging
{ [ -d "$gitdir/rebase-apply" ] || [ -d "$gitdir/rebase-merge" ]; } && op=rebasing
[ -f "$gitdir/CHERRY_PICK_HEAD" ] && op=cherry-picking
emit_str operation "$op"
emit_cmd diffraw git diff --no-ext-diff --no-textconv HEAD
if [ -f "$repo/src/Resources/theme.json" ]; then echo 1; else echo 0; fi > "$tmp/theme"
emit_file theme "$tmp/theme"
if [ -f "$repo/composer.json" ] && grep -q "shopware-platform-plugin" "$repo/composer.json" 2>/dev/null; then echo 1; else echo 0; fi > "$tmp/plugin"
emit_file plugin "$tmp/plugin"
finish
"#,
    )
}

/// `git status --porcelain=v1 --untracked-files=all` for the change list.
pub fn changes_script() -> String {
    assemble(
        r#"
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
meta_ok
emit_cmd changes git --no-optional-locks status --porcelain=v1 --untracked-files=all
finish
"#,
    )
}

/// Project review inventory.
///
/// input: `<mode>` (unsaved|save), `<commit-or-dash>`, `<repo>`.
pub fn review_project_script() -> String {
    assemble(
        r#"
IFS= read -r mode || mode=unsaved
IFS= read -r commit || commit=-
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
meta_ok
emit_str mode "$mode"
if [ "$mode" = save ]; then
  if [ "$commit" = "-" ]; then target=$(git rev-parse HEAD 2>/dev/null); else target=$(git rev-parse --verify "$commit^{commit}" 2>/dev/null); fi
  if [ -z "$target" ]; then emit_str error "save-not-found"; finish; fi
  base=$(git rev-list --parents -n 1 "$target" 2>/dev/null | awk '{print $2}')
  [ -n "$base" ] || base=4b825dc642cb6eb9a060e54bf8d69288fbee4904
  emit_str base "$base"
  emit_str target "$target"
  emit_cmd saved git show -s --format=%s%x00%ct "$target"
  emit_cmd namestatus git diff --name-status -z -M "$base" "$target"
  emit_cmd numstat git diff --numstat -z -M "$base" "$target"
else
  emit_str base ""
  emit_str target ""
  emit_cmd statusz git --no-optional-locks status --porcelain=v1 -z --untracked-files=all
  head=$(git rev-parse HEAD 2>/dev/null)
  emit_str head "$head"
  if [ -n "$head" ]; then
    emit_cmd numstat git diff --numstat -z -M "$head"
  else
    emit_cmd numstat git diff --numstat -z -M
  fi
fi
gitdir=$(git rev-parse --git-dir 2>/dev/null)
case "$gitdir" in /*) ;; *) gitdir="$repo/$gitdir";; esac
op=idle
[ -f "$gitdir/MERGE_HEAD" ] && op=merging
{ [ -d "$gitdir/rebase-apply" ] || [ -d "$gitdir/rebase-merge" ]; } && op=rebasing
[ -f "$gitdir/CHERRY_PICK_HEAD" ] && op=cherry-picking
emit_str operation "$op"
emit_cmd diffraw git diff --no-ext-diff --no-textconv HEAD
finish
"#,
    )
}

/// One file preview.
///
/// input: `<mode>`, `<commit-or-dash>`, `<repo>`, `<file>`, `<old-or-dash>`.
pub fn review_file_script() -> String {
    assemble(
        r#"
IFS= read -r mode || mode=unsaved
IFS= read -r commit || commit=-
IFS= read -r repo || repo=
IFS= read -r file || file=
IFS= read -r oldpath || oldpath=-
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
meta_ok
[ "$oldpath" = "-" ] && oldpath=$file
if [ "$mode" = save ]; then
  if [ "$commit" = "-" ]; then target=$(git rev-parse HEAD 2>/dev/null); else target=$(git rev-parse --verify "$commit^{commit}" 2>/dev/null); fi
  if [ -z "$target" ]; then emit_str error "save-not-found"; finish; fi
  base=$(git rev-list --parents -n 1 "$target" 2>/dev/null | awk '{print $2}')
  [ -n "$base" ] || base=4b825dc642cb6eb9a060e54bf8d69288fbee4904
  git diff --no-color --no-ext-diff --no-textconv --unified=0 -M "$base" "$target" -- "$oldpath" "$file" > "$tmp/diff" 2>/dev/null || true
  emit_file diff "$tmp/diff"
  git show "$base:$oldpath" > "$tmp/old" 2>/dev/null || true
  emit_file blob-old "$tmp/old"
  git show "$target:$file" > "$tmp/new" 2>/dev/null || true
  emit_file blob-new "$tmp/new"
else
  head=$(git rev-parse HEAD 2>/dev/null)
  if [ -n "$head" ]; then
    git diff --no-color --no-ext-diff --no-textconv --unified=0 -M "$head" -- "$oldpath" "$file" > "$tmp/diff" 2>/dev/null || true
    git show "$head:$oldpath" > "$tmp/old" 2>/dev/null || true
  else
    : > "$tmp/diff"
    : > "$tmp/old"
  fi
  emit_file diff "$tmp/diff"
  emit_file blob-old "$tmp/old"
  cat "$file" > "$tmp/new" 2>/dev/null || true
  emit_file blob-new "$tmp/new"
fi
finish
"#,
    )
}

/// One read-only history page query.
///
/// input (one item per line): `<repo>`, `<anchor-or-dash>`,
/// `<lastTimestamp-or-dash>`, `<lastHash-or-dash>`, `<limit>`.
///
/// output sections: `meta`, optional `state` (`unborn`), `error`, `anchor`,
/// `commits` (shared `\x1f`-separated log format, one record per line), `done`.
pub fn history_script() -> String {
    assemble(
        r#"
IFS= read -r repo || repo=
IFS= read -r anchor || anchor=-
IFS= read -r last_ts || last_ts=-
IFS= read -r last_hash || last_hash=-
IFS= read -r limit || limit=50
case "$limit" in ''|*[!0-9]*) limit=50;; esac
[ "$limit" -ge 1 ] 2>/dev/null || limit=1
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
if ! git rev-parse --git-dir >/dev/null 2>&1; then
  emit_str meta "exit=2 git=- truncated=0"
  finish
fi
meta_ok
if [ "$anchor" = "-" ]; then
  resolved=$(git rev-parse --verify 'HEAD^{commit}' 2>/dev/null)
  if [ -z "$resolved" ]; then
    emit_str state "unborn"
    finish
  fi
  anchor=$resolved
else
  case "$anchor" in ''|*[!0-9a-fA-F]*) emit_str error "history-changed"; finish;; esac
  resolved=$(git rev-parse --verify "$anchor^{commit}" 2>/dev/null)
  if [ -z "$resolved" ]; then
    emit_str error "history-changed"
    finish
  fi
  anchor=$resolved
fi
if [ "$last_ts" != "-" ]; then
  case "$last_ts" in ''|*[!0-9]*) emit_str error "history-cursor-invalid"; finish;; esac
  case "$last_hash" in ''|*[!0-9a-fA-F]*) emit_str error "history-cursor-invalid"; finish;; esac
fi
emit_str anchor "$anchor"
fmt='%H%x1f%h%x1f%an%x1f%ct%x1f%P%x1f%s'
min_ts() {
  awk -F '\037' '$4 ~ /^[0-9]+$/ { if (min == "" || $4 + 0 < min + 0) min = $4 } END { if (min != "") print min }' "$1"
}
: > "$tmp/all"
if [ "$last_ts" != "-" ]; then
  git log "$anchor" --format="$fmt" --since="@$last_ts" --until="@$last_ts" >> "$tmp/all" 2>/dev/null || true
  if [ "$last_ts" -gt 0 ]; then
    older=$((last_ts - 1))
    git log "$anchor" --format="$fmt" --until="@$older" --max-count="$limit" > "$tmp/older" 2>/dev/null || true
    cat "$tmp/older" >> "$tmp/all"
    cutoff=$(min_ts "$tmp/older")
    if [ -n "$cutoff" ]; then
      git log "$anchor" --format="$fmt" --since="@$cutoff" --until="@$cutoff" >> "$tmp/all" 2>/dev/null || true
    fi
  fi
else
  git log "$anchor" --format="$fmt" --max-count="$limit" > "$tmp/primary" 2>/dev/null || true
  cat "$tmp/primary" >> "$tmp/all"
  cutoff=$(min_ts "$tmp/primary")
  if [ -n "$cutoff" ]; then
    git log "$anchor" --format="$fmt" --since="@$cutoff" --until="@$cutoff" >> "$tmp/all" 2>/dev/null || true
  fi
fi
awk -F '\037' -v last_ts="$last_ts" -v last_hash="$last_hash" '
  NF < 6 { next }
  last_ts != "-" {
    ts = $4 + 0
    lt = last_ts + 0
    if (ts > lt) next
    if (ts == lt && tolower($1) <= tolower(last_hash)) next
  }
  { print }
' "$tmp/all" \
  | sort -t "$(printf '\037')" -k4,4nr -k1,1 \
  | awk -F '\037' -v limit="$limit" '!seen[$1]++ { print; count++; if (count >= limit) exit }' > "$tmp/commits"
emit_file commits "$tmp/commits"
finish
"#,
    )
}

/// Local branch names for one repository (one per line).
pub fn branches_script() -> String {
    assemble(
        r#"
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
meta_ok
emit_cmd branches git for-each-ref --format='%(refname:short)' refs/heads
finish
"#,
    )
}

/// One guarded action. The action is validated against a fixed set in shell.
///
/// input: `<action>`, `<repo>`.
pub fn action_script() -> String {
    assemble(
        r#"
IFS= read -r action || action=
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
meta_ok
case "$action" in
  fetch) emit_cmd output git fetch --prune ;;
  pull) emit_cmd output git pull --ff-only ;;
  push) emit_cmd output git push ;;
  stash) emit_cmd output git stash push --include-untracked ;;
  stash_pop) emit_cmd output git stash pop ;;
  checkout:*) emit_cmd output git switch "${action#checkout:}" ;;
  *) emit_str output "Unsupported action: $action" ;;
esac
finish
"#,
    )
}

/// One commit. input: `<repo>`, then the message on the remaining lines.
pub fn commit_script() -> String {
    assemble(
        r#"
IFS= read -r repo || repo=
if [ -z "$repo" ] || ! cd "$repo" 2>/dev/null; then
  emit_str meta "exit=1 git=- truncated=0"
  finish
fi
cat > "$tmp/message"
if [ ! -s "$tmp/message" ]; then
  emit_str meta "exit=3 git=- truncated=0"
  emit_str error "There are no changes to save."
  finish
fi
meta_ok
emit_cmd output git add -A
emit_cmd commit git commit -F "$tmp/message"
emit_cmd head git rev-parse HEAD
finish
"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_script_emits_meta_and_done() {
        for script in [
            discovery_script(),
            refresh_script(),
            changes_script(),
            review_project_script(),
            review_file_script(),
            history_script(),
            branches_script(),
            action_script(),
            commit_script(),
        ] {
            assert!(script.contains("@@%s %s"));
            assert!(script.contains("emit_str meta"));
            assert!(script.contains("finish"));
        }
    }

    #[test]
    fn scripts_never_interpolate_user_paths() {
        for script in [
            discovery_script(),
            refresh_script(),
            review_project_script(),
            review_file_script(),
            history_script(),
        ] {
            assert!(!script.contains("{repo}"));
            assert!(!script.contains("{root}"));
            assert!(script.contains("IFS= read -r"));
        }
    }

    fn run_script(script: &str, stdin: &str) -> String {
        use std::io::Write;
        use std::process::{Command, Stdio};
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("sh must be installed");
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        String::from_utf8_lossy(&output.stdout).to_string()
    }

    fn section(stdout: &str, name: &str) -> Option<String> {
        let marker = format!("@@{name} ");
        let start = stdout.find(&marker)?;
        let rest = &stdout[start + marker.len()..];
        let newline = rest.find('\n')?;
        let length: usize = rest[..newline].parse().ok()?;
        let body = &rest[newline + 1..];
        Some(body[..length.min(body.len())].to_string())
    }

    fn git(dir: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {args:?} failed");
    }

    fn init_repo(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.com"]);
    }

    #[test]
    fn history_script_frames_meta_state_anchor_commits_and_done() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        init_repo(&repo);
        git(
            &repo,
            &["commit", "--allow-empty", "--allow-empty-message", "-m", ""],
        );

        let valid = run_script(
            &history_script(),
            &format!("{}\n-\n-\n-\n50\n", repo.display()),
        );
        assert!(section(&valid, "meta").unwrap().contains("exit=0"));
        assert_eq!(section(&valid, "anchor").unwrap().trim().len(), 40);
        let commits = section(&valid, "commits").unwrap();
        let parsed = crate::history::parse_log_records(&commits);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].message, "");
        assert!(parsed[0].is_root);
        assert!(valid.ends_with("@@done 0\n"));

        let unborn = temp.path().join("unborn");
        init_repo(&unborn);
        let unborn_out = run_script(
            &history_script(),
            &format!("{}\n-\n-\n-\n50\n", unborn.display()),
        );
        assert_eq!(section(&unborn_out, "state").unwrap().trim(), "unborn");
        assert!(section(&unborn_out, "anchor").is_none());
    }

    #[test]
    fn history_script_validates_repo_anchor_and_cursor_errors() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        init_repo(&repo);
        git(&repo, &["commit", "--allow-empty", "-m", "first"]);
        let head = std::process::Command::new("git")
            .current_dir(&repo)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        let head = String::from_utf8_lossy(&head.stdout).trim().to_string();

        let missing = temp.path().join("missing");
        let missing_out = run_script(
            &history_script(),
            &format!("{}\n-\n-\n-\n50\n", missing.display()),
        );
        assert!(section(&missing_out, "meta").unwrap().contains("exit=1"));

        let plain = temp.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let plain_out = run_script(
            &history_script(),
            &format!("{}\n-\n-\n-\n50\n", plain.display()),
        );
        assert!(section(&plain_out, "meta").unwrap().contains("exit=2"));

        let bad_anchor = run_script(
            &history_script(),
            &format!(
                "{}\n{}\n-\n-\n50\n",
                repo.display(),
                "0000000000000000000000000000000000000000"
            ),
        );
        assert_eq!(
            section(&bad_anchor, "error").unwrap().trim(),
            "history-changed"
        );
        assert!(section(&bad_anchor, "anchor").is_none());

        let bad_cursor = run_script(
            &history_script(),
            &format!("{}\n{}\nnot-a-number\n{}\n50\n", repo.display(), head, head),
        );
        assert_eq!(
            section(&bad_cursor, "error").unwrap().trim(),
            "history-cursor-invalid"
        );
    }

    #[test]
    fn history_script_never_interpolates_user_data_and_respects_limit() {
        let script = history_script();
        assert!(!script.contains("{repo}"));
        assert!(!script.contains("{anchor}"));
        assert!(script.contains("IFS= read -r repo"));
        assert!(script.contains("IFS= read -r anchor"));
        assert!(script.contains("IFS= read -r last_ts"));
        assert!(script.contains("IFS= read -r last_hash"));
        assert!(script.contains("IFS= read -r limit"));

        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        init_repo(&repo);
        for index in 0..5 {
            std::fs::write(repo.join("f.txt"), format!("{index}\n")).unwrap();
            git(&repo, &["add", "."]);
            git(&repo, &["commit", "-m", &format!("commit {index}")]);
        }
        let out = run_script(
            &history_script(),
            &format!("{}\n-\n-\n-\n2\n", repo.display()),
        );
        let parsed = crate::history::parse_log_records(&section(&out, "commits").unwrap());
        assert_eq!(parsed.len(), 2);
    }
}
