//! User-triggered remote discovery (research R4).
//!
//! One static `find` script, roots and depth over stdin, NUL-free tab-delimited
//! results framed like every other response. Discovery is the only operation
//! that walks a machine's filesystem (FR-004).

use std::sync::Arc;
use std::time::Instant;

use crate::models::{Machine, RepoKind};
use crate::scanner::{ScanObserver, ScanProgressEvent};

use super::connection::Transport;
use super::protocol::{parse_frames, FrameError};
use super::scripts::discovery_script;
use crate::sources::SourceError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredRepo {
    pub path: String,
    pub name: String,
    pub kind: RepoKind,
}

fn frame_error(error: FrameError) -> SourceError {
    SourceError::new("machine-unreachable").with_detail(error.to_string())
}

/// Parses `<kind>\t<absolute path>` lines from the `repos` section.
pub fn parse_repos(text: &str) -> Vec<DiscoveredRepo> {
    text.lines()
        .filter_map(|line| {
            let (kind, path) = line.split_once('\t')?;
            if path.is_empty() || !path.starts_with('/') {
                return None;
            }
            let kind = match kind {
                "theme" => RepoKind::Theme,
                "plugin" => RepoKind::Plugin,
                _ => RepoKind::Other,
            };
            let name = path
                .rsplit('/')
                .find(|segment| !segment.is_empty())
                .unwrap_or(path)
                .to_string();
            Some(DiscoveredRepo {
                path: path.to_string(),
                name,
                kind,
            })
        })
        .collect()
}

/// Runs discovery and streams `started`/`found`/`inspected`/`done` events.
pub async fn discover(
    transport: &dyn Transport,
    machine: &Machine,
    roots: &[String],
    max_depth: usize,
    run_id: &str,
    observer: Arc<dyn ScanObserver>,
) -> Result<Vec<DiscoveredRepo>, SourceError> {
    if roots.is_empty() {
        return Err(SourceError::new("machine-has-no-scan-paths").with_machine(&machine.name));
    }

    let mut input = format!("{}\n", max_depth.max(1));
    for root in roots {
        input.push_str(root);
        input.push('\n');
    }
    let started_at = super::config::now_ms();
    observer.on_progress(
        &ScanProgressEvent::started(run_id, roots.to_vec(), started_at)
            .in_machine(Some(&machine.name)),
    );
    let started = Instant::now();

    let output = transport
        .exec(machine, &discovery_script(), input.as_bytes())
        .await
        .map_err(|error| {
            SourceError::new(error.code)
                .with_detail(error.detail)
                .with_machine(&machine.name)
        })?;

    let sections = parse_frames(&output).map_err(frame_error)?;
    let meta = sections
        .iter()
        .find(|section| section.name == "meta")
        .map(|section| super::protocol::FrameMeta::parse(&section.text()))
        .ok_or_else(|| SourceError::new("machine-unreachable"))?;
    if meta.exit != 0 {
        observer.on_progress(
            &ScanProgressEvent::done(
                run_id,
                0,
                started.elapsed().as_millis() as u64,
                Some("machine-folder-unreadable".to_string()),
            )
            .in_machine(Some(&machine.name)),
        );
        return Err(SourceError::new("machine-folder-unreadable").with_machine(&machine.name));
    }

    let repos = sections
        .iter()
        .find(|section| section.name == "repos")
        .map(|section| parse_repos(&section.text()))
        .unwrap_or_default();

    let mut sorted = repos;
    sorted.sort_by_key(|repo| repo.path.to_lowercase());
    sorted.dedup_by(|a, b| a.path == b.path);

    for repo in &sorted {
        observer.on_progress(
            &ScanProgressEvent::found(
                run_id,
                roots.first().map(String::as_str).unwrap_or(""),
                &repo.path,
                &repo.name,
            )
            .in_machine(Some(&machine.name)),
        );
        observer.on_progress(
            &ScanProgressEvent::inspected(run_id, &repo.path, repo.kind)
                .in_machine(Some(&machine.name)),
        );
    }

    observer.on_progress(
        &ScanProgressEvent::done(
            run_id,
            sorted.len(),
            started.elapsed().as_millis() as u64,
            None,
        )
        .in_machine(Some(&machine.name)),
    );
    Ok(sorted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_kind_and_path_lines() {
        let repos = parse_repos(
            "theme\t/srv/shops/theme-a\nplugin\t/srv/shops/plugin-b\nother\t/srv/other\n",
        );
        assert_eq!(repos.len(), 3);
        assert_eq!(repos[0].kind, RepoKind::Theme);
        assert_eq!(repos[0].name, "theme-a");
        assert_eq!(repos[1].kind, RepoKind::Plugin);
        assert_eq!(repos[2].kind, RepoKind::Other);
    }

    #[test]
    fn ignores_malformed_lines() {
        let repos = parse_repos("nokind\nother\t\nother\trelative/path\n");
        assert!(repos.is_empty());
    }
}
