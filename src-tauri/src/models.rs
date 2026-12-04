use crate::commitgen::settings::AiSettings;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanPath {
    pub id: String,
    pub path: String,
    pub max_depth: usize,
    pub enabled: bool,
    pub exclude_patterns: Vec<String>,
    /// `None` = the folder lives on this computer (specs/006, data-model E5).
    #[serde(default)]
    pub machine_id: Option<String>,
}

/// Persisted connection record (specs/006, data-model E1).
///
/// Nothing secret is ever stored here: authentication is the user's existing
/// SSH access (FR-017).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub target: String,
    #[serde(default)]
    pub connect_command: Option<String>,
    #[serde(default)]
    pub repositories: Vec<CachedRepository>,
    #[serde(default)]
    pub last_state: MachineStateKind,
    #[serde(default)]
    pub last_checked_at: Option<u64>,
    #[serde(default)]
    pub last_ok_at: Option<u64>,
    #[serde(default)]
    pub last_reason: Option<MachineReason>,
    #[serde(default)]
    pub created_at: u64,
}

/// Last discovered repository on a machine (specs/006, data-model E2).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRepository {
    /// Absolute path **on the machine**, not the key.
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub kind: RepoKind,
    pub discovered_at: u64,
}

/// Exactly the three persisted machine states FR-013 names.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum MachineStateKind {
    #[default]
    OutOfDate,
    UpToDate,
    NeedsLogin,
}

/// Stable reason codes mapped to DE+EN copy (specs/006, data-model E3).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MachineReason {
    Unreachable,
    Timeout,
    AuthRequired,
    HostKeyUnknown,
    GitMissing,
    FolderUnreadable,
    NeverChecked,
}

/// Runtime machine status (specs/006, events contract C3).
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MachineState {
    pub state: MachineStateKind,
    pub reason: Option<MachineReason>,
    pub last_checked_at: Option<u64>,
    pub last_ok_at: Option<u64>,
    pub next_retry_at: Option<u64>,
    pub checks_slowed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GitRepoState {
    pub current_branch: String,
    pub is_detached_head: bool,
    pub head_commit_hash: String,
    pub head_commit_message: String,
    pub is_clean: bool,
    pub ahead_count: usize,
    pub behind_count: usize,
    pub modified_files: usize,
    pub untracked_files: usize,
    pub staged_files: usize,
    pub has_conflicts: bool,
    pub operation_state: String,
    pub remotes: Vec<RemoteInfo>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RepoKind {
    Theme,
    Plugin,
    #[default]
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Repository {
    pub id: String,
    pub name: String,
    /// The repository key: a bare absolute path locally, `machine:path` remotely.
    pub path: String,
    pub is_accessible: bool,
    pub state: GitRepoState,
    pub group_ids: Vec<String>,
    #[serde(default)]
    pub kind: RepoKind,
    /// Machine display name; `None` = this computer (specs/006, data-model E4).
    #[serde(default)]
    pub machine: Option<String>,
    /// Stable machine id; `None` = this computer.
    #[serde(default)]
    pub machine_id: Option<String>,
    /// Guard token (HEAD + branch + index + status); never persisted.
    #[serde(default)]
    pub state_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSettings {
    pub sync_branching: bool,
    pub auto_stash_on_switch: bool,
    pub default_base_branch: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoGroup {
    pub id: String,
    pub name: String,
    pub color: String,
    pub repo_paths: Vec<String>,
    pub settings: GroupSettings,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum GroupingStyle {
    #[default]
    TopLevel,
    Single,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingState {
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub started: bool,
    #[serde(default)]
    pub current_step: u8,
    #[serde(default)]
    pub scan_path: Option<String>,
    #[serde(default)]
    pub owner_names: Vec<String>,
    #[serde(default)]
    pub grouping_style: GroupingStyle,
    #[serde(default)]
    pub selected_repo_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub scan_paths: Vec<ScanPath>,
    pub groups: Vec<RepoGroup>,
    #[serde(default)]
    pub onboarding: OnboardingState,
    /// Optional AI block for commit-message generation (specs/002, data-model E1).
    /// `None` means the feature is visibly unavailable, never an error (US-5).
    /// Persists the credential ENVIRONMENT VARIABLE NAME only — never a secret (FR-013).
    #[serde(default)]
    pub ai: Option<AiSettings>,
    /// Saved connection targets; additive with a default so old configs load
    /// unchanged (specs/006, SC-008).
    #[serde(default)]
    pub machines: Vec<Machine>,
}

/// Outcome of one guarded action (specs/006, data-model E7 / contract C4).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum OperationOutcome {
    #[default]
    Success,
    Failed,
    Unknown,
}

/// The token the user saw when an action was offered (specs/006, E7).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionGuard {
    pub repo_key: String,
    pub state_token: String,
}

/// One member that blocked an all-or-nothing group action.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedRepo {
    pub repo_path: String,
    pub reason: String,
}

/// Group action response: `results` is empty when `refused` is non-empty.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GroupActionResult {
    pub results: Vec<OperationResult>,
    pub refused: Vec<RefusedRepo>,
}

/// A group that lost members when a machine was removed (specs/006, E9).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AffectedGroup {
    pub id: String,
    pub name: String,
    pub removed_repo_paths: Vec<String>,
}

/// What `remove_machine` deleted (specs/006, E9 / contract C5).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MachineRemovalReport {
    pub machine_name: String,
    pub removed_repositories: usize,
    pub removed_scan_paths: usize,
    pub affected_groups: Vec<AffectedGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationResult {
    pub repo_path: String,
    pub success: bool,
    pub output: String,
    pub error: Option<String>,
    /// Run id shared with this invocation's Git step events (specs/004, contract C1).
    #[serde(default)]
    pub run_id: Option<String>,
    /// HEAD hash read immediately after a successful commit (save reference).
    #[serde(default)]
    pub commit_hash: Option<String>,
    /// Honest action outcome; a dropped stream is `unknown`, never success
    /// (specs/006, FR-012 / contract C4).
    #[serde(default)]
    pub outcome: OperationOutcome,
    #[serde(default)]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub repo_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub status: String,
}
