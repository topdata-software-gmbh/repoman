//! Remote implementation of [`RepositorySource`] over [`Transport`].
//!
//! One framed script per user-visible operation; the returned raw sections are
//! parsed with the same `review/*` parsers the local path uses, so both sources
//! produce identical DTOs (research R5/R10).

use async_trait::async_trait;
use std::sync::Arc;

use super::{
    compute_state_token, hash_bytes, repository_id, HistorySourceChunk, RepoKey, RepositorySource,
    SourceError,
};
use crate::events::RepoStatusUpdate;
use crate::git_log::{GitObserver, GitStepEvent, GitStepStatus};
use crate::history::{parse_log_records, select_commits, HistoryCursor};
use crate::machines::discovery::DiscoveredRepo;
use crate::machines::protocol::{parse_frames, FrameMeta, FrameSection};
use crate::machines::scripts::{
    action_script, branches_script, changes_script, commit_script, history_script, refresh_script,
    review_file_script, review_project_script,
};
use crate::machines::MachineRegistry;
use crate::models::{FileChange, Machine, OperationOutcome, OperationResult, RepoKind, Repository};
use crate::review::status::{
    classify_kind, parse_name_status_z, parse_numstat_z, parse_porcelain_z, status_for, NumStat,
};
use crate::review::{
    BinaryPreview, DiffFileEntry, DiffKind, DiffStatus, FilePreview, PreviewNotice,
    ProjectComparison, ProjectState, ReviewFileRequest, ReviewMode, ReviewProjectRequest,
    ReviewSummary, SavedCommit, TextPreview,
};

pub struct RemoteSource {
    registry: Arc<MachineRegistry>,
}

impl RemoteSource {
    pub fn new(registry: Arc<MachineRegistry>) -> Self {
        Self { registry }
    }

    fn machine_for(&self, key: &RepoKey) -> Result<Machine, SourceError> {
        let name = key
            .machine
            .as_deref()
            .ok_or_else(|| SourceError::new("path-unsupported"))?;
        self.registry
            .machine_by_name(name)
            .ok_or_else(|| SourceError::new("machine-not-found").with_machine(name))
    }

    async fn run(
        &self,
        machine: &Machine,
        script: &str,
        stdin: &str,
    ) -> Result<Vec<FrameSection>, SourceError> {
        let transport = self.registry.transport();
        let output = transport
            .exec(machine, script, stdin.as_bytes())
            .await
            .map_err(|error| {
                SourceError::new(error.code)
                    .with_detail(error.detail)
                    .with_machine(&machine.name)
            })?;
        parse_frames(&output).map_err(|error| {
            SourceError::new("machine-unreachable")
                .with_detail(error.to_string())
                .with_machine(&machine.name)
        })
    }

    /// One refresh operation, returning the parsed row or a transport error.
    pub async fn try_refresh(
        &self,
        key: &RepoKey,
        group_ids: Vec<String>,
    ) -> Result<Repository, SourceError> {
        let machine = self.machine_for(key)?;
        let sections = self
            .run(&machine, &refresh_script(), &format!("{}\n", key.path))
            .await?;
        let meta = meta_of(&sections).ok_or_else(|| SourceError::new("machine-unreachable"))?;
        if meta.exit != 0 {
            return Err(SourceError::new("machine-folder-unreadable").with_machine(&machine.name));
        }

        let branch = text(&sections, "branch");
        let status = text(&sections, "status");
        let statusuno = bytes(&sections, "statusuno");
        let revhead = text(&sections, "revhead");
        let headlog = text(&sections, "headlog").trim().to_string();
        let remotes = text(&sections, "remotes").trim().to_string();
        let (behind, ahead) = parse_ahead_behind(&text(&sections, "aheadbehind"));
        let operation = text(&sections, "operation");
        let diffraw = bytes(&sections, "diffraw");

        let state = super::build_repo_state(&super::RawRepoState {
            branch,
            status,
            head_log: headlog,
            remotes,
            ahead,
            behind,
            operation,
        });
        let state_token = compute_state_token(
            revhead.trim().as_bytes(),
            branch_bytes(&sections, "branch").as_slice(),
            &bytes(&sections, "lsfiles"),
            &statusuno,
        );
        let kind = match (
            text(&sections, "theme").trim(),
            text(&sections, "plugin").trim(),
        ) {
            ("1", _) => RepoKind::Theme,
            (_, "1") => RepoKind::Plugin,
            _ => RepoKind::Other,
        };
        let _ = diffraw;

        Ok(Repository {
            id: repository_id(&key.format()),
            name: last_segment(&key.path),
            path: key.format(),
            is_accessible: true,
            state,
            group_ids,
            kind,
            machine: Some(machine.name),
            machine_id: Some(machine.id),
            state_token,
        })
    }

    async fn try_changes(&self, key: &RepoKey) -> Result<Vec<FileChange>, SourceError> {
        let machine = self.machine_for(key)?;
        let sections = self
            .run(&machine, &changes_script(), &format!("{}\n", key.path))
            .await?;
        Ok(super::parse_file_changes(&text(&sections, "changes")))
    }

    pub async fn try_review_project(
        &self,
        request: &ReviewProjectRequest,
    ) -> Result<ProjectComparison, SourceError> {
        let key = RepoKey::parse(&request.path)?;
        let machine = self.machine_for(&key)?;
        let stdin = format!(
            "{}\n{}\n{}\n",
            mode_str(request.mode),
            request.commit_hash.as_deref().unwrap_or("-"),
            key.path
        );
        let sections = self.run(&machine, &review_project_script(), &stdin).await?;
        if let Some(error) = section(&sections, "error") {
            return Err(SourceError::new(error.text().trim()).with_machine(&machine.name));
        }

        let mut comparison = comparison_shell(&key, request.mode, &machine);
        match request.mode {
            ReviewMode::Unsaved => {
                let operation = text(&sections, "operation");
                let operation_active = matches!(
                    operation.as_str(),
                    "merging" | "rebasing" | "cherry-picking"
                );
                let entries = unsaved_entries(
                    &bytes(&sections, "statusz"),
                    &bytes(&sections, "numstat"),
                    operation_active,
                );
                comparison.files = entries;
            }
            ReviewMode::Save => {
                let entries = saved_entries(
                    &bytes(&sections, "namestatus"),
                    &bytes(&sections, "numstat"),
                );
                comparison.files = entries;
                comparison.saved = parse_saved(&text(&sections, "saved")).map(|mut saved| {
                    saved.hash = text(&sections, "target").trim().to_string();
                    saved
                });
            }
        }
        comparison.summary = summarize(&comparison.files);
        comparison.state = if comparison.files.is_empty() {
            ProjectState::Empty
        } else {
            ProjectState::Ready
        };
        comparison.content_token = hash_bytes(&bytes(&sections, "diffraw"));
        Ok(comparison)
    }

    async fn try_state_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        let row = self.try_refresh(key, Vec::new()).await?;
        Ok(row.state_token)
    }

    async fn try_history_page(
        &self,
        key: &RepoKey,
        cursor: Option<&HistoryCursor>,
        limit: usize,
    ) -> Result<HistorySourceChunk, SourceError> {
        if let Some(cursor) = cursor {
            cursor.validate().map_err(SourceError::new)?;
        }
        let machine = self.machine_for(key)?;
        let limit = limit.clamp(1, 1000);
        let anchor = cursor
            .map(|cursor| cursor.anchor.clone())
            .unwrap_or_else(|| "-".to_string());
        let last_timestamp = cursor
            .and_then(|cursor| cursor.last_timestamp)
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string());
        let last_hash = cursor
            .and_then(|cursor| cursor.last_hash.clone())
            .unwrap_or_else(|| "-".to_string());
        let stdin = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            key.path, anchor, last_timestamp, last_hash, limit
        );
        let sections = self.run(&machine, &history_script(), &stdin).await?;
        let meta = meta_of(&sections)
            .ok_or_else(|| SourceError::new("machine-unreachable").with_machine(&machine.name))?;
        if meta.exit != 0 {
            let code = if meta.exit == 1 {
                "machine-folder-unreadable"
            } else {
                "not-a-repository"
            };
            return Err(SourceError::new(code).with_machine(&machine.name));
        }
        if let Some(error) = section(&sections, "error") {
            let code = error.text().trim().to_string();
            return Err(SourceError::new(code).with_machine(&machine.name));
        }
        if text(&sections, "state").trim() == "unborn" {
            return Ok(HistorySourceChunk::default());
        }
        let anchor = text(&sections, "anchor").trim().to_string();
        if anchor.is_empty() {
            return Err(SourceError::new("not-a-repository").with_machine(&machine.name));
        }
        let raw = text(&sections, "commits");
        let parsed = parse_log_records(&raw);
        let commits = select_commits(parsed, cursor, limit);
        Ok(HistorySourceChunk {
            anchor: Some(anchor),
            commits,
        })
    }

    async fn try_content_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        let machine = self.machine_for(key)?;
        let sections = self
            .run(&machine, &refresh_script(), &format!("{}\n", key.path))
            .await?;
        Ok(hash_bytes(&bytes(&sections, "diffraw")))
    }

    async fn try_branches(&self, key: &RepoKey) -> Result<Vec<String>, SourceError> {
        let machine = self.machine_for(key)?;
        let sections = self
            .run(&machine, &branches_script(), &format!("{}\n", key.path))
            .await?;
        Ok(text(&sections, "branches")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect())
    }

    async fn try_action(
        &self,
        key: &RepoKey,
        action: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        let machine = match self.machine_for(key) {
            Ok(machine) => machine,
            Err(error) => return failed_result(key, &error.code, &error.code),
        };
        let stdin = format!("{action}\n{}\n", key.path);
        let command = action_command(action);
        let run_id = uuid::Uuid::new_v4().to_string();
        observer.on_step(&GitStepEvent {
            run_id: run_id.clone(),
            repo_path: key.format(),
            macro_id: action.to_string(),
            title: command.to_string(),
            step_index: 0,
            comment: format!("Run {command} on {}", machine.name),
            command: command.to_string(),
            status: GitStepStatus::Running,
            duration_ms: 0,
            message: None,
            alias: None,
            machine: Some(machine.name.clone()),
        });

        match self.run(&machine, &action_script(), &stdin).await {
            Ok(sections) => {
                let meta = meta_of(&sections).unwrap_or_default();
                let output = text(&sections, "output");
                let success = meta.exit == 0;
                observer.on_step(&GitStepEvent {
                    run_id: run_id.clone(),
                    repo_path: key.format(),
                    macro_id: action.to_string(),
                    title: command.to_string(),
                    step_index: 0,
                    comment: format!("Run {command} on {}", machine.name),
                    command: command.to_string(),
                    status: if success {
                        GitStepStatus::Ok
                    } else {
                        GitStepStatus::Failed
                    },
                    duration_ms: 0,
                    message: if success { None } else { Some(output.clone()) },
                    alias: None,
                    machine: Some(machine.name.clone()),
                });
                OperationResult {
                    repo_path: key.format(),
                    success,
                    output,
                    error: if success {
                        None
                    } else {
                        Some("The action could not be completed.".to_string())
                    },
                    run_id: Some(run_id),
                    commit_hash: None,
                    outcome: if success {
                        OperationOutcome::Success
                    } else {
                        OperationOutcome::Failed
                    },
                    error_code: None,
                }
            }
            Err(error) => {
                observer.on_step(&GitStepEvent {
                    run_id: run_id.clone(),
                    repo_path: key.format(),
                    macro_id: action.to_string(),
                    title: command.to_string(),
                    step_index: 0,
                    comment: format!("Run {command} on {}", machine.name),
                    command: command.to_string(),
                    status: GitStepStatus::Failed,
                    duration_ms: 0,
                    message: Some(error.code.clone()),
                    alias: None,
                    machine: Some(machine.name.clone()),
                });
                // A dropped stream after dispatch is honestly unknown (FR-012).
                OperationResult {
                    repo_path: key.format(),
                    success: false,
                    output: String::new(),
                    error: Some("We could not confirm whether the action finished.".to_string()),
                    run_id: Some(run_id),
                    commit_hash: None,
                    outcome: OperationOutcome::Unknown,
                    error_code: Some("action-outcome-unknown".to_string()),
                }
            }
        }
    }

    async fn try_commit(
        &self,
        key: &RepoKey,
        message: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        let machine = match self.machine_for(key) {
            Ok(machine) => machine,
            Err(error) => return failed_result(key, &error.code, &error.code),
        };
        let stdin = format!("{}\n{}\n", key.path, message);
        let run_id = uuid::Uuid::new_v4().to_string();
        match self.run(&machine, &commit_script(), &stdin).await {
            Ok(sections) => {
                let meta = meta_of(&sections).unwrap_or_default();
                let output = text(&sections, "output");
                let commit_output = text(&sections, "commit");
                let success = meta.exit == 0;
                observer.on_step(&GitStepEvent {
                    run_id: run_id.clone(),
                    repo_path: key.format(),
                    macro_id: "commit".into(),
                    title: "Save changes".into(),
                    step_index: 0,
                    comment: format!("Save the changes on {}", machine.name),
                    command: "git commit".into(),
                    status: if success {
                        GitStepStatus::Ok
                    } else {
                        GitStepStatus::Failed
                    },
                    duration_ms: 0,
                    message: if success {
                        None
                    } else {
                        Some(commit_output.clone())
                    },
                    alias: None,
                    machine: Some(machine.name.clone()),
                });
                OperationResult {
                    repo_path: key.format(),
                    success,
                    output: format!("{output}{commit_output}"),
                    error: if success {
                        None
                    } else {
                        Some(if meta.exit == 3 {
                            "There are no changes to save.".to_string()
                        } else {
                            "The changes could not be saved.".to_string()
                        })
                    },
                    run_id: Some(run_id),
                    commit_hash: if success {
                        Some(text(&sections, "head").trim().to_string())
                    } else {
                        None
                    },
                    outcome: if success {
                        OperationOutcome::Success
                    } else {
                        OperationOutcome::Failed
                    },
                    error_code: None,
                }
            }
            Err(_error) => OperationResult {
                repo_path: key.format(),
                success: false,
                output: String::new(),
                error: Some("We could not confirm whether the save finished.".to_string()),
                run_id: Some(run_id),
                commit_hash: None,
                outcome: OperationOutcome::Unknown,
                error_code: Some("action-outcome-unknown".to_string()),
            },
        }
    }
}

#[async_trait]
impl RepositorySource for RemoteSource {
    async fn refresh(&self, key: &RepoKey, group_ids: Vec<String>) -> Repository {
        match self.try_refresh(key, group_ids.clone()).await {
            Ok(row) => row,
            Err(_) => Repository {
                id: repository_id(&key.format()),
                name: last_segment(&key.path),
                path: key.format(),
                is_accessible: false,
                state: Default::default(),
                group_ids,
                kind: RepoKind::Other,
                machine: key.machine.clone(),
                machine_id: None,
                state_token: String::new(),
            },
        }
    }

    async fn list_changes(&self, key: &RepoKey) -> Vec<FileChange> {
        self.try_changes(key).await.unwrap_or_default()
    }

    async fn list_branches(&self, key: &RepoKey) -> Vec<String> {
        self.try_branches(key).await.unwrap_or_default()
    }

    async fn review_project(
        &self,
        request: ReviewProjectRequest,
    ) -> Result<ProjectComparison, SourceError> {
        self.try_review_project(&request).await
    }

    async fn history_page(
        &self,
        key: &RepoKey,
        cursor: Option<&HistoryCursor>,
        limit: usize,
    ) -> Result<HistorySourceChunk, SourceError> {
        self.try_history_page(key, cursor, limit).await
    }

    async fn review_file(&self, request: ReviewFileRequest) -> Result<FilePreview, SourceError> {
        let key = RepoKey::parse(&request.path)?;
        let machine = self.machine_for(&key)?;
        let project = self
            .try_review_project(&ReviewProjectRequest {
                path: request.path.clone(),
                mode: request.mode,
                commit_hash: request.commit_hash.clone(),
            })
            .await?;
        let entry = project
            .files
            .into_iter()
            .find(|entry| entry.path == request.file_path);
        let Some(entry) = entry else {
            if request.mode == ReviewMode::Save && request.commit_hash.is_none() {
                return Ok(missing_preview(
                    &request.file_path,
                    request.old_path.clone(),
                ));
            }
            return Err(SourceError::new("unknown-file"));
        };

        let stdin = format!(
            "{}\n{}\n{}\n{}\n{}\n",
            mode_str(request.mode),
            request.commit_hash.as_deref().unwrap_or("-"),
            key.path,
            request.file_path,
            request.old_path.as_deref().unwrap_or("-"),
        );
        let sections = self.run(&machine, &review_file_script(), &stdin).await?;
        let diff = text(&sections, "diff").trim().to_string();
        let old = (entry.status != DiffStatus::New).then(|| bytes(&sections, "blob-old"));
        let new = (entry.status != DiffStatus::Deleted).then(|| bytes(&sections, "blob-new"));

        Ok(build_preview(&entry, old, new, &diff))
    }

    async fn state_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        self.try_state_token(key).await
    }

    async fn content_token(&self, key: &RepoKey) -> Result<String, SourceError> {
        self.try_content_token(key).await
    }

    async fn execute_action(
        &self,
        key: &RepoKey,
        action: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        self.try_action(key, action, observer).await
    }

    async fn checkout_branch(
        &self,
        key: &RepoKey,
        branch: &str,
        auto_stash: bool,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        let _ = auto_stash;
        self.try_action(key, &format!("checkout:{branch}"), observer)
            .await
    }

    async fn commit(
        &self,
        key: &RepoKey,
        message: &str,
        observer: &dyn GitObserver,
    ) -> OperationResult {
        self.try_commit(key, message, observer).await
    }
}

fn mode_str(mode: ReviewMode) -> &'static str {
    match mode {
        ReviewMode::Unsaved => "unsaved",
        ReviewMode::Save => "save",
    }
}

fn action_command(action: &str) -> &'static str {
    match action {
        "fetch" => "git fetch --prune",
        "pull" => "git pull --ff-only",
        "push" => "git push",
        "stash" => "git stash push --include-untracked",
        "stash_pop" => "git stash pop",
        "checkout" => "git switch",
        _ => "git",
    }
}

fn section<'a>(sections: &'a [FrameSection], name: &str) -> Option<&'a FrameSection> {
    sections.iter().find(|section| section.name == name)
}

fn text(sections: &[FrameSection], name: &str) -> String {
    section(sections, name)
        .map(|section| section.text())
        .unwrap_or_default()
}

fn bytes(sections: &[FrameSection], name: &str) -> Vec<u8> {
    section(sections, name)
        .map(|section| section.payload.clone())
        .unwrap_or_default()
}

fn branch_bytes(sections: &[FrameSection], name: &str) -> Vec<u8> {
    text(sections, name).trim().as_bytes().to_vec()
}

fn meta_of(sections: &[FrameSection]) -> Option<FrameMeta> {
    section(sections, "meta").map(|section| FrameMeta::parse(&section.text()))
}

fn parse_ahead_behind(raw: &str) -> (usize, usize) {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() == 2 {
        let behind = parts[0].parse().unwrap_or(0);
        let ahead = parts[1].parse().unwrap_or(0);
        (behind, ahead)
    } else {
        (0, 0)
    }
}

fn last_segment(path: &str) -> String {
    path.rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn comparison_shell(key: &RepoKey, mode: ReviewMode, machine: &Machine) -> ProjectComparison {
    ProjectComparison {
        path: key.format(),
        name: last_segment(&key.path),
        mode,
        state: ProjectState::Ready,
        files: Vec::new(),
        summary: ReviewSummary::default(),
        saved: None,
        error: None,
        machine: Some(machine.name.clone()),
        content_token: String::new(),
    }
}

fn summarize(files: &[DiffFileEntry]) -> ReviewSummary {
    let mut summary = ReviewSummary {
        file_count: files.len(),
        ..ReviewSummary::default()
    };
    for entry in files {
        summary.added_lines += entry.added_lines;
        summary.removed_lines += entry.removed_lines;
    }
    summary
}

fn zero_for_binary(stat: Option<&NumStat>) -> (usize, usize) {
    match stat {
        Some(stat) if !stat.binary => (stat.added, stat.removed),
        _ => (0, 0),
    }
}

fn unsaved_entries(statusz: &[u8], numstat_z: &[u8], operation_active: bool) -> Vec<DiffFileEntry> {
    let raw = parse_porcelain_z(statusz);
    let numstat = parse_numstat_z(numstat_z);
    let mut entries = Vec::with_capacity(raw.len());
    for item in raw {
        let status = status_for(&item.code, item.unmerged, operation_active);
        let stat = numstat.get(&item.path);
        let kind = classify_kind(&item.path, stat, &[]);
        let (added_lines, removed_lines) = zero_for_binary(stat);
        entries.push(DiffFileEntry {
            path: item.path,
            old_path: item.old_path,
            status,
            kind,
            whitespace_only: false,
            added_lines,
            removed_lines,
        });
    }
    entries.sort_by_key(|entry| entry.path.to_lowercase());
    entries
}

fn saved_entries(name_status_z: &[u8], numstat_z: &[u8]) -> Vec<DiffFileEntry> {
    let raw = parse_name_status_z(name_status_z);
    let numstat = parse_numstat_z(numstat_z);
    let mut entries = Vec::with_capacity(raw.len());
    for (status, old_path, path) in raw {
        let stat = numstat.get(&path);
        let kind = classify_kind(&path, stat, &[]);
        let (added_lines, removed_lines) = zero_for_binary(stat);
        entries.push(DiffFileEntry {
            path,
            old_path,
            status,
            kind,
            whitespace_only: false,
            added_lines,
            removed_lines,
        });
    }
    entries
}

fn parse_saved(raw: &str) -> Option<SavedCommit> {
    let trimmed = raw.trim_end_matches('\n');
    let (message, timestamp) = trimmed.split_once('\0')?;
    Some(SavedCommit {
        hash: String::new(),
        message: message.to_string(),
        timestamp: timestamp.trim().parse().ok()?,
    })
}

fn build_preview(
    entry: &DiffFileEntry,
    old: Option<Vec<u8>>,
    new: Option<Vec<u8>>,
    diff_text: &str,
) -> FilePreview {
    let mut preview = FilePreview {
        path: entry.path.clone(),
        old_path: entry.old_path.clone(),
        status: entry.status,
        kind: entry.kind,
        whitespace_only: entry.whitespace_only,
        added_lines: entry.added_lines,
        removed_lines: entry.removed_lines,
        notice: None,
        text: None,
        image: None,
        binary: None,
    };
    match entry.kind {
        DiffKind::Text => {
            let old_text = old
                .as_deref()
                .map(|bytes| String::from_utf8_lossy(bytes).to_string())
                .unwrap_or_default();
            let new_text = new
                .as_deref()
                .map(|bytes| String::from_utf8_lossy(bytes).to_string())
                .unwrap_or_default();
            preview.text = Some(crate::review::text::build_preview(
                &old_text, &new_text, diff_text,
            ));
        }
        DiffKind::Image => {
            let image =
                crate::review::image::build_preview(&entry.path, old.as_deref(), new.as_deref());
            preview.notice = match image.state {
                crate::review::ImageState::Ready => None,
                crate::review::ImageState::TooLarge => Some(PreviewNotice::TooLarge),
                crate::review::ImageState::Unsupported => Some(PreviewNotice::Unsupported),
                crate::review::ImageState::Corrupt => Some(PreviewNotice::Corrupt),
                crate::review::ImageState::Missing => Some(PreviewNotice::Missing),
            };
            preview.image = Some(image);
        }
        DiffKind::Binary => {
            preview.notice = Some(PreviewNotice::Unsupported);
            preview.binary = Some(BinaryPreview {
                old_bytes: old.map(|bytes| bytes.len()).unwrap_or(0),
                new_bytes: new.map(|bytes| bytes.len()).unwrap_or(0),
            });
        }
    }
    preview
}

fn missing_preview(path: &str, old_path: Option<String>) -> FilePreview {
    FilePreview {
        path: path.to_string(),
        old_path,
        status: DiffStatus::Modified,
        kind: DiffKind::Text,
        whitespace_only: false,
        added_lines: 0,
        removed_lines: 0,
        notice: Some(PreviewNotice::Missing),
        text: Some(TextPreview {
            rows: Vec::new(),
            truncated: false,
            truncation_reason: None,
            raw: None,
            language: None,
        }),
        image: None,
        binary: None,
    }
}

fn failed_result(key: &RepoKey, code: &str, error: &str) -> OperationResult {
    OperationResult {
        repo_path: key.format(),
        success: false,
        output: String::new(),
        error: Some(error.to_string()),
        run_id: None,
        commit_hash: None,
        outcome: OperationOutcome::Failed,
        error_code: Some(code.to_string()),
    }
}

/// Maps a discovery result to runtime rows for one machine.
pub fn discovered_rows(
    machine: &Machine,
    repos: &[DiscoveredRepo],
    group_ids_for: impl Fn(&str) -> Vec<String>,
) -> Vec<Repository> {
    repos
        .iter()
        .map(|repo| {
            let key = RepoKey::remote(&machine.name, &repo.path);
            Repository {
                id: repository_id(&key.format()),
                name: repo.name.clone(),
                path: key.format(),
                is_accessible: true,
                state: Default::default(),
                group_ids: group_ids_for(&key.format()),
                kind: repo.kind,
                machine: Some(machine.name.clone()),
                machine_id: Some(machine.id.clone()),
                state_token: String::new(),
            }
        })
        .collect()
}

/// Convenience for the monitor: one delta from a refreshed row.
pub fn status_update(row: &Repository, content_token: Option<String>) -> RepoStatusUpdate {
    RepoStatusUpdate {
        key: row.path.clone(),
        is_accessible: row.is_accessible,
        state: row.state.clone(),
        state_token: row.state_token.clone(),
        content_token,
    }
}
