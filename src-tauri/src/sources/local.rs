//! Local implementation of [`RepositorySource`]: today's `GitRunner` path.

use async_trait::async_trait;
use std::path::{Path, PathBuf};

use super::{RepoKey, RepositorySource, SourceError};
use crate::git_log::GitObserver;
use crate::git_runner::GitRunner;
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
    use crate::sources::repository_id;
    use std::fs;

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
