//! Thin Tauri delegators for machine configuration and discovery.

use crate::config::ConfigManager;
use crate::events::MachineStateEvent;
use crate::machines::MachineRegistry;
use crate::models::{AppConfig, Machine, MachineRemovalReport, Repository};
use crate::monitor::VisibilityRegistry;
use crate::service;
use crate::watcher::EventBus;
use serde::Serialize;
use std::sync::Arc;
use tauri::State;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveMachineResponse {
    pub config: AppConfig,
    pub report: MachineRemovalReport,
}

#[tauri::command]
pub fn get_machines(config: State<'_, ConfigManager>) -> Result<Vec<Machine>, String> {
    service::get_machines(config.inner())
}

#[tauri::command]
pub async fn add_machine(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    name: String,
    target: String,
    connect_command: Option<String>,
) -> Result<AppConfig, String> {
    service::add_machine(
        config.inner(),
        registry.inner(),
        name,
        target,
        connect_command,
    )
    .await
}

#[tauri::command]
pub async fn update_machine(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    id: String,
    name: String,
    target: String,
    connect_command: Option<String>,
) -> Result<AppConfig, String> {
    service::update_machine(
        config.inner(),
        registry.inner(),
        id,
        name,
        target,
        connect_command,
    )
    .await
}

#[tauri::command]
pub async fn remove_machine(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    id: String,
) -> Result<RemoveMachineResponse, String> {
    let (config, report) = service::remove_machine(config.inner(), registry.inner(), id).await?;
    Ok(RemoveMachineResponse { config, report })
}

#[tauri::command]
pub async fn check_machine(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    id: String,
) -> Result<MachineStateEvent, String> {
    service::check_machine(config.inner(), registry.inner(), id).await
}

#[tauri::command]
pub async fn discover_machine_repositories(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
    event_bus: State<'_, EventBus>,
    machine_id: String,
    max_depth: usize,
) -> Result<Vec<Repository>, String> {
    service::discover_machine_repositories(
        config.inner(),
        registry.inner(),
        machine_id,
        max_depth,
        Arc::new(event_bus.inner().clone()),
    )
    .await
}

#[tauri::command]
pub fn list_repositories(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
) -> Result<Vec<Repository>, String> {
    service::list_repositories(config.inner(), registry.inner())
}

#[tauri::command]
pub fn refresh_all_repositories(
    config: State<'_, ConfigManager>,
    registry: State<'_, Arc<MachineRegistry>>,
) -> Result<serde_json::Value, String> {
    service::refresh_all_repositories(config.inner(), registry.inner())
}

#[tauri::command]
pub fn set_visibility(
    visibility: State<'_, Arc<VisibilityRegistry>>,
    client_id: String,
    app_visible: bool,
    visible_repo_keys: Vec<String>,
    open_repo_key: Option<String>,
) -> Result<(), String> {
    service::set_visibility(
        visibility.inner(),
        client_id,
        app_visible,
        visible_repo_keys,
        open_repo_key,
    );
    Ok(())
}
