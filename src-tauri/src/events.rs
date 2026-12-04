//! Typed payload of the application event bus.

use crate::commitgen::CommitGenEvent;
use crate::git_log::GitStepEvent;
use crate::models::{GitRepoState, MachineReason, MachineStateKind};
use crate::scanner::ScanProgressEvent;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub enum AppEvent {
    FsChanged(String),
    GitStep(GitStepEvent),
    ScanProgress(ScanProgressEvent),
    CommitGen(CommitGenEvent),
    /// Delta-only status refresh for one machine (or local rows when
    /// `machine_id` is `None`). See contracts/machine-events.md C2.
    ReposRefreshed(ReposRefreshedEvent),
    /// Machine badge/countdown transition. See contracts/machine-events.md C3.
    MachineState(MachineStateEvent),
}

/// One changed row in a `ReposRefreshed` delta.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatusUpdate {
    pub key: String,
    pub is_accessible: bool,
    pub state: GitRepoState,
    pub state_token: String,
    /// Present only for the repository whose comparison is open (R6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_token: Option<String>,
}

/// Delta-only refresh payload (specs/006, data-model E8).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReposRefreshedEvent {
    pub machine_id: Option<String>,
    pub machine_name: Option<String>,
    pub at: u64,
    pub updates: Vec<RepoStatusUpdate>,
}

/// Live machine state for the badge and retry countdown.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineStateEvent {
    pub machine_id: String,
    pub name: String,
    pub state: MachineStateKind,
    pub reason: Option<MachineReason>,
    pub last_checked_at: Option<u64>,
    pub last_ok_at: Option<u64>,
    pub next_retry_at: Option<u64>,
    pub checks_slowed: bool,
}
