//! Repository-source seam: one trait, a local implementation, a remote one.
//!
//! Every request in the app now carries a [`RepoKey`]: a bare absolute path for
//! a repository on this computer, or `machine-name:absolute-path` for one on a
//! saved machine (specs/006, research R2). Transports and components never parse
//! a key; the [`SourceRegistry`] resolves it once.

pub mod local;
pub mod remote;

#[cfg(test)]
mod parity_tests;

use async_trait::async_trait;
use std::sync::Arc;

use crate::git_log::GitObserver;
use crate::models::{FileChange, GitRepoState, OperationResult, RemoteInfo, Repository};
use crate::review::{FilePreview, ProjectComparison, ReviewFileRequest, ReviewProjectRequest};

pub use crate::history::{HistoryCursor, HistorySourceChunk};

/// Maps a source error code to the stable history error code list (contract C4/C6).
pub fn stable_history_error_code(code: &str) -> &'static str {
    match code {
        "not-a-repository" => "not-a-repository",
        "machine-unreachable" => "machine-unreachable",
        "machine-auth-required" => "machine-auth-required",
        "machine-host-key-unknown" => "machine-host-key-unknown",
        "machine-timeout" => "machine-timeout",
        "machine-git-missing" => "machine-git-missing",
        "machine-folder-unreadable" => "machine-folder-unreadable",
        "history-changed" => "history-changed",
        "history-timeout" => "history-timeout",
        "machine-not-found" => "machine-unreachable",
        "path-unsupported" => "not-a-repository",
        _ => "not-a-repository",
    }
}

/// A parsed repository identity (specs/006, data-model E4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoKey {
    /// Machine **name** (not id) for a remote key; `None` = this computer.
    pub machine: Option<String>,
    /// Absolute path on the owning machine.
    pub path: String,
}

impl RepoKey {
    /// Parses and validates a raw key. Error code: `path-unsupported`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.is_empty() {
            return Err("path-unsupported".to_string());
        }
        if raw.contains('\0') || raw.contains('\n') || raw.contains('\r') {
            return Err("path-unsupported".to_string());
        }

        if raw.starts_with('/') {
            return Ok(Self {
                machine: None,
                path: raw.to_string(),
            });
        }

        let (machine, path) = raw.split_once(':').ok_or("path-unsupported")?;
        if machine.is_empty() || path.is_empty() || !path.starts_with('/') {
            return Err("path-unsupported".to_string());
        }
        if machine.starts_with('/') {
            return Err("path-unsupported".to_string());
        }
        Ok(Self {
            machine: Some(machine.to_string()),
            path: path.to_string(),
        })
    }

    pub fn is_local(&self) -> bool {
        self.machine.is_none()
    }

    pub fn format(&self) -> String {
        match &self.machine {
            Some(machine) => format!("{machine}:{}", self.path),
            None => self.path.clone(),
        }
    }

    /// The key form a remote row uses for a machine name and path.
    pub fn remote(machine: &str, path: &str) -> Self {
        Self {
            machine: Some(machine.to_string()),
            path: path.to_string(),
        }
    }
}

/// Stable error carrying one R7 code plus an optional technical detail.
#[derive(Debug, Clone)]
pub struct SourceError {
    pub code: String,
    pub detail: Option<String>,
    pub machine: Option<String>,
}

impl SourceError {
    pub fn new(code: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: None,
            machine: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn with_machine(mut self, machine: impl Into<String>) -> Self {
        self.machine = Some(machine.into());
        self
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)
    }
}

impl std::error::Error for SourceError {}

impl From<String> for SourceError {
    fn from(code: String) -> Self {
        SourceError::new(code)
    }
}

impl From<&str> for SourceError {
    fn from(code: &str) -> Self {
        SourceError::new(code)
    }
}

/// Raw command output used to build a [`GitRepoState`] identically for both
/// sources (parity guarantee, research R10).
#[derive(Debug, Default, Clone)]
pub struct RawRepoState {
    /// `git rev-parse --abbrev-ref HEAD`, or `HEAD` when unavailable.
    pub branch: String,
    /// `git status --porcelain=v1`.
    pub status: String,
    /// `git log -1 --format=%h%x09%s`.
    pub head_log: String,
    /// `git remote -v`.
    pub remotes: String,
    pub ahead: usize,
    pub behind: usize,
    /// `idle | merging | rebasing | cherry-picking`.
    pub operation: String,
}

/// Pure state builder shared by `GitRunner::get_repo_state` and `RemoteSource`.
pub fn build_repo_state(raw: &RawRepoState) -> GitRepoState {
    let is_detached_head = raw.branch == "HEAD" || raw.branch.is_empty();
    let current_branch = if is_detached_head {
        "HEAD (detached)".to_string()
    } else {
        raw.branch.clone()
    };
    let (modified, untracked, staged, conflicts) = parse_status_counts(&raw.status);
    let (hash, message) = parse_head_log(&raw.head_log);

    GitRepoState {
        current_branch,
        is_detached_head,
        head_commit_hash: hash,
        head_commit_message: message,
        is_clean: modified == 0 && untracked == 0 && staged == 0 && !conflicts,
        ahead_count: if is_detached_head { 0 } else { raw.ahead },
        behind_count: if is_detached_head { 0 } else { raw.behind },
        modified_files: modified,
        untracked_files: untracked,
        staged_files: staged,
        has_conflicts: conflicts,
        operation_state: raw.operation.clone(),
        remotes: parse_remotes(&raw.remotes),
    }
}

pub fn parse_status_counts(status: &str) -> (usize, usize, usize, bool) {
    let mut modified = 0;
    let mut untracked = 0;
    let mut staged = 0;
    let mut has_conflicts = false;

    for line in status.lines() {
        if line.len() < 2 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;

        if x == 'U' || y == 'U' || (x == 'A' && y == 'A') || (x == 'D' && y == 'D') {
            has_conflicts = true;
        }
        if x == '?' && y == '?' {
            untracked += 1;
        } else {
            if x != ' ' && x != '?' {
                staged += 1;
            }
            if y != ' ' && y != '?' {
                modified += 1;
            }
        }
    }
    (modified, untracked, staged, has_conflicts)
}

pub fn parse_head_log(log: &str) -> (String, String) {
    let mut parts = log.splitn(2, '\t');
    let hash = parts.next().unwrap_or("").to_string();
    let message = parts.next().unwrap_or("").to_string();
    (hash, message)
}

pub fn parse_remotes(raw: &str) -> Vec<RemoteInfo> {
    let mut list = Vec::new();
    for line in raw.lines() {
        if line.ends_with("(fetch)") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                list.push(RemoteInfo {
                    name: parts[0].to_string(),
                    url: parts[1].to_string(),
                });
            }
        }
    }
    list
}

/// Parses `git status --porcelain=v1 --untracked-files=all` into `FileChange`s.
pub fn parse_file_changes(status: &str) -> Vec<FileChange> {
    status
        .lines()
        .filter_map(|line| {
            if line.len() < 4 {
                return None;
            }
            let code = &line[..2];
            let raw_path = line[3..].trim();
            let path = raw_path
                .rsplit(" -> ")
                .next()
                .unwrap_or(raw_path)
                .trim_matches('"')
                .to_string();
            if path.is_empty() {
                return None;
            }
            let status = if code.contains('U') || code == "AA" || code == "DD" {
                "conflict"
            } else if code == "??" || code.contains('A') {
                "new"
            } else if code.contains('R') {
                "renamed"
            } else if code.contains('D') {
                "deleted"
            } else {
                "modified"
            };
            Some(FileChange {
                path,
                status: status.to_string(),
            })
        })
        .collect()
}

/// Stable guard token over HEAD + branch + index + tracked status (R6).
pub fn compute_state_token(head: &[u8], branch: &[u8], index: &[u8], status: &[u8]) -> String {
    let mut input = Vec::with_capacity(head.len() + branch.len() + index.len() + status.len() + 4);
    input.extend_from_slice(head);
    input.push(0);
    input.extend_from_slice(branch);
    input.push(0);
    input.extend_from_slice(index);
    input.push(0);
    input.extend_from_slice(status);
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, &input).to_string()
}

/// Bounded content digest for the open comparison (R6).
pub fn hash_bytes(bytes: &[u8]) -> String {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, bytes).to_string()
}

/// Deterministic row id from a key, so selection survives refreshes.
pub fn repository_id(key: &str) -> String {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_OID, key.as_bytes()).to_string()
}

/// Everything the app asks of a repository. Local and remote implement it.
#[async_trait]
pub trait RepositorySource: Send + Sync {
    async fn refresh(&self, key: &RepoKey, group_ids: Vec<String>) -> Repository;
    async fn list_changes(&self, key: &RepoKey) -> Vec<FileChange>;
    async fn list_branches(&self, key: &RepoKey) -> Vec<String>;
    async fn review_project(
        &self,
        request: ReviewProjectRequest,
    ) -> Result<ProjectComparison, SourceError>;
    async fn review_file(&self, request: ReviewFileRequest) -> Result<FilePreview, SourceError>;
    async fn history_page(
        &self,
        key: &RepoKey,
        cursor: Option<&HistoryCursor>,
        limit: usize,
    ) -> Result<HistorySourceChunk, SourceError>;
    async fn state_token(&self, key: &RepoKey) -> Result<String, SourceError>;
    async fn content_token(&self, key: &RepoKey) -> Result<String, SourceError>;
    async fn execute_action(
        &self,
        key: &RepoKey,
        action: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult;
    async fn checkout_branch(
        &self,
        key: &RepoKey,
        branch: &str,
        auto_stash: bool,
        observer: &dyn GitObserver,
    ) -> OperationResult;
    async fn commit(
        &self,
        key: &RepoKey,
        message: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult;
}

/// Resolves a key to its source; the only place that inspects `machine`.
pub struct SourceRegistry {
    local: Arc<dyn RepositorySource>,
    remote: Arc<dyn RepositorySource>,
}

impl SourceRegistry {
    pub fn new(local: Arc<dyn RepositorySource>, remote: Arc<dyn RepositorySource>) -> Self {
        Self { local, remote }
    }

    pub fn resolve(&self, key: &RepoKey) -> &Arc<dyn RepositorySource> {
        if key.is_local() {
            &self.local
        } else {
            &self.remote
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_local_and_remote_keys() {
        let local = RepoKey::parse("/srv/shops/shop-a").unwrap();
        assert!(local.is_local());
        assert_eq!(local.format(), "/srv/shops/shop-a");

        let remote = RepoKey::parse("build-box:/srv/shops/shop-a").unwrap();
        assert_eq!(remote.machine.as_deref(), Some("build-box"));
        assert_eq!(remote.path, "/srv/shops/shop-a");
        assert_eq!(remote.format(), "build-box:/srv/shops/shop-a");

        // The first colon splits; a later colon belongs to the path.
        let tricky = RepoKey::parse("box:/srv/a:b").unwrap();
        assert_eq!(tricky.machine.as_deref(), Some("box"));
        assert_eq!(tricky.path, "/srv/a:b");
    }

    #[test]
    fn rejects_empty_relative_and_unsupported_keys() {
        for raw in [
            "",
            "relative/path",
            "box:relative",
            ":srv/x",
            "box:",
            "/srv/a\nb",
            "/srv/a\u{0}b",
        ] {
            assert_eq!(RepoKey::parse(raw).unwrap_err(), "path-unsupported");
        }
    }

    #[test]
    fn state_token_is_stable_and_sensitive() {
        let a = compute_state_token(b"abc", b"main", b"idx", b"status");
        let b = compute_state_token(b"abc", b"main", b"idx", b"status");
        let c = compute_state_token(b"abd", b"main", b"idx", b"status");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn builds_state_from_raw_output_like_the_local_reader() {
        let state = build_repo_state(&RawRepoState {
            branch: "main".into(),
            status: " M a.txt\n?? new.txt\n".into(),
            head_log: "abc123\tinitial".into(),
            remotes:
                "origin\tgit@example.com:x.git (fetch)\norigin\tgit@example.com:x.git (push)\n"
                    .into(),
            ahead: 1,
            behind: 2,
            operation: "idle".into(),
        });
        assert_eq!(state.current_branch, "main");
        assert_eq!(state.modified_files, 1);
        assert_eq!(state.untracked_files, 1);
        assert!(!state.is_clean);
        assert_eq!(state.ahead_count, 1);
        assert_eq!(state.behind_count, 2);
        assert_eq!(state.remotes.len(), 1);
    }
}
