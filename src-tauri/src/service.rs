use crate::config::ConfigManager;
use crate::events::MachineStateEvent;
use crate::git_log::{GitObserver, GitStepEvent};
use crate::git_runner::GitRunner;
use crate::history::{
    HistoryCursor, HistoryEntry, HistoryPage, HistoryRequest, HistorySource, HistorySourceChunk,
    HistorySourceCursor, HistorySourceState, HistorySourceStatus,
};
use crate::machines::config as machine_config;
use crate::machines::connection::SshTransport;
use crate::machines::discovery;
use crate::machines::scripts;
use crate::machines::MachineRegistry;
use crate::models::{
    ActionGuard, AppConfig, BranchInfo, CachedRepository, FileChange, GroupActionResult, Machine,
    MachineRemovalReport, OnboardingState, OperationOutcome, OperationResult, RefusedRepo,
    RepoGroup, Repository, ScanPath,
};
use crate::monitor::VisibilityRegistry;
use crate::scanner::{RepoScanner, ScanObserver, ScanProgressEvent};
use crate::sources::local::LocalSource;
use crate::sources::remote::RemoteSource;
use crate::sources::{RepoKey, RepositorySource, SourceError, SourceRegistry};
use crate::watcher::WatcherState;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

const INSPECTION_CONCURRENCY: usize = 8;

/// Bounded history fan-out limits (contract C6, research R6).
pub const HISTORY_CONCURRENCY: usize = 8;
pub const HISTORY_REMOTE_PER_MACHINE: usize = 4;
pub const HISTORY_SOURCE_TIMEOUT: Duration = Duration::from_secs(4);
pub const HISTORY_COLLECT_DEADLINE: Duration = Duration::from_millis(4500);

/// Injectable limits/timeouts for tests and callers (research R6).
#[derive(Debug, Clone, Copy)]
pub struct HistoryLimits {
    pub concurrency: usize,
    pub remote_per_machine: usize,
    pub source_timeout: Duration,
    pub collect_deadline: Duration,
}

impl Default for HistoryLimits {
    fn default() -> Self {
        Self {
            concurrency: HISTORY_CONCURRENCY,
            remote_per_machine: HISTORY_REMOTE_PER_MACHINE,
            source_timeout: HISTORY_SOURCE_TIMEOUT,
            collect_deadline: HISTORY_COLLECT_DEADLINE,
        }
    }
}

/// Streams per-repository commit-message generation progress onto the typed bus.
///
/// Implemented by `EventBus` (desktop + web); tests use [`NullCommitGenObserver`]
/// or a collecting fake. Mirrors the `GitObserver` / `ScanObserver` seams.
pub trait CommitGenObserver: Send + Sync {
    fn on_commit_gen(&self, event: &crate::commitgen::CommitGenEvent);
}

/// No-op observer for unit tests and callers that ignore the stream.
#[allow(dead_code)]
pub struct NullCommitGenObserver;

impl CommitGenObserver for NullCommitGenObserver {
    fn on_commit_gen(&self, _event: &crate::commitgen::CommitGenEvent) {}
}

pub fn get_config(config: &ConfigManager) -> Result<AppConfig, String> {
    config.snapshot()
}

/// Starts an AI commit-message run and returns its `runId` immediately
/// (contracts/generate-commit-messages-command.md C1–C4).
///
/// Transport-agnostic: the Tauri command and the web route both delegate here;
/// all validation happens before any task is spawned.
pub fn generate_commit_messages(
    repo_paths: Vec<String>,
    run_id: Option<String>,
    config: &ConfigManager,
    observer: Arc<dyn CommitGenObserver>,
) -> Result<String, String> {
    if repo_paths.is_empty() {
        return Err("no repositories selected".to_string());
    }

    let mut seen = HashSet::new();
    for path in &repo_paths {
        if !seen.insert(path.clone()) {
            return Err(format!("duplicate repository path: {path}"));
        }
        if !GitRunner::resolve_git_dir(Path::new(path)).exists() {
            return Err(format!("not a git repository: {path}"));
        }
    }

    let snapshot = config.snapshot()?;
    let settings = snapshot.ai.ok_or_else(|| "ai-not-configured".to_string())?;
    settings
        .validate()
        .map_err(|_| "ai-not-configured".to_string())?;

    match run_id {
        Some(existing) => {
            if repo_paths.len() != 1 {
                return Err("retry takes exactly one repository".to_string());
            }
            crate::commitgen::retry_repo(&repo_paths[0], &existing, &settings, observer);
            Ok(existing)
        }
        None => Ok(crate::commitgen::run_all(&repo_paths, &settings, observer)),
    }
}

pub fn add_scan_path(config: &ConfigManager, mut scan_path: ScanPath) -> Result<AppConfig, String> {
    if scan_path.machine_id.is_some() {
        // A machine-owned path is validated by the machine during discovery, not
        // against this computer's disk (contracts/machine-repositories C1).
        scan_path.path = scan_path.path.trim().to_string();
        if scan_path.path.is_empty() || !scan_path.path.starts_with('/') {
            return Err("path-unsupported".to_string());
        }
    } else {
        let path = expand_home(&scan_path.path);
        if !PathBuf::from(&path).is_dir() {
            return Err(format!(
                "That folder does not exist or cannot be opened: {path}. Check the path and try again."
            ));
        }
        scan_path.path = path;
    }

    {
        let mut cfg = config.config.lock().map_err(|e| e.to_string())?;
        cfg.scan_paths
            .retain(|sp| sp.id != scan_path.id && sp.path != scan_path.path);
        cfg.scan_paths.push(scan_path);
    }
    config.save()?;
    config.snapshot()
}

pub fn save_onboarding_state(
    config: &ConfigManager,
    mut onboarding: OnboardingState,
) -> Result<AppConfig, String> {
    if onboarding.current_step > 3 {
        return Err("Onboarding step must be between 0 and 3.".to_string());
    }

    onboarding.owner_names = onboarding
        .owner_names
        .into_iter()
        .map(|owner| owner.trim().trim_start_matches('@').to_lowercase())
        .filter(|owner| !owner.is_empty())
        .collect();
    onboarding.owner_names.sort();
    onboarding.owner_names.dedup();

    if let Some(path) = onboarding.scan_path.as_mut() {
        *path = expand_home(path);
    }

    {
        let mut cfg = config.config.lock().map_err(|error| error.to_string())?;
        cfg.onboarding = onboarding;
    }

    config.save()?;
    config.snapshot()
}

fn expand_home(raw: &str) -> String {
    let trimmed = raw.trim();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));

    if trimmed == "~" {
        return home
            .map(|home| PathBuf::from(home).to_string_lossy().to_string())
            .unwrap_or_else(|| trimmed.to_string());
    }

    if let (Some(rest), Some(home)) = (trimmed.strip_prefix("~/"), home) {
        return PathBuf::from(home).join(rest).to_string_lossy().to_string();
    }

    trimmed.to_string()
}

pub fn remove_scan_path(config: &ConfigManager, id: String) -> Result<AppConfig, String> {
    {
        let mut cfg = config.config.lock().map_err(|e| e.to_string())?;
        cfg.scan_paths.retain(|sp| sp.id != id);
    }
    config.save()?;
    config.snapshot()
}

pub fn save_repo_group(config: &ConfigManager, group: RepoGroup) -> Result<AppConfig, String> {
    {
        let mut cfg = config.config.lock().map_err(|e| e.to_string())?;
        cfg.groups.retain(|g| g.id != group.id);
        cfg.groups.push(group);
    }
    config.save()?;
    config.snapshot()
}

pub fn delete_repo_group(config: &ConfigManager, group_id: String) -> Result<AppConfig, String> {
    {
        let mut cfg = config.config.lock().map_err(|e| e.to_string())?;
        cfg.groups.retain(|g| g.id != group_id);
    }
    config.save()?;
    config.snapshot()
}

pub async fn discover_repositories(
    config: &ConfigManager,
    watcher: &WatcherState,
    paths: Vec<String>,
    max_depth: usize,
    observer: Arc<dyn ScanObserver>,
) -> Result<Vec<Repository>, String> {
    let roots: Vec<String> = paths
        .into_iter()
        .filter(|path| !path.trim().is_empty())
        .collect();
    let run_id = uuid::Uuid::new_v4().to_string();
    let started_at = epoch_ms();

    observer.on_progress(&ScanProgressEvent::started(
        &run_id,
        roots.clone(),
        started_at,
    ));

    let outcome = run_discovery(
        config,
        watcher,
        &roots,
        max_depth,
        &run_id,
        Arc::clone(&observer),
    )
    .await;

    let (discovered, error) = match outcome {
        Ok(ok) => ok,
        Err(message) => {
            observer.on_progress(&ScanProgressEvent::done(
                &run_id,
                0,
                elapsed_since(started_at),
                Some(message.clone()),
            ));
            return Err(message);
        }
    };

    observer.on_progress(&ScanProgressEvent::done(
        &run_id,
        discovered.len(),
        elapsed_since(started_at),
        error.clone(),
    ));

    match error {
        Some(message) if discovered.is_empty() => Err(message),
        _ => Ok(discovered),
    }
}

/// One discovery run between `started` and `done`. Partial failures (a root
/// that cannot be walked) are reported via the second tuple element while the
/// healthy roots still deliver their repositories (research R9).
async fn run_discovery(
    config: &ConfigManager,
    watcher: &WatcherState,
    roots: &[String],
    max_depth: usize,
    run_id: &str,
    observer: Arc<dyn ScanObserver>,
) -> Result<(Vec<Repository>, Option<String>), String> {
    let group_map = match config.group_ids_by_path() {
        Ok(map) => map,
        Err(error) => return Err(error),
    };
    let limit = max_depth.max(1);
    let mut repo_paths = Vec::new();
    let mut walk_errors: Vec<String> = Vec::new();

    for path in roots {
        let (found, errors) =
            RepoScanner::scan_path_async(PathBuf::from(path), limit, run_id, Arc::clone(&observer))
                .await;
        repo_paths.extend(found);
        walk_errors.extend(errors);
    }

    repo_paths.sort();
    repo_paths.dedup();

    let semaphore = Arc::new(Semaphore::new(INSPECTION_CONCURRENCY));
    let mut tasks = Vec::with_capacity(repo_paths.len());
    let watch_paths = repo_paths.clone();

    for repo_path in repo_paths {
        let semaphore = Arc::clone(&semaphore);
        let observer = Arc::clone(&observer);
        let run_id = run_id.to_string();
        let group_ids = group_map
            .get(&repo_path.to_string_lossy().to_string())
            .cloned()
            .unwrap_or_default();

        tasks.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let repo = RepoScanner::inspect_repository(&repo_path, group_ids).await;
            observer.on_progress(&ScanProgressEvent::inspected(
                &run_id, &repo.path, repo.kind,
            ));
            repo
        }));
    }

    let mut discovered = Vec::with_capacity(tasks.len());
    for task in tasks {
        match task.await {
            Ok(repo) => discovered.push(repo),
            Err(error) => walk_errors.push(format!("inspection failed: {error}")),
        }
    }
    discovered.sort_by_key(|a| a.path.to_lowercase());

    watcher.update(watch_paths);

    let error = if walk_errors.is_empty() {
        None
    } else {
        Some(walk_errors.join("; "))
    };
    Ok((discovered, error))
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

fn elapsed_since(started_at: u64) -> u64 {
    epoch_ms().saturating_sub(started_at)
}

pub async fn refresh_repository(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    path: String,
    group_ids: Vec<String>,
) -> Result<Repository, String> {
    let key = RepoKey::parse(&path)?;
    if key.is_local() {
        let sources = source_registry(registry);
        return Ok(sources.resolve(&key).refresh(&key, group_ids).await);
    }
    let source = RemoteSource::new(Arc::clone(registry));
    let machine = key.machine.clone().unwrap_or_default();
    source.try_refresh(&key, group_ids).await.map_err(|error| {
        if let Some(id) = machine_id_by_name(config, &machine) {
            registry.record_failure(&id, error_reason(&error.code));
        }
        error.code
    })
}

pub async fn list_repo_changes(
    registry: &Arc<MachineRegistry>,
    path: String,
) -> Result<Vec<FileChange>, String> {
    let key = RepoKey::parse(&path)?;
    let sources = source_registry(registry);
    Ok(sources.resolve(&key).list_changes(&key).await)
}

/// Read-only project inventory for the change viewer (contracts/review-commands C2/C3).
pub async fn review_project(
    registry: &Arc<MachineRegistry>,
    request: crate::review::ReviewProjectRequest,
) -> Result<crate::review::ProjectComparison, String> {
    let key = RepoKey::parse(&request.path)?;
    if key.is_local() {
        return source_registry(registry)
            .resolve(&key)
            .review_project(request)
            .await
            .map_err(|error| error.code);
    }
    let source = RemoteSource::new(Arc::clone(registry));
    match source.try_review_project(&request).await {
        Ok(comparison) => Ok(comparison),
        Err(error) => Ok(unavailable_remote(&request, &error.code, &key)),
    }
}

/// Read-only bounded preview for one file (contracts/review-commands C4/C5).
pub async fn review_file(
    registry: &Arc<MachineRegistry>,
    request: crate::review::ReviewFileRequest,
) -> Result<crate::review::FilePreview, String> {
    let key = RepoKey::parse(&request.path)?;
    if key.is_local() {
        return source_registry(registry)
            .resolve(&key)
            .review_file(request)
            .await
            .map_err(|error| error.code);
    }
    let source = RemoteSource::new(Arc::clone(registry));
    source
        .review_file(request)
        .await
        .map_err(|error| error.code)
}

/// One scoped, read-only commit history page query shared by Tauri and web
/// (contracts/history-query.md C1–C6).
pub async fn query_history(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    request: HistoryRequest,
) -> Result<HistoryPage, String> {
    let sources = source_registry(registry);
    query_history_with_sources(config, &sources, request, HistoryLimits::default()).await
}

/// Same query with injectable limits and a source registry (unit tests use a
/// synthetic slow/failing source without touching real repositories).
pub async fn query_history_with_sources(
    config: &ConfigManager,
    sources: &SourceRegistry,
    request: HistoryRequest,
    limits: HistoryLimits,
) -> Result<HistoryPage, String> {
    struct ResolvedHistorySource {
        source: HistorySource,
        cursor: Option<HistoryCursor>,
    }

    let specs: Vec<ResolvedHistorySource> = if let Some(continuation) = &request.continuation {
        crate::history::validate_continuation_sources(continuation)?;
        continuation
            .sources
            .iter()
            .map(|entry| ResolvedHistorySource {
                source: entry.source.clone(),
                cursor: Some(entry.cursor.clone()),
            })
            .collect()
    } else {
        let snapshot = config.snapshot()?;
        crate::history::resolve_sources(
            &request.scope,
            &request.group_filter_ids,
            &request.repositories,
            &snapshot.groups,
        )?
        .into_iter()
        .map(|source| ResolvedHistorySource {
            source,
            cursor: None,
        })
        .collect()
    };

    let page_size = request.effective_page_size();
    if specs.is_empty() {
        return Ok(HistoryPage {
            entries: Vec::new(),
            has_more: false,
            cursors: Vec::new(),
            sources: Vec::new(),
        });
    }

    let parsed_keys: Vec<RepoKey> = specs
        .iter()
        .map(|spec| RepoKey::parse(&spec.source.key))
        .collect::<Result<_, _>>()?;
    let fetch_limit = page_size + 1;

    let global = Arc::new(Semaphore::new(limits.concurrency.max(1)));
    let mut machine_semaphores: HashMap<String, Arc<Semaphore>> = HashMap::new();
    for key in &parsed_keys {
        if let Some(machine) = &key.machine {
            machine_semaphores
                .entry(machine.clone())
                .or_insert_with(|| Arc::new(Semaphore::new(limits.remote_per_machine.max(1))));
        }
    }

    let deadline = tokio::time::Instant::now() + limits.collect_deadline;
    let mut outcomes: Vec<Option<Result<HistorySourceChunk, SourceError>>> =
        (0..specs.len()).map(|_| None).collect();
    let mut tasks: JoinSet<(usize, Result<HistorySourceChunk, SourceError>)> = JoinSet::new();

    for (index, (spec, key)) in specs.iter().zip(parsed_keys.iter()).enumerate() {
        let source = Arc::clone(sources.resolve(key));
        let key = key.clone();
        let cursor = spec.cursor.clone();
        let global = Arc::clone(&global);
        let machine_semaphore = key
            .machine
            .as_deref()
            .and_then(|machine| machine_semaphores.get(machine).cloned());
        let source_timeout = limits.source_timeout;
        tasks.spawn(async move {
            let _global_permit = match global.acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => return (index, Err(SourceError::new("history-timeout"))),
            };
            let _machine_permit = match machine_semaphore {
                Some(semaphore) => match semaphore.acquire_owned().await {
                    Ok(permit) => Some(permit),
                    Err(_) => return (index, Err(SourceError::new("history-timeout"))),
                },
                None => None,
            };
            let result = match tokio::time::timeout(
                source_timeout,
                source.history_page(&key, cursor.as_ref(), fetch_limit),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => Err(SourceError::new("history-timeout")),
            };
            (index, result)
        });
    }

    let mut remaining = specs.len();
    while remaining > 0 {
        match tokio::time::timeout_at(deadline, tasks.join_next()).await {
            Ok(Some(Ok((index, result)))) => {
                outcomes[index] = Some(result);
                remaining -= 1;
            }
            Ok(Some(Err(_join_error))) => {
                remaining -= 1;
            }
            Ok(None) => break,
            Err(_elapsed) => break,
        }
    }
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}

    let mut merged_entries: Vec<HistoryEntry> = Vec::new();
    let mut statuses: Vec<HistorySourceStatus> = Vec::with_capacity(specs.len());
    let mut cursor_info: Vec<(Option<String>, bool, Option<HistoryCursor>)> =
        Vec::with_capacity(specs.len());

    for (index, spec) in specs.iter().enumerate() {
        let outcome = outcomes[index]
            .take()
            .unwrap_or_else(|| Err(SourceError::new("history-timeout")));
        match outcome {
            Ok(chunk) => {
                if let Some(anchor) = chunk.anchor {
                    statuses.push(HistorySourceStatus {
                        source: spec.source.clone(),
                        state: HistorySourceState::Ok,
                        error_code: None,
                    });
                    for commit in chunk.commits {
                        merged_entries.push(HistoryEntry {
                            repo_key: spec.source.key.clone(),
                            repo_name: spec.source.name.clone(),
                            machine: spec.source.machine.clone(),
                            hash: commit.hash,
                            short_hash: commit.short_hash,
                            message: commit.message,
                            author: commit.author,
                            timestamp: commit.timestamp,
                            is_merge: commit.is_merge,
                            is_root: commit.is_root,
                        });
                    }
                    cursor_info.push((Some(anchor), true, spec.cursor.clone()));
                } else {
                    statuses.push(HistorySourceStatus {
                        source: spec.source.clone(),
                        state: HistorySourceState::Empty,
                        error_code: None,
                    });
                    cursor_info.push((None, false, spec.cursor.clone()));
                }
            }
            Err(error) => {
                let code = crate::sources::stable_history_error_code(&error.code).to_string();
                statuses.push(HistorySourceStatus {
                    source: spec.source.clone(),
                    state: HistorySourceState::Unavailable,
                    error_code: Some(code),
                });
                cursor_info.push((None, false, spec.cursor.clone()));
            }
        }
    }

    let (entries, has_more) = crate::history::slice_page(merged_entries, page_size);

    let mut last_consumed: HashMap<String, HistoryEntry> = HashMap::new();
    for entry in &entries {
        last_consumed.insert(entry.repo_key.clone(), entry.clone());
    }
    let mut cursors = Vec::new();
    for (index, spec) in specs.iter().enumerate() {
        let (anchor, state_ok, previous) = &cursor_info[index];
        if !*state_ok {
            continue;
        }
        let last = last_consumed.get(&spec.source.key);
        if let Some(cursor) =
            crate::history::advance_cursor(anchor.as_deref(), previous.as_ref(), last)
        {
            cursors.push(HistorySourceCursor {
                source: spec.source.clone(),
                cursor,
            });
        }
    }

    Ok(HistoryPage {
        entries,
        has_more,
        cursors,
        sources: statuses,
    })
}

pub async fn commit_repo_changes(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    path: String,
    message: String,
    expected_token: Option<String>,
    observer: &dyn GitObserver,
) -> OperationResult {
    let key = match RepoKey::parse(&path) {
        Ok(key) => key,
        Err(code) => return failed_operation(&path, &code),
    };
    let sources = source_registry(registry);
    let source = sources.resolve(&key);

    if let Some(expected) = expected_token.as_deref() {
        match source.state_token(&key).await {
            Ok(current) if current == expected && !current.is_empty() => {}
            Ok(_) => {
                return failed_operation_with(
                    &path,
                    "action-refused-stale",
                    "This project changed after it was shown. Review it again.",
                )
            }
            Err(error) => return failed_operation(&path, &error.code),
        }
    }
    let result = source.commit(&key, &message, observer).await;
    if key.machine.is_some() && result.outcome == OperationOutcome::Unknown {
        // Re-read immediately so the row reflects whatever landed (FR-012).
        let _ = source.state_token(&key).await;
    }
    if let Some(id) = key
        .machine
        .as_deref()
        .and_then(|name| machine_id_by_name(config, name))
    {
        registry.record_success(&id);
    }
    result
}

/// Rewrites every step of one repository into the run shared by a group action,
/// so identical steps across clones fold into one card in the log.
struct RunScopedObserver {
    inner: Arc<dyn GitObserver>,
    run_id: String,
}

impl GitObserver for RunScopedObserver {
    fn on_step(&self, event: &GitStepEvent) {
        let mut scoped = event.clone();
        scoped.run_id = self.run_id.clone();
        self.inner.on_step(&scoped);
    }
}

pub async fn execute_group_action(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    repo_paths: Vec<String>,
    action: String,
    concurrency_limit: usize,
    guards: Vec<ActionGuard>,
    observer: Arc<dyn GitObserver>,
) -> Result<GroupActionResult, String> {
    if !matches!(
        action.as_str(),
        "fetch" | "pull" | "push" | "stash" | "stash_pop"
    ) {
        return Err(format!("Unsupported group action: {}", action));
    }
    let keys = validate_guards(&repo_paths, &guards)?;
    let sources = source_registry(registry);
    let refused = re_read_guards(config, registry, &sources, &keys, &guards).await;
    if !refused.is_empty() {
        return Ok(GroupActionResult {
            results: Vec::new(),
            refused,
        });
    }

    let limit = concurrency_limit.clamp(1, 32);
    let semaphore = Arc::new(Semaphore::new(limit));
    let run_id = uuid::Uuid::new_v4().to_string();
    let mut tasks = Vec::with_capacity(keys.len());
    for key in keys {
        let semaphore = Arc::clone(&semaphore);
        let observer = Arc::clone(&observer);
        let run_id = run_id.clone();
        let action = action.clone();
        let sources = source_registry(registry);
        tasks.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let scoped = RunScopedObserver {
                inner: observer,
                run_id,
            };
            let source = sources.resolve(&key);
            source.execute_action(&key, &action, &scoped).await
        }));
    }

    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        if let Ok(result) = task.await {
            results.push(result);
        }
    }
    Ok(GroupActionResult {
        results,
        refused: Vec::new(),
    })
}

pub async fn switch_group_branch(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    repo_paths: Vec<String>,
    branch: String,
    auto_stash: bool,
    guards: Vec<ActionGuard>,
    observer: Arc<dyn GitObserver>,
) -> Result<GroupActionResult, String> {
    let keys = validate_guards(&repo_paths, &guards)?;
    let sources = source_registry(registry);
    let refused = re_read_guards(config, registry, &sources, &keys, &guards).await;
    if !refused.is_empty() {
        return Ok(GroupActionResult {
            results: Vec::new(),
            refused,
        });
    }

    let semaphore = Arc::new(Semaphore::new(6));
    let run_id = uuid::Uuid::new_v4().to_string();
    let mut tasks = Vec::with_capacity(keys.len());
    for key in keys {
        let semaphore = Arc::clone(&semaphore);
        let branch = branch.clone();
        let observer = Arc::clone(&observer);
        let run_id = run_id.clone();
        let sources = source_registry(registry);
        tasks.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let scoped = RunScopedObserver {
                inner: observer,
                run_id,
            };
            let source = sources.resolve(&key);
            source
                .checkout_branch(&key, &branch, auto_stash, &scoped)
                .await
        }));
    }

    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        if let Ok(result) = task.await {
            results.push(result);
        }
    }
    Ok(GroupActionResult {
        results,
        refused: Vec::new(),
    })
}

pub async fn list_group_branches(
    registry: &Arc<MachineRegistry>,
    repo_paths: Vec<String>,
) -> Result<Vec<BranchInfo>, String> {
    let semaphore = Arc::new(Semaphore::new(INSPECTION_CONCURRENCY));
    let mut tasks = Vec::with_capacity(repo_paths.len());

    for path in repo_paths {
        let semaphore = Arc::clone(&semaphore);
        let registry = Arc::clone(registry);
        tasks.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok();
            let key = RepoKey::parse(&path).ok()?;
            let sources = source_registry(&registry);
            Some(sources.resolve(&key).list_branches(&key).await)
        }));
    }

    let mut counts: HashMap<String, usize> = HashMap::new();
    for task in tasks {
        if let Ok(Some(branches)) = task.await {
            for branch in branches {
                *counts.entry(branch).or_insert(0) += 1;
            }
        }
    }

    let mut branches: Vec<BranchInfo> = counts
        .into_iter()
        .map(|(name, repo_count)| BranchInfo { name, repo_count })
        .collect();
    branches.sort_by(|a, b| {
        b.repo_count
            .cmp(&a.repo_count)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(branches)
}

// --- Machine configuration and discovery (specs/006, US1) ---

pub fn get_machines(config: &ConfigManager) -> Result<Vec<Machine>, String> {
    Ok(config.snapshot()?.machines)
}

pub async fn add_machine(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    name: String,
    target: String,
    connect_command: Option<String>,
) -> Result<AppConfig, String> {
    let machine = {
        let mut cfg = config.config.lock().map_err(|error| error.to_string())?;
        machine_config::add_machine_record(&mut cfg, &name, &target, connect_command)?
    };
    config.save()?;
    registry.sync_from_config(&config.snapshot()?);
    probe_machine(config, registry, &machine.id).await;
    config.snapshot()
}

pub async fn update_machine(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    id: String,
    name: String,
    target: String,
    connect_command: Option<String>,
) -> Result<AppConfig, String> {
    {
        let mut cfg = config.config.lock().map_err(|error| error.to_string())?;
        machine_config::update_machine_record(&mut cfg, &id, &name, &target, connect_command)?;
    }
    config.save()?;
    registry.sync_from_config(&config.snapshot()?);
    probe_machine(config, registry, &id).await;
    config.snapshot()
}

pub async fn remove_machine(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    id: String,
) -> Result<(AppConfig, MachineRemovalReport), String> {
    let machine = config
        .snapshot()?
        .machines
        .into_iter()
        .find(|machine| machine.id == id)
        .ok_or_else(|| "machine-not-found".to_string())?;
    let report = {
        let mut cfg = config.config.lock().map_err(|error| error.to_string())?;
        machine_config::remove_machine_record(&mut cfg, &id)?
    };
    config.save()?;
    registry.sync_from_config(&config.snapshot()?);
    crate::machines::connection::close_master(&machine);
    Ok((config.snapshot()?, report))
}

pub async fn check_machine(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    id: String,
) -> Result<MachineStateEvent, String> {
    let machine = config
        .snapshot()?
        .machines
        .into_iter()
        .find(|machine| machine.id == id)
        .ok_or_else(|| "machine-not-found".to_string())?;
    registry.sync_from_config(&config.snapshot()?);
    probe_machine(config, registry, &machine.id).await;
    registry
        .state_event_for(&id)
        .ok_or_else(|| "machine-not-found".to_string())
}

pub async fn discover_machine_repositories(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    machine_id: String,
    max_depth: usize,
    observer: Arc<dyn ScanObserver>,
) -> Result<Vec<Repository>, String> {
    let snapshot = config.snapshot()?;
    let machine = snapshot
        .machines
        .iter()
        .find(|machine| machine.id == machine_id)
        .cloned()
        .ok_or_else(|| "machine-not-found".to_string())?;
    let roots: Vec<String> = snapshot
        .scan_paths
        .iter()
        .filter(|path| path.enabled && path.machine_id.as_deref() == Some(machine.id.as_str()))
        .map(|path| path.path.clone())
        .collect();
    if roots.is_empty() {
        return Err("machine-has-no-scan-paths".to_string());
    }

    let run_id = uuid::Uuid::new_v4().to_string();
    let transport = registry.transport();
    let discovered = discovery::discover(
        transport.as_ref(),
        &machine,
        &roots,
        max_depth,
        &run_id,
        observer,
    )
    .await
    .map_err(|error| {
        registry.record_failure(&machine.id, error_reason(&error.code));
        error.code
    })?;

    let group_map = config.group_ids_by_path().unwrap_or_default();
    let now = machine_config::now_ms();
    {
        let mut cfg = config.config.lock().map_err(|error| error.to_string())?;
        if let Some(target) = cfg.machines.iter_mut().find(|m| m.id == machine.id) {
            for repo in &discovered {
                if let Some(existing) = target
                    .repositories
                    .iter_mut()
                    .find(|cached| cached.path == repo.path)
                {
                    existing.name = repo.name.clone();
                    existing.kind = repo.kind;
                    existing.discovered_at = now;
                } else {
                    target.repositories.push(CachedRepository {
                        path: repo.path.clone(),
                        name: repo.name.clone(),
                        kind: repo.kind,
                        discovered_at: now,
                    });
                }
            }
        }
    }
    config.save()?;
    registry.record_success(&machine.id);

    let mut rows = crate::sources::remote::discovered_rows(&machine, &discovered, |key| {
        group_map.get(key).cloned().unwrap_or_default()
    });
    for row in &mut rows {
        if let Ok(refreshed) = RemoteSource::new(Arc::clone(registry))
            .try_refresh(
                &RepoKey::remote(&machine.name, &row.path_for_machine()),
                row.group_ids.clone(),
            )
            .await
        {
            *row = refreshed;
        }
    }
    Ok(rows)
}

pub fn list_repositories(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
) -> Result<Vec<Repository>, String> {
    let snapshot = config.snapshot()?;
    registry.sync_from_config(&snapshot);
    let group_map = config.group_ids_by_path()?;
    let mut rows = Vec::new();
    for machine in &snapshot.machines {
        for repo in &machine.repositories {
            let key = RepoKey::remote(&machine.name, &repo.path);
            rows.push(Repository {
                id: crate::sources::repository_id(&key.format()),
                name: repo.name.clone(),
                path: key.format(),
                is_accessible: true,
                state: Default::default(),
                group_ids: group_map.get(&key.format()).cloned().unwrap_or_default(),
                kind: repo.kind,
                machine: Some(machine.name.clone()),
                machine_id: Some(machine.id.clone()),
                state_token: String::new(),
            });
        }
    }
    rows.sort_by_key(|row| row.path.to_lowercase());
    Ok(rows)
}

pub fn refresh_all_repositories(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
) -> Result<serde_json::Value, String> {
    let snapshot = config.snapshot()?;
    registry.sync_from_config(&snapshot);
    let machines: Vec<serde_json::Value> = snapshot
        .machines
        .iter()
        .map(|machine| {
            let state = registry.state_event_for(&machine.id);
            serde_json::json!({
                "machineId": machine.id,
                "name": machine.name,
                "state": state.as_ref().map(|s| s.state),
                "repoCount": machine.repositories.len(),
            })
        })
        .collect();
    Ok(serde_json::json!({
        "checkedAt": machine_config::now_ms(),
        "machines": machines,
    }))
}

pub fn set_visibility(
    visibility: &VisibilityRegistry,
    client_id: String,
    app_visible: bool,
    visible_repo_keys: Vec<String>,
    open_repo_key: Option<String>,
) {
    visibility.set(
        &client_id,
        app_visible,
        visible_repo_keys,
        open_repo_key,
        machine_config::now_ms(),
    );
}

// --- Helpers ---

fn source_registry(registry: &Arc<MachineRegistry>) -> SourceRegistry {
    SourceRegistry::new(
        Arc::new(LocalSource::new()),
        Arc::new(RemoteSource::new(Arc::clone(registry))),
    )
}

fn machine_id_by_name(config: &ConfigManager, name: &str) -> Option<String> {
    config
        .snapshot()
        .ok()?
        .machines
        .into_iter()
        .find(|machine| machine_config::fold(&machine.name) == machine_config::fold(name))
        .map(|machine| machine.id)
}

fn error_reason(code: &str) -> crate::models::MachineReason {
    use crate::models::MachineReason;
    match code {
        "machine-timeout" => MachineReason::Timeout,
        "machine-auth-required" => MachineReason::AuthRequired,
        "machine-host-key-unknown" => MachineReason::HostKeyUnknown,
        "machine-git-missing" => MachineReason::GitMissing,
        "machine-folder-unreadable" => MachineReason::FolderUnreadable,
        _ => MachineReason::Unreachable,
    }
}

fn unavailable_remote(
    request: &crate::review::ReviewProjectRequest,
    code: &str,
    key: &RepoKey,
) -> crate::review::ProjectComparison {
    crate::review::ProjectComparison {
        path: request.path.clone(),
        name: key
            .path
            .rsplit('/')
            .find(|segment| !segment.is_empty())
            .unwrap_or(&key.path)
            .to_string(),
        mode: request.mode,
        state: crate::review::ProjectState::Unavailable,
        files: Vec::new(),
        summary: crate::review::ReviewSummary::default(),
        saved: None,
        error: Some(crate::review::ReviewError {
            code: code.to_string(),
            detail: None,
        }),
        machine: key.machine.clone(),
        content_token: String::new(),
    }
}

fn failed_operation(path: &str, code: &str) -> OperationResult {
    failed_operation_with(path, code, code)
}

fn failed_operation_with(path: &str, code: &str, message: &str) -> OperationResult {
    OperationResult {
        repo_path: path.to_string(),
        success: false,
        output: String::new(),
        error: Some(message.to_string()),
        run_id: None,
        commit_hash: None,
        outcome: OperationOutcome::Failed,
        error_code: Some(code.to_string()),
    }
}

fn validate_guards(repo_paths: &[String], guards: &[ActionGuard]) -> Result<Vec<RepoKey>, String> {
    if repo_paths.is_empty() {
        return Err("action-guard-missing".to_string());
    }
    let mut keys = Vec::with_capacity(repo_paths.len());
    let mut seen = HashSet::new();
    for path in repo_paths {
        let key = RepoKey::parse(path)?;
        if !seen.insert(key.format()) {
            return Err("action-guard-duplicate".to_string());
        }
        keys.push(key);
    }

    let mut by_key: HashMap<&str, &str> = HashMap::new();
    for guard in guards {
        if by_key
            .insert(guard.repo_key.as_str(), guard.state_token.as_str())
            .is_some()
        {
            return Err("action-guard-duplicate".to_string());
        }
    }
    for key in &keys {
        let formatted = key.format();
        if !by_key.contains_key(formatted.as_str()) {
            return Err("action-guard-missing".to_string());
        }
    }
    if guards.len() != keys.len() {
        return Err("action-guard-missing".to_string());
    }
    Ok(keys)
}

async fn re_read_guards(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    sources: &SourceRegistry,
    keys: &[RepoKey],
    guards: &[ActionGuard],
) -> Vec<RefusedRepo> {
    let expected: HashMap<&str, &str> = guards
        .iter()
        .map(|guard| (guard.repo_key.as_str(), guard.state_token.as_str()))
        .collect();
    let mut refused = Vec::new();
    for key in keys {
        let formatted = key.format();
        let Some(want) = expected.get(formatted.as_str()) else {
            refused.push(RefusedRepo {
                repo_path: formatted,
                reason: "action-refused-stale".to_string(),
            });
            continue;
        };
        let source = sources.resolve(key);
        match source.state_token(key).await {
            Ok(token) if !token.is_empty() && token == *want => {}
            Ok(_) => refused.push(RefusedRepo {
                repo_path: formatted,
                reason: "action-refused-stale".to_string(),
            }),
            Err(error) => {
                if let Some(name) = key.machine.as_deref() {
                    if let Some(id) = machine_id_by_name(config, name) {
                        registry.record_failure(&id, error_reason(&error.code));
                    }
                }
                refused.push(RefusedRepo {
                    repo_path: formatted,
                    reason: error.code,
                });
            }
        }
    }
    refused
}

/// Runs one probe (Git version + trivial read) and persists the outcome.
async fn probe_machine(config: &ConfigManager, registry: &Arc<MachineRegistry>, machine_id: &str) {
    let Some(machine) = config
        .snapshot()
        .ok()
        .and_then(|cfg| cfg.machines.into_iter().find(|m| m.id == machine_id))
    else {
        return;
    };
    let transport = registry.transport();
    let probe = transport
        .exec(&machine, &scripts::probe_script(), b"")
        .await;
    let (success, reason) = match probe {
        Ok(_) => (true, None),
        Err(error) => (false, Some(error.reason)),
    };
    registry.record_result(machine_id, success, reason, machine_config::now_ms());
    persist_machine_state(config, registry, machine_id);
}

fn persist_machine_state(
    config: &ConfigManager,
    registry: &Arc<MachineRegistry>,
    machine_id: &str,
) {
    let Some((state, reason, checked, ok)) = registry.persisted_state(machine_id) else {
        return;
    };
    if let Ok(mut cfg) = config.config.lock() {
        if let Some(machine) = cfg.machines.iter_mut().find(|m| m.id == machine_id) {
            machine.last_state = state;
            machine.last_reason = reason;
            machine.last_checked_at = checked;
            machine.last_ok_at = ok;
        }
    }
    let _ = config.save();
}

/// Constructs a transport-backed registry for a process (desktop/web startup).
pub fn build_machine_registry() -> Arc<MachineRegistry> {
    Arc::new(MachineRegistry::new(Arc::new(SshTransport)))
}

trait PathForMachine {
    fn path_for_machine(&self) -> String;
}

impl PathForMachine for Repository {
    fn path_for_machine(&self) -> String {
        match self.path.split_once(':') {
            Some((_, path)) => path.to_string(),
            None => self.path.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::HistorySourceState;
    use crate::scanner::ScanProgressPhase;

    fn temp_manager() -> (tempfile::TempDir, ConfigManager) {
        let temp = tempfile::tempdir().unwrap();
        let manager = ConfigManager::from_path(temp.path().join("config.json"));
        (temp, manager)
    }

    #[test]
    fn normalizes_and_persists_onboarding_state() {
        let (_temp, manager) = temp_manager();

        let saved = save_onboarding_state(
            &manager,
            OnboardingState {
                started: true,
                current_step: 2,
                scan_path: Some("/tmp/projects".to_string()),
                owner_names: vec![" @Acme ".to_string(), "acme".to_string(), String::new()],
                selected_repo_paths: vec!["/tmp/projects/theme".to_string()],
                ..OnboardingState::default()
            },
        )
        .unwrap();

        assert_eq!(saved.onboarding.owner_names, vec!["acme".to_string()]);
        assert_eq!(saved.onboarding.current_step, 2);
        assert!(saved.onboarding.started);
        assert_eq!(manager.snapshot().unwrap().onboarding.current_step, 2);
    }

    #[test]
    fn rejects_out_of_range_onboarding_step() {
        let (_temp, manager) = temp_manager();
        let state = OnboardingState {
            current_step: 4,
            ..OnboardingState::default()
        };

        assert!(save_onboarding_state(&manager, state).is_err());
    }

    #[tokio::test]
    async fn discovery_emits_started_found_inspected_and_done() {
        let (_temp, manager) = temp_manager();
        let event_bus = crate::watcher::EventBus::new();
        let watcher = WatcherState::new(event_bus);

        let root = _temp.path().join("projects");
        let repo = root.join("app");
        std::fs::create_dir_all(repo.join(".git")).unwrap();

        let observer = std::sync::Arc::new(crate::scanner::CollectingObserver::new());
        let discovered = discover_repositories(
            &manager,
            &watcher,
            vec![root.to_string_lossy().to_string()],
            4,
            observer.clone(),
        )
        .await
        .unwrap();

        let events = observer.events();
        let phases: Vec<_> = events.iter().map(|event| event.phase).collect();
        assert_eq!(phases.first(), Some(&ScanProgressPhase::Started));
        assert_eq!(phases.last(), Some(&ScanProgressPhase::Done));
        assert!(phases.contains(&ScanProgressPhase::Found));
        assert!(phases.contains(&ScanProgressPhase::Inspected));

        let started = &events[0];
        assert_eq!(started.roots, vec![root.to_string_lossy().to_string()]);
        assert!(started.started_at.is_some());

        let done = events.last().unwrap();
        assert_eq!(done.found_count, Some(discovered.len()));
        assert!(done.error.is_none());
        assert_eq!(started.run_id, done.run_id);
    }

    #[tokio::test]
    async fn discovery_always_emits_done_including_on_failures() {
        let (_temp, manager) = temp_manager();
        let event_bus = crate::watcher::EventBus::new();
        let watcher = WatcherState::new(event_bus);
        let observer = std::sync::Arc::new(crate::scanner::CollectingObserver::new());

        // SC-006: a root that vanished from disk must terminate the run with an
        // error rather than leaving the frontend spinning.
        let missing = _temp.path().join("gone");
        let outcome = discover_repositories(
            &manager,
            &watcher,
            vec![missing.to_string_lossy().to_string()],
            4,
            observer.clone(),
        )
        .await;

        assert!(outcome.is_err());
        let events = observer.events();
        assert_eq!(events.first().unwrap().phase, ScanProgressPhase::Started);
        let done = events.last().unwrap();
        assert_eq!(done.phase, ScanProgressPhase::Done);
        assert!(done.error.is_some());
        assert_eq!(done.found_count, Some(0));
    }

    use crate::history::{
        HistoryCommit, HistoryContinuation, HistoryRequest, HistoryScope, HistorySourceCursor,
    };
    use crate::models::{GroupSettings, RepoGroup};
    use crate::sources::local::LocalSource;
    use async_trait::async_trait;
    use std::path::Path;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    struct StaticHistorySource {
        result: Result<crate::history::HistorySourceChunk, String>,
        delay: Duration,
        calls: AtomicUsize,
    }

    impl StaticHistorySource {
        fn chunk(chunk: crate::history::HistorySourceChunk) -> Self {
            Self {
                result: Ok(chunk),
                delay: Duration::ZERO,
                calls: AtomicUsize::new(0),
            }
        }

        fn error(code: &str) -> Self {
            Self {
                result: Err(code.to_string()),
                delay: Duration::ZERO,
                calls: AtomicUsize::new(0),
            }
        }

        fn slow(mut self, delay: Duration) -> Self {
            self.delay = delay;
            self
        }
    }

    #[async_trait]
    impl RepositorySource for StaticHistorySource {
        async fn refresh(&self, key: &RepoKey, _group_ids: Vec<String>) -> Repository {
            Repository {
                id: String::new(),
                name: String::new(),
                path: key.format(),
                is_accessible: false,
                state: Default::default(),
                group_ids: Vec::new(),
                kind: Default::default(),
                machine: None,
                machine_id: None,
                state_token: String::new(),
            }
        }

        async fn list_changes(&self, _key: &RepoKey) -> Vec<FileChange> {
            Vec::new()
        }

        async fn list_branches(&self, _key: &RepoKey) -> Vec<String> {
            Vec::new()
        }

        async fn review_project(
            &self,
            _request: crate::review::ReviewProjectRequest,
        ) -> Result<crate::review::ProjectComparison, SourceError> {
            Err(SourceError::new("not-used"))
        }

        async fn review_file(
            &self,
            _request: crate::review::ReviewFileRequest,
        ) -> Result<crate::review::FilePreview, SourceError> {
            Err(SourceError::new("not-used"))
        }

        async fn history_page(
            &self,
            _key: &RepoKey,
            _cursor: Option<&HistoryCursor>,
            _limit: usize,
        ) -> Result<crate::history::HistorySourceChunk, SourceError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if !self.delay.is_zero() {
                tokio::time::sleep(self.delay).await;
            }
            match &self.result {
                Ok(chunk) => Ok(chunk.clone()),
                Err(code) => Err(SourceError::new(code.clone())),
            }
        }

        async fn state_token(&self, _key: &RepoKey) -> Result<String, SourceError> {
            Ok(String::new())
        }

        async fn content_token(&self, _key: &RepoKey) -> Result<String, SourceError> {
            Ok(String::new())
        }

        async fn execute_action(
            &self,
            key: &RepoKey,
            _action: &str,
            _observer: &dyn crate::git_log::GitObserver,
        ) -> OperationResult {
            unused_operation(key)
        }

        async fn checkout_branch(
            &self,
            key: &RepoKey,
            _branch: &str,
            _auto_stash: bool,
            _observer: &dyn crate::git_log::GitObserver,
        ) -> OperationResult {
            unused_operation(key)
        }

        async fn commit(
            &self,
            key: &RepoKey,
            _message: &str,
            _observer: &dyn crate::git_log::GitObserver,
        ) -> OperationResult {
            unused_operation(key)
        }
    }

    fn unused_operation(key: &RepoKey) -> OperationResult {
        OperationResult {
            repo_path: key.format(),
            success: false,
            output: String::new(),
            error: None,
            run_id: None,
            commit_hash: None,
            outcome: OperationOutcome::Failed,
            error_code: None,
        }
    }

    fn group(id: &str, name: &str, paths: &[&str]) -> RepoGroup {
        RepoGroup {
            id: id.to_string(),
            name: name.to_string(),
            color: "#000000".to_string(),
            repo_paths: paths.iter().map(|path| (*path).to_string()).collect(),
            settings: GroupSettings {
                sync_branching: true,
                auto_stash_on_switch: true,
                default_base_branch: "main".to_string(),
            },
        }
    }

    fn hex_hash(seed: &str) -> String {
        let mut value: String = seed.chars().filter(|ch| ch.is_ascii_hexdigit()).collect();
        while value.len() < 40 {
            value.push('0');
        }
        value.truncate(40);
        value
    }

    fn commit_record(seed: &str, timestamp: i64) -> HistoryCommit {
        let hash = hex_hash(seed);
        HistoryCommit {
            short_hash: hash.chars().take(7).collect(),
            hash,
            message: format!("save {seed}"),
            author: "Author".to_string(),
            timestamp,
            parent_count: 1,
            is_merge: false,
            is_root: false,
        }
    }

    fn chunk(anchor_seed: &str, commits: Vec<HistoryCommit>) -> crate::history::HistorySourceChunk {
        crate::history::HistorySourceChunk {
            anchor: Some(hex_hash(anchor_seed)),
            commits,
        }
    }

    fn static_registry(local: StaticHistorySource, remote: StaticHistorySource) -> SourceRegistry {
        SourceRegistry::new(Arc::new(local), Arc::new(remote))
    }

    fn history_request(
        scope: HistoryScope,
        group_filter_ids: Vec<String>,
        repositories: Vec<String>,
        page_size: Option<i64>,
    ) -> HistoryRequest {
        HistoryRequest {
            scope,
            group_filter_ids,
            repositories,
            continuation: None,
            page_size,
        }
    }

    fn service_limits() -> HistoryLimits {
        HistoryLimits {
            concurrency: 8,
            remote_per_machine: 4,
            source_timeout: Duration::from_millis(200),
            collect_deadline: Duration::from_millis(400),
        }
    }

    #[tokio::test]
    async fn query_history_resolves_scopes_filters_and_stable_errors() {
        let (_temp, manager) = temp_manager();
        {
            let mut cfg = manager.config.lock().unwrap();
            cfg.groups = vec![
                group("g1", "One", &["/srv/b", "/srv/a", "/srv/a"]),
                group("g2", "Two", &["/srv/a", "build-box:/srv/c"]),
                group("empty", "Empty", &[]),
            ];
        }
        let sample_chunk = chunk("a", vec![commit_record("b", 100)]);
        let sources = static_registry(
            StaticHistorySource::chunk(sample_chunk.clone()),
            StaticHistorySource::chunk(sample_chunk),
        );
        let limits = service_limits();

        let repo_page = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::Repo {
                    repo_key: "/srv/a".into(),
                },
                vec!["ignored".into()],
                vec!["/srv/a".into(), "/srv/a".into()],
                Some(50),
            ),
            limits,
        )
        .await
        .unwrap();
        assert_eq!(repo_page.entries.len(), 1);
        assert_eq!(repo_page.entries[0].repo_key, "/srv/a");
        assert_eq!(repo_page.entries[0].repo_name, "a");
        assert_eq!(repo_page.sources.len(), 1);
        assert_eq!(repo_page.sources[0].state, HistorySourceState::Ok);
        assert_eq!(repo_page.cursors.len(), 1);
        assert_eq!(repo_page.cursors[0].cursor.last_timestamp, Some(100));
        assert!(!repo_page.has_more);

        let group_page = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::Group {
                    group_id: "g1".into(),
                },
                Vec::new(),
                Vec::new(),
                Some(50),
            ),
            limits,
        )
        .await
        .unwrap();
        assert_eq!(
            group_page
                .sources
                .iter()
                .map(|status| status.source.key.as_str())
                .collect::<Vec<_>>(),
            vec!["/srv/a", "/srv/b"]
        );
        assert_eq!(group_page.entries.len(), 2);

        let missing = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::Group {
                    group_id: "missing".into(),
                },
                Vec::new(),
                Vec::new(),
                None,
            ),
            limits,
        )
        .await
        .unwrap_err();
        assert_eq!(missing, "group-not-found");

        let empty_group = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::Group {
                    group_id: "empty".into(),
                },
                Vec::new(),
                Vec::new(),
                None,
            ),
            limits,
        )
        .await
        .unwrap();
        assert!(empty_group.entries.is_empty());
        assert!(empty_group.sources.is_empty());
        assert!(empty_group.cursors.is_empty());
        assert!(!empty_group.has_more);

        let all_page = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::All,
                vec!["g1".into(), "g2".into()],
                vec![
                    "build-box:/srv/c".into(),
                    "/srv/b".into(),
                    "/srv/a".into(),
                    "/srv/a".into(),
                    "/srv/unlisted".into(),
                ],
                Some(50),
            ),
            limits,
        )
        .await
        .unwrap();
        assert_eq!(
            all_page
                .sources
                .iter()
                .map(|status| status.source.key.as_str())
                .collect::<Vec<_>>(),
            vec!["/srv/a", "/srv/b", "build-box:/srv/c"]
        );
        let remote_source = all_page
            .sources
            .iter()
            .find(|status| status.source.key == "build-box:/srv/c")
            .unwrap();
        assert_eq!(remote_source.source.machine.as_deref(), Some("build-box"));
        assert_eq!(remote_source.source.parent_name.as_deref(), Some("srv"));

        assert_eq!(
            query_history_with_sources(
                &manager,
                &sources,
                history_request(
                    HistoryScope::All,
                    vec!["no-such-group".into()],
                    vec!["/srv/a".into()],
                    None,
                ),
                limits,
            )
            .await
            .unwrap_err(),
            "group-not-found"
        );
        assert_eq!(
            query_history_with_sources(
                &manager,
                &sources,
                history_request(
                    HistoryScope::Repo {
                        repo_key: "relative".into(),
                    },
                    Vec::new(),
                    Vec::new(),
                    None,
                ),
                limits,
            )
            .await
            .unwrap_err(),
            "path-unsupported"
        );
        assert_eq!(
            query_history_with_sources(
                &manager,
                &sources,
                history_request(HistoryScope::All, Vec::new(), vec!["relative".into()], None),
                limits,
            )
            .await
            .unwrap_err(),
            "path-unsupported"
        );

        let mut bad_cursor = history_request(
            HistoryScope::Repo {
                repo_key: "/srv/a".into(),
            },
            Vec::new(),
            Vec::new(),
            None,
        );
        bad_cursor.continuation = Some(HistoryContinuation {
            sources: vec![HistorySourceCursor {
                source: crate::history::HistorySource::from_key(&RepoKey::parse("/srv/a").unwrap()),
                cursor: HistoryCursor {
                    anchor: hex_hash("a"),
                    last_timestamp: Some(100),
                    last_hash: None,
                },
            }],
        });
        assert_eq!(
            query_history_with_sources(&manager, &sources, bad_cursor, limits)
                .await
                .unwrap_err(),
            "history-cursor-invalid"
        );

        let mut bad_source = history_request(
            HistoryScope::Repo {
                repo_key: "/srv/a".into(),
            },
            Vec::new(),
            Vec::new(),
            None,
        );
        bad_source.continuation = Some(HistoryContinuation {
            sources: vec![HistorySourceCursor {
                source: crate::history::HistorySource {
                    key: "relative".into(),
                    name: "x".into(),
                    parent_name: None,
                    path: "relative".into(),
                    machine: None,
                },
                cursor: HistoryCursor {
                    anchor: hex_hash("a"),
                    last_timestamp: None,
                    last_hash: None,
                },
            }],
        });
        assert_eq!(
            query_history_with_sources(&manager, &sources, bad_source, limits)
                .await
                .unwrap_err(),
            "path-unsupported"
        );
    }

    #[tokio::test]
    async fn query_history_isolates_partial_failures_and_times_out_slow_sources() {
        let (_temp, manager) = temp_manager();
        {
            let mut cfg = manager.config.lock().unwrap();
            cfg.groups = vec![group("g", "Group", &["/srv/a", "build-box:/srv/b"])];
        }
        let local_chunk = chunk("a", vec![commit_record("1", 50)]);
        let remote_chunk = chunk("b", vec![commit_record("2", 60)]);
        let group_scope = HistoryScope::Group {
            group_id: "g".into(),
        };

        let sources = static_registry(
            StaticHistorySource::chunk(local_chunk.clone()),
            StaticHistorySource::error("machine-auth-required"),
        );
        let page = query_history_with_sources(
            &manager,
            &sources,
            history_request(group_scope.clone(), Vec::new(), Vec::new(), Some(50)),
            service_limits(),
        )
        .await
        .unwrap();
        assert_eq!(page.entries.len(), 1);
        assert_eq!(page.entries[0].repo_key, "/srv/a");
        assert_eq!(page.sources.len(), 2);
        assert_eq!(page.sources[0].state, HistorySourceState::Ok);
        assert_eq!(page.sources[1].state, HistorySourceState::Unavailable);
        assert_eq!(
            page.sources[1].error_code.as_deref(),
            Some("machine-auth-required")
        );
        assert_eq!(page.cursors.len(), 1);

        let slow_sources = static_registry(
            StaticHistorySource::chunk(local_chunk.clone()),
            StaticHistorySource::chunk(remote_chunk.clone()).slow(Duration::from_millis(250)),
        );
        let deadline_limits = HistoryLimits {
            concurrency: 4,
            remote_per_machine: 2,
            source_timeout: Duration::from_millis(500),
            collect_deadline: Duration::from_millis(40),
        };
        let started = Instant::now();
        let page = query_history_with_sources(
            &manager,
            &slow_sources,
            history_request(group_scope.clone(), Vec::new(), Vec::new(), Some(50)),
            deadline_limits,
        )
        .await
        .unwrap();
        assert!(
            started.elapsed() < Duration::from_millis(400),
            "deadline should cancel the slow source promptly"
        );
        assert_eq!(page.entries.len(), 1);
        let timed_out = page
            .sources
            .iter()
            .find(|status| status.source.key == "build-box:/srv/b")
            .unwrap();
        assert_eq!(timed_out.state, HistorySourceState::Unavailable);
        assert_eq!(timed_out.error_code.as_deref(), Some("history-timeout"));

        let per_source_limits = HistoryLimits {
            concurrency: 4,
            remote_per_machine: 2,
            source_timeout: Duration::from_millis(20),
            collect_deadline: Duration::from_millis(800),
        };
        let page = query_history_with_sources(
            &manager,
            &slow_sources,
            history_request(group_scope, Vec::new(), Vec::new(), Some(50)),
            per_source_limits,
        )
        .await
        .unwrap();
        let timed_out = page
            .sources
            .iter()
            .find(|status| status.source.key == "build-box:/srv/b")
            .unwrap();
        assert_eq!(timed_out.error_code.as_deref(), Some("history-timeout"));

        let empty_sources = static_registry(
            StaticHistorySource::chunk(crate::history::HistorySourceChunk::default()),
            StaticHistorySource::chunk(crate::history::HistorySourceChunk::default()),
        );
        let page = query_history_with_sources(
            &manager,
            &empty_sources,
            history_request(
                HistoryScope::Repo {
                    repo_key: "/srv/a".into(),
                },
                Vec::new(),
                vec!["/srv/a".into()],
                Some(50),
            ),
            service_limits(),
        )
        .await
        .unwrap();
        assert!(page.entries.is_empty());
        assert!(page.cursors.is_empty());
        assert_eq!(page.sources.len(), 1);
        assert_eq!(page.sources[0].state, HistorySourceState::Empty);
        assert_eq!(page.sources[0].error_code, None);
    }

    fn git_service(dir: &Path, args: &[&str], timestamp: Option<i64>) -> String {
        let mut command = Command::new("git");
        command.current_dir(dir).args(args);
        if let Some(timestamp) = timestamp {
            let date = format!("{timestamp} +0000");
            command.env("GIT_AUTHOR_DATE", &date);
            command.env("GIT_COMMITTER_DATE", &date);
        }
        let output = command.output().expect("git must be installed");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    fn init_service_repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        git_service(dir, &["init", "-b", "main"], None);
        git_service(dir, &["config", "user.name", "Service Test"], None);
        git_service(dir, &["config", "user.email", "service@example.com"], None);
    }

    fn commit_service_repo(dir: &Path, message: &str, timestamp: i64) -> String {
        std::fs::write(dir.join("file.txt"), format!("{message}\n")).unwrap();
        git_service(dir, &["add", "."], Some(timestamp));
        git_service(
            dir,
            &["-c", "commit.gpgsign=false", "commit", "-m", message],
            Some(timestamp),
        );
        git_service(dir, &["rev-parse", "HEAD"], None)
    }

    #[tokio::test]
    async fn query_history_multi_page_walk_is_stable_anchored_and_read_only() {
        let temp = tempfile::tempdir().unwrap();
        let repo_a = temp.path().join("repo-a");
        let repo_b = temp.path().join("repo-b");
        init_service_repo(&repo_a);
        init_service_repo(&repo_b);
        let base = 1_700_000_000;
        let timestamps_a = [
            base,
            base + 1,
            base + 1,
            base + 2,
            base + 2,
            base + 2,
            base + 3,
            base + 4,
            base + 4,
        ];
        for (index, timestamp) in timestamps_a.iter().enumerate() {
            commit_service_repo(&repo_a, &format!("a{index}"), *timestamp);
        }
        for index in 0..3 {
            commit_service_repo(&repo_b, &format!("b{index}"), base + 3 - index as i64);
        }
        let key_a = repo_a.to_string_lossy().to_string();
        let key_b = repo_b.to_string_lossy().to_string();
        let config_path = temp.path().join("config.json");
        let manager = ConfigManager::from_path(config_path.clone());
        let sources = SourceRegistry::new(
            Arc::new(LocalSource::new()),
            Arc::new(StaticHistorySource::error("unused")),
        );
        let limits = service_limits();

        let before_status_a = git_service(&repo_a, &["status", "--porcelain=v1"], None);
        let before_head_a = git_service(&repo_a, &["rev-parse", "HEAD"], None);
        let before_status_b = git_service(&repo_b, &["status", "--porcelain=v1"], None);
        let before_head_b = git_service(&repo_b, &["rev-parse", "HEAD"], None);

        let initial_request = history_request(
            HistoryScope::All,
            Vec::new(),
            vec![key_a.clone(), key_b.clone()],
            Some(2),
        );
        let mut continuation: Option<HistoryContinuation> = None;
        let mut collected = Vec::new();
        let mut seen = HashSet::new();
        let mut pages = 0;
        let mut new_commit_hash: Option<String> = None;

        loop {
            let request = match &continuation {
                Some(cont) => HistoryRequest {
                    scope: HistoryScope::All,
                    group_filter_ids: Vec::new(),
                    repositories: Vec::new(),
                    continuation: Some(cont.clone()),
                    page_size: Some(2),
                },
                None => initial_request.clone(),
            };
            let page = query_history_with_sources(&manager, &sources, request, limits)
                .await
                .unwrap();
            assert!(page.entries.len() <= 2, "page respects pageSize");
            for pair in page.entries.windows(2) {
                assert!(
                    crate::history::entry_sort_cmp(&pair[0], &pair[1])
                        != std::cmp::Ordering::Greater
                );
            }
            for entry in &page.entries {
                let key = (entry.repo_key.clone(), entry.hash.clone());
                assert!(seen.insert(key), "duplicate entry across pages");
                if let Some(new_hash) = &new_commit_hash {
                    assert_ne!(&entry.hash, new_hash, "new commit leaked into Load more");
                }
                collected.push(entry.clone());
            }
            pages += 1;
            assert!(pages < 20, "pagination did not terminate");
            if pages == 1 {
                assert!(page.has_more);
                new_commit_hash =
                    Some(commit_service_repo(&repo_a, "new arrives later", base + 10));
            }
            if !page.has_more {
                assert!(page.entries.len() <= 2);
                break;
            }
            assert!(!page.cursors.is_empty());
            continuation = Some(HistoryContinuation {
                sources: page.cursors.clone(),
            });
        }

        assert!(
            pages >= 5,
            "12 commits with page size 2 span at least six pages"
        );
        assert_eq!(collected.len(), 12);
        assert!(collected
            .iter()
            .all(|entry| Some(&entry.hash) != new_commit_hash.as_ref()));
        let mut sorted = collected.clone();
        crate::history::sort_entries(&mut sorted);
        assert_eq!(sorted, collected);
        assert!(!config_path.exists(), "history must not write config");
        assert_eq!(
            git_service(&repo_a, &["status", "--porcelain=v1"], None),
            before_status_a
        );
        assert_eq!(
            git_service(&repo_b, &["status", "--porcelain=v1"], None),
            before_status_b
        );
        // The walk itself made no commit; only our explicit new commit changed
        // repo_a's HEAD. repo_b must be untouched.
        assert_eq!(
            git_service(&repo_b, &["rev-parse", "HEAD"], None),
            before_head_b
        );
        assert_ne!(
            git_service(&repo_a, &["rev-parse", "HEAD"], None),
            before_head_a
        );

        let repo_a_source =
            crate::history::HistorySource::from_key(&RepoKey::parse(&key_a).unwrap());
        let malformed_cursor = HistoryRequest {
            scope: HistoryScope::All,
            group_filter_ids: Vec::new(),
            repositories: Vec::new(),
            continuation: Some(HistoryContinuation {
                sources: vec![HistorySourceCursor {
                    source: repo_a_source.clone(),
                    cursor: HistoryCursor {
                        anchor: hex_hash("1"),
                        last_timestamp: Some(10),
                        last_hash: None,
                    },
                }],
            }),
            page_size: Some(2),
        };
        assert_eq!(
            query_history_with_sources(&manager, &sources, malformed_cursor, limits)
                .await
                .unwrap_err(),
            "history-cursor-invalid"
        );

        let lost_anchor = HistoryRequest {
            scope: HistoryScope::All,
            group_filter_ids: Vec::new(),
            repositories: Vec::new(),
            continuation: Some(HistoryContinuation {
                sources: vec![HistorySourceCursor {
                    source: repo_a_source,
                    cursor: HistoryCursor {
                        anchor: "0".repeat(40),
                        last_timestamp: None,
                        last_hash: None,
                    },
                }],
            }),
            page_size: Some(2),
        };
        let lost = query_history_with_sources(&manager, &sources, lost_anchor, limits)
            .await
            .unwrap();
        assert!(lost.entries.is_empty());
        assert!(lost.cursors.is_empty());
        assert_eq!(lost.sources.len(), 1);
        assert_eq!(lost.sources[0].state, HistorySourceState::Unavailable);
        assert_eq!(
            lost.sources[0].error_code.as_deref(),
            Some("history-changed")
        );
    }

    #[tokio::test]
    async fn query_history_merges_local_and_remote_group_members() {
        let (_temp, manager) = temp_manager();
        {
            let mut cfg = manager.config.lock().unwrap();
            cfg.groups = vec![group("g", "Group", &["/srv/a", "build-box:/srv/b"])];
        }
        let sources = static_registry(
            StaticHistorySource::chunk(chunk("a", vec![commit_record("11", 10)])),
            StaticHistorySource::chunk(chunk("b", vec![commit_record("22", 20)])),
        );
        let page = query_history_with_sources(
            &manager,
            &sources,
            history_request(
                HistoryScope::Group {
                    group_id: "g".into(),
                },
                Vec::new(),
                Vec::new(),
                Some(50),
            ),
            service_limits(),
        )
        .await
        .unwrap();
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[0].timestamp, 20);
        assert_eq!(page.entries[0].repo_key, "build-box:/srv/b");
        assert_eq!(page.entries[0].machine.as_deref(), Some("build-box"));
        assert_eq!(page.entries[1].repo_key, "/srv/a");
        assert!(page.entries[1].machine.is_none());
        assert!(page
            .sources
            .iter()
            .all(|status| status.state == HistorySourceState::Ok));
    }
}
