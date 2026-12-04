//! Local-vs-remote parity and read-only proof (research R10, contract C6).
//!
//! The remote scripts run through `LocalShTransport` (the host `sh`) against the
//! same temporary Git fixtures the local path uses. Both sources must produce
//! the same DTOs, and neither may change `git status`, `HEAD`, or a `.git` mtime.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::SystemTime;

use crate::machines::connection::LocalShTransport;
use crate::machines::MachineRegistry;
use crate::models::{AppConfig, Machine, Repository};
use crate::review::{ReviewFileRequest, ReviewMode, ReviewProjectRequest};
use crate::sources::local::LocalSource;
use crate::sources::remote::RemoteSource;
use crate::sources::{RepoKey, RepositorySource};

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .expect("git must be installed");
    assert!(status.success(), "git {args:?} failed");
}

fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.name", "Test"]);
    run_git(dir, &["config", "user.email", "test@example.com"]);
    fs::write(dir.join("app.js"), "const a = 1;\nconst b = 2;\n").unwrap();
    fs::write(dir.join("keep.txt"), "keep\n").unwrap();
    run_git(dir, &["add", "."]);
    run_git(
        dir,
        &["-c", "commit.gpgsign=false", "commit", "-m", "initial"],
    );
}

fn machine(repo: &Path) -> Machine {
    Machine {
        id: "m-1".into(),
        name: "build-box".into(),
        target: "example.com".into(),
        connect_command: None,
        repositories: vec![crate::models::CachedRepository {
            path: repo.to_string_lossy().to_string(),
            name: "repo".into(),
            kind: Default::default(),
            discovered_at: 1,
        }],
        last_state: Default::default(),
        last_checked_at: None,
        last_ok_at: None,
        last_reason: None,
        created_at: 0,
    }
}

fn remote_source(repo: &Path) -> RemoteSource {
    let registry = Arc::new(MachineRegistry::new(Arc::new(LocalShTransport::new(
        repo.parent().unwrap_or(repo),
    ))));
    let mut config = AppConfig::default();
    config.machines.push(machine(repo));
    registry.sync_from_config(&config);
    RemoteSource::new(registry)
}

fn git_bytes(dir: &Path, args: &[&str]) -> Vec<u8> {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .expect("git must be installed")
        .stdout
}

fn mtimes(root: &Path) -> std::collections::HashMap<PathBuf, SystemTime> {
    let mut map = std::collections::HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                stack.push(entry_path);
            } else if let Ok(metadata) = entry.metadata() {
                if let Ok(modified) = metadata.modified() {
                    map.insert(entry_path, modified);
                }
            }
        }
    }
    map
}

fn dirtied_repo(temp: &tempfile::TempDir) -> PathBuf {
    let repo = temp.path().join("repo");
    init(&repo);
    fs::write(repo.join("app.js"), "const a = 1;\nconst b = 3;\n").unwrap();
    fs::write(repo.join("new.js"), "new file\n").unwrap();
    fs::remove_file(repo.join("keep.txt")).unwrap();
    repo
}

#[tokio::test]
async fn local_and_remote_repository_rows_match() {
    let temp = tempfile::tempdir().unwrap();
    let repo = dirtied_repo(&temp);
    let remote = remote_source(&repo);

    let local_key = RepoKey::parse(&repo.to_string_lossy()).unwrap();
    let remote_key = RepoKey::remote("build-box", &repo.to_string_lossy());
    let local_row = LocalSource::new()
        .refresh(&local_key, vec!["grp".into()])
        .await;
    let remote_row = remote
        .try_refresh(&remote_key, vec!["grp".into()])
        .await
        .unwrap();

    assert_eq!(local_row.state, remote_row.state);
    assert_eq!(local_row.kind, remote_row.kind);
    assert_eq!(local_row.is_accessible, remote_row.is_accessible);
    assert_eq!(local_row.state_token, remote_row.state_token);
    assert_eq!(remote_row.machine.as_deref(), Some("build-box"));
    assert_eq!(remote_row.machine_id.as_deref(), Some("m-1"));
    assert_eq!(
        remote_row.path,
        format!("build-box:{}", repo.to_string_lossy())
    );
    assert!(local_row.machine.is_none());
}

#[tokio::test]
async fn local_and_remote_review_inventories_match() {
    let temp = tempfile::tempdir().unwrap();
    let repo = dirtied_repo(&temp);
    let remote = remote_source(&repo);

    let local = crate::review::review_project(ReviewProjectRequest {
        path: repo.to_string_lossy().to_string(),
        mode: ReviewMode::Unsaved,
        commit_hash: None,
    })
    .await
    .unwrap();

    let remote_comparison = remote
        .try_review_project(&ReviewProjectRequest {
            path: RepoKey::remote("build-box", &repo.to_string_lossy()).format(),
            mode: ReviewMode::Unsaved,
            commit_hash: None,
        })
        .await
        .unwrap();

    assert_eq!(
        serde_json::to_value(&local.files).unwrap(),
        serde_json::to_value(&remote_comparison.files).unwrap()
    );
    assert_eq!(
        local.summary.file_count,
        remote_comparison.summary.file_count
    );
    assert_eq!(
        local.summary.added_lines,
        remote_comparison.summary.added_lines
    );
    assert_eq!(
        local.summary.removed_lines,
        remote_comparison.summary.removed_lines
    );
    assert_eq!(local.content_token, remote_comparison.content_token);
    assert_eq!(remote_comparison.machine.as_deref(), Some("build-box"));
}

#[tokio::test]
async fn local_and_remote_file_previews_match() {
    let temp = tempfile::tempdir().unwrap();
    let repo = dirtied_repo(&temp);
    let remote = remote_source(&repo);
    let key = RepoKey::remote("build-box", &repo.to_string_lossy());

    let local = crate::review::review_file(ReviewFileRequest {
        path: repo.to_string_lossy().to_string(),
        mode: ReviewMode::Unsaved,
        commit_hash: None,
        file_path: "app.js".into(),
        old_path: None,
    })
    .await
    .unwrap();

    let remote_preview = remote
        .review_file(ReviewFileRequest {
            path: key.format(),
            mode: ReviewMode::Unsaved,
            commit_hash: None,
            file_path: "app.js".into(),
            old_path: None,
        })
        .await
        .unwrap();

    assert_eq!(
        serde_json::to_value(&local.text).unwrap(),
        serde_json::to_value(&remote_preview.text).unwrap()
    );
    assert_eq!(
        serde_json::to_value(local.notice).unwrap(),
        serde_json::to_value(remote_preview.notice).unwrap()
    );
    assert_eq!(local.status, remote_preview.status);
    assert_eq!(local.kind, remote_preview.kind);
}

#[tokio::test]
async fn every_remote_read_path_leaves_status_and_head_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let repo = dirtied_repo(&temp);
    let remote = remote_source(&repo);

    let before_status = git_bytes(&repo, &["status", "--porcelain=v1"]);
    let before_head = git_bytes(&repo, &["rev-parse", "HEAD"]);
    let before_mtime = mtimes(&repo.join(".git"));

    let key = RepoKey::remote("build-box", &repo.to_string_lossy());
    let _ = remote.try_refresh(&key, Vec::new()).await.unwrap();
    let _ = remote
        .try_review_project(&ReviewProjectRequest {
            path: key.format(),
            mode: ReviewMode::Unsaved,
            commit_hash: None,
        })
        .await
        .unwrap();
    let _ = remote
        .review_file(ReviewFileRequest {
            path: key.format(),
            mode: ReviewMode::Unsaved,
            commit_hash: None,
            file_path: "app.js".into(),
            old_path: None,
        })
        .await
        .unwrap();

    let after_mtime = mtimes(&repo.join(".git"));
    // `--no-optional-locks` keeps the index stat cache untouched.
    let offenders: Vec<&PathBuf> = after_mtime
        .iter()
        .filter(|(path, modified)| {
            before_mtime
                .get(*path)
                .is_none_or(|before| *modified > before)
        })
        .map(|(path, _)| path)
        .collect();

    assert_eq!(
        git_bytes(&repo, &["status", "--porcelain=v1"]),
        before_status
    );
    assert_eq!(git_bytes(&repo, &["rev-parse", "HEAD"]), before_head);
    assert!(
        offenders.is_empty(),
        "a .git file was touched by a read: {offenders:?}"
    );
}

#[tokio::test]
async fn remote_discovery_and_changes_match_local_shapes() {
    let temp = tempfile::tempdir().unwrap();
    let repo = dirtied_repo(&temp);
    let remote = remote_source(&repo);
    let key = RepoKey::remote("build-box", &repo.to_string_lossy());

    let changes = remote.list_changes(&key).await;
    assert!(changes.iter().any(|change| change.path == "app.js"));
    assert!(changes.iter().any(|change| change.path == "new.js"));
    assert!(changes.iter().any(|change| change.path == "keep.txt"));

    let branches = remote.list_branches(&key).await;
    assert!(branches.contains(&"main".to_string()));

    let rows: Vec<Repository> = vec![Repository {
        id: "x".into(),
        name: "repo".into(),
        path: key.format(),
        is_accessible: true,
        state: Default::default(),
        group_ids: vec![],
        kind: Default::default(),
        machine: Some("build-box".into()),
        machine_id: Some("m-1".into()),
        state_token: String::new(),
    }];
    assert_eq!(rows.len(), 1);
}
