use crate::config::ConfigManager;
use crate::machines::MachineRegistry;
use crate::models::{
    ActionGuard, BranchInfo, FileChange, GroupActionResult, OperationResult, Repository,
};
use crate::service;
use crate::watcher::{EventBus, WatcherState};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn discover_repositories(
    paths: Vec<String>,
    max_depth: usize,
    config_state: State<'_, ConfigManager>,
    watcher_state: State<'_, WatcherState>,
    event_bus: State<'_, EventBus>,
) -> Result<Vec<Repository>, String> {
    service::discover_repositories(
        config_state.inner(),
        watcher_state.inner(),
        paths,
        max_depth,
        std::sync::Arc::new(event_bus.inner().clone()),
    )
    .await
}

#[tauri::command]
pub async fn refresh_repository(
    config_state: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    path: String,
    group_ids: Vec<String>,
) -> Result<Repository, String> {
    service::refresh_repository(config_state.inner(), registry.inner(), path, group_ids).await
}

#[tauri::command]
pub async fn list_repo_changes(
    registry: State<'_, Arc<MachineRegistry>>,
    path: String,
) -> Result<Vec<FileChange>, String> {
    service::list_repo_changes(registry.inner(), path).await
}

#[tauri::command]
pub async fn commit_repo_changes(
    config_state: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    event_bus: State<'_, EventBus>,
    path: String,
    message: String,
    expected_state_token: Option<String>,
) -> Result<OperationResult, String> {
    Ok(service::commit_repo_changes(
        config_state.inner(),
        registry.inner(),
        path,
        message,
        expected_state_token,
        event_bus.inner(),
    )
    .await)
}

/// Response of the start-generation command: `{ "runId": … }` (contract C1).
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateCommitMessagesResponse {
    pub run_id: String,
}

#[tauri::command]
pub async fn generate_commit_messages(
    repo_paths: Vec<String>,
    run_id: Option<String>,
    config: State<'_, ConfigManager>,
    event_bus: State<'_, EventBus>,
) -> Result<GenerateCommitMessagesResponse, String> {
    let run_id = service::generate_commit_messages(
        repo_paths,
        run_id,
        config.inner(),
        std::sync::Arc::new(event_bus.inner().clone()),
    )?;
    Ok(GenerateCommitMessagesResponse { run_id })
}

#[tauri::command]
pub async fn execute_group_action(
    config_state: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    event_bus: State<'_, EventBus>,
    repo_paths: Vec<String>,
    action: String,
    concurrency_limit: usize,
    guards: Vec<ActionGuard>,
) -> Result<GroupActionResult, String> {
    service::execute_group_action(
        config_state.inner(),
        registry.inner(),
        repo_paths,
        action,
        concurrency_limit,
        guards,
        std::sync::Arc::new(event_bus.inner().clone()),
    )
    .await
}

#[tauri::command]
pub async fn switch_group_branch(
    config_state: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    event_bus: State<'_, EventBus>,
    repo_paths: Vec<String>,
    branch: String,
    auto_stash: bool,
    guards: Vec<ActionGuard>,
) -> Result<GroupActionResult, String> {
    service::switch_group_branch(
        config_state.inner(),
        registry.inner(),
        repo_paths,
        branch,
        auto_stash,
        guards,
        std::sync::Arc::new(event_bus.inner().clone()),
    )
    .await
}

#[tauri::command]
pub async fn list_group_branches(
    registry: State<'_, Arc<MachineRegistry>>,
    repo_paths: Vec<String>,
) -> Result<Vec<BranchInfo>, String> {
    service::list_group_branches(registry.inner(), repo_paths).await
}

/// Thin transport for the read-only commit history query (contract C1).
#[tauri::command]
pub async fn query_history(
    config_state: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    request: crate::history::HistoryRequest,
) -> Result<crate::history::HistoryPage, String> {
    service::query_history(config_state.inner(), registry.inner(), request).await
}

/// Thin transport for the read-only change viewer (contracts/review-commands C1).
#[tauri::command]
pub async fn review_project(
    registry: State<'_, Arc<MachineRegistry>>,
    path: String,
    mode: crate::review::ReviewMode,
    commit_hash: Option<String>,
) -> Result<crate::review::ProjectComparison, String> {
    service::review_project(
        registry.inner(),
        crate::review::ReviewProjectRequest {
            path,
            mode,
            commit_hash,
        },
    )
    .await
}

#[tauri::command]
pub async fn review_file(
    registry: State<'_, Arc<MachineRegistry>>,
    path: String,
    mode: crate::review::ReviewMode,
    commit_hash: Option<String>,
    file_path: String,
    old_path: Option<String>,
) -> Result<crate::review::FilePreview, String> {
    service::review_file(
        registry.inner(),
        crate::review::ReviewFileRequest {
            path,
            mode,
            commit_hash,
            file_path,
            old_path,
        },
    )
    .await
}
