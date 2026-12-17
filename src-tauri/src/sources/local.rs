//! Local implementation of [`RepositorySource`]: today's `GitRunner` path.

use async_trait::async_trait;
use std::path::{Path, PathBuf};

use super::{HistorySourceChunk, RepoKey, RepositorySource, SourceError};
use crate::git_log::GitObserver;
use crate::git_runner::GitRunner;
use crate::history::HistoryCursor;
use crate::models::{FileChange, OperationResult, Repository};
use crate::review::{FilePreview, ProjectComparison, ReviewFileRequest, ReviewProjectRequest};
use crate::scanner::RepoScanner;

#[derive(Default)]
pub struct LocalSource;

impl LocalSource {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl RepositorySource for LocalSource {
    async fn refresh(&self, key: &RepoKey, group_ids: Vec<String>) -> Repository {
        RepoScanner::inspect_repository(&PathBuf::from(&key.path), group_ids).await
    }

    async fn list_changes(&self, key: &RepoKey) -> Vec<FileChange> {
        GitRunner::list_changes(Path::new(&key.path)).await
    }

    async fn list_branches(&self, key: &RepoKey) -> Vec<String> {
        GitRunner::list_local_branches(Path::new(&key.path)).await
    }

    async fn review_project(
        &self,
        request: ReviewProjectRequest,
    ) -> Result<ProjectComparison, SourceError> {
        crate::review::review_project(request)
            .await
            .map_err(SourceError::new)
    }

    async fn review_file(&self, request: ReviewFileRequest) -> Result<FilePreview, SourceError> {
        crate::review::review_file(request)
            .await
            .map_err(SourceError::new)
    }

    async fn history_page(
        &self,
        key: &RepoKey,
        cursor: Option<&HistoryCursor>,
        limit: usize,
    ) -> Result<HistorySourceChunk, SourceError> {
        GitRunner::history_page(Path::new(&key.path), cursor, limit).await
    }

    async fn state_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        Ok(GitRunner::state_token(Path::new(&key.path)).await)
    }

    async fn content_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        Ok(GitRunner::content_token(Path::new(&key.path)).await)
    }

    async fn execute_action(
        &self,
        key: &RepoKey,
        action: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        GitRunner::execute_action(Path::new(&key.path), action, observer).await
    }

    async fn checkout_branch(
        &self,
        key: &RepoKey,
        branch: &str,
        auto_stash: bool,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        GitRunner::checkout_branch(Path::new(&key.path), branch, auto_stash, observer).await
    }

    async fn commit(
        &self,
        key: &RepoKey,
        message: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        GitRunner::commit_changes(Path::new(&key.path), message, observer).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistoryCursor;
    use crate::sources::repository_id;
    use std::fs;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(dir)
            .args(args)
            .status()
            .expect("git must be installed");
        assert!(status.success(), "git {args:?} failed");
    }

    fn init_history_repo(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.com"]);
        fs::write(dir.join("root.txt"), "root\n").unwrap();
        git(dir, &["add", "."]);
        git(dir, &["-c", "commit.gpgsign=false", "commit", "-m", "root"]);
    }

    #[tokio::test]
    async fn local_history_page_handles_unborn_root_merge_and_paging() {
        let temp = tempfile::tempdir().unwrap();
        let unborn = temp.path().join("unborn");
        fs::create_dir_all(&unborn).unwrap();
        git(&unborn, &["init", "-b", "main"]);
        let unborn_key = RepoKey::parse(&unborn.to_string_lossy()).unwrap();
        let empty = LocalSource::new()
            .history_page(&unborn_key, None, 50)
            .await
            .unwrap();
        assert_eq!(empty.anchor, None);
        assert!(empty.commits.is_empty());

        let repo = temp.path().join("repo");
        init_history_repo(&repo);
        let key = RepoKey::parse(&repo.to_string_lossy()).unwrap();
        let root_chunk = LocalSource::new()
            .history_page(&key, None, 50)
            .await
            .unwrap();
        assert_eq!(root_chunk.commits.len(), 1);
        assert!(root_chunk.commits[0].is_root);

        git(&repo, &["checkout", "-b", "feature"]);
        fs::write(repo.join("feature.txt"), "feature\n").unwrap();
        git(&repo, &["add", "."]);
        git(
            &repo,
            &["-c", "commit.gpgsign=false", "commit", "-m", "feature"],
        );
        git(&repo, &["checkout", "main"]);
        fs::write(repo.join("main.txt"), "main\n").unwrap();
        git(&repo, &["add", "."]);
        git(
            &repo,
            &["-c", "commit.gpgsign=false", "commit", "-m", "main"],
        );
        git(
            &repo,
            &[
                "-c",
                "commit.gpgsign=false",
                "merge",
                "--no-ff",
                "feature",
                "-m",
                "merge",
            ],
        );

        let source = LocalSource::new();
        let first = source.history_page(&key, None, 2).await.unwrap();
        assert_eq!(first.commits.len(), 2);
        let anchor = first.anchor.clone().unwrap();
        let last = first.commits.last().unwrap().clone();
        let cursor = HistoryCursor {
            anchor: anchor.clone(),
            last_timestamp: Some(last.timestamp),
            last_hash: Some(last.hash.clone()),
        };
        let second = source.history_page(&key, Some(&cursor), 2).await.unwrap();
        assert_eq!(second.anchor.as_deref(), Some(anchor.as_str()));
        assert_eq!(second.commits.len(), 2);
        assert!(second.commits.iter().all(|commit| commit.hash != last.hash));
        let mut all = first.commits;
        all.extend(second.commits);
        assert_eq!(all.len(), 4);
        assert!(all.iter().any(|commit| commit.is_merge));
        assert!(all.iter().any(|commit| commit.is_root));

        let missing = temp.path().join("missing");
        let missing_key = RepoKey::parse(&missing.to_string_lossy()).unwrap();
        let error = source
            .history_page(&missing_key, None, 50)
            .await
            .unwrap_err();
        assert_eq!(error.code, "not-a-repository");
    }

    #[tokio::test]
    async fn local_key_is_unchanged_and_stays_unlabelled() {
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let key = RepoKey::parse(&repo.to_string_lossy()).unwrap();

        let row = LocalSource::new().refresh(&key, vec!["grp".into()]).await;
        assert_eq!(row.path, repo.to_string_lossy());
        assert_eq!(row.id, repository_id(&row.path));
        assert!(row.machine.is_none());
        assert!(row.machine_id.is_none());
        assert!(row.is_accessible);

        let token = LocalSource::new().state_token(&key).await.unwrap();
        assert!(!token.is_empty());
        assert_eq!(token.len(), 36);
    }
}
