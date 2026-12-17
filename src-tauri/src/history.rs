//! Read-only commit history timeline domain (specs/007-history-timeline).
//!
//! This module owns the camelCase history DTOs, the shared Git-log parser, and
//! the pure scope-resolution, ordering, paging and cursor helpers. Everything
//! here is read-only: repositories and configuration are only observed.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::models::RepoGroup;
use crate::sources::RepoKey;

/// Default page size for a history request (contract C6).
pub const HISTORY_PAGE_SIZE: usize = 50;
/// Upper bound for an explicit request page size (contract C6).
pub const HISTORY_MAX_PAGE_SIZE: usize = 200;

/// The NUL-delimited Git log format shared by local GitRunner and the remote
/// script. Fields are separated by the ASCII unit separator (`\x1f`), ordered
/// as hash, short hash, author, committer timestamp, parents, subject.
pub const HISTORY_LOG_FORMAT: &str = "%H%x1f%h%x1f%an%x1f%ct%x1f%P%x1f%s";

const FIELD_SEPARATOR: char = '\u{1f}';

/// The user-visible scope of one History workspace (data-model E1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HistoryScope {
    Repo { repo_key: String },
    Group { group_id: String },
    All,
}

/// One resolved repository identity and its derived display metadata (E2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySource {
    pub key: String,
    pub name: String,
    pub parent_name: Option<String>,
    pub path: String,
    pub machine: Option<String>,
}

/// Alias used by callers that describe a repository reference in a request.
#[allow(dead_code)]
pub type HistoryRepositoryRef = HistorySource;

impl HistorySource {
    /// Derives the source descriptor from an already validated [`RepoKey`].
    pub fn from_key(key: &RepoKey) -> Self {
        let segments: Vec<&str> = key
            .path
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        let name = segments
            .last()
            .map(|segment| (*segment).to_string())
            .unwrap_or_else(|| key.path.clone());
        let parent_name = if segments.len() >= 2 {
            Some(segments[segments.len() - 2].to_string())
        } else {
            None
        };
        Self {
            key: key.format(),
            name,
            parent_name,
            path: key.path.clone(),
            machine: key.machine.clone(),
        }
    }
}

/// Availability of one resolved source for the current page (E3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistorySourceState {
    Ok,
    Empty,
    Unavailable,
}

/// One resolved source plus its availability and stable error code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySourceStatus {
    pub source: HistorySource,
    pub state: HistorySourceState,
    #[serde(default)]
    pub error_code: Option<String>,
}

/// One commit row in the flat newest-first timeline (E4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub repo_key: String,
    pub repo_name: String,
    pub machine: Option<String>,
    pub hash: String,
    pub short_hash: String,
    pub message: String,
    pub author: String,
    pub timestamp: i64,
    pub is_merge: bool,
    pub is_root: bool,
}

/// Per-repository pagination progress (E5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCursor {
    pub anchor: String,
    #[serde(default)]
    pub last_timestamp: Option<i64>,
    #[serde(default)]
    pub last_hash: Option<String>,
}

impl HistoryCursor {
    /// Validates the anchor and the paired boundary fields (contract C1).
    pub fn validate(&self) -> Result<(), String> {
        if !is_valid_hash(&self.anchor) {
            return Err("history-cursor-invalid".to_string());
        }
        match (&self.last_timestamp, &self.last_hash) {
            (None, None) => Ok(()),
            (Some(timestamp), Some(hash)) if *timestamp > 0 && is_valid_hash(hash) => Ok(()),
            _ => Err("history-cursor-invalid".to_string()),
        }
    }

    /// The optional exclusive boundary as `(timestamp, lowercase hash)`.
    pub fn boundary(&self) -> Option<(i64, String)> {
        match (&self.last_timestamp, &self.last_hash) {
            (Some(timestamp), Some(hash)) => Some((*timestamp, hash.to_ascii_lowercase())),
            _ => None,
        }
    }
}

/// One source descriptor paired with its progress cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySourceCursor {
    pub source: HistorySource,
    pub cursor: HistoryCursor,
}

/// Frozen continuation state sent by Load more (E6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryContinuation {
    #[serde(default)]
    pub sources: Vec<HistorySourceCursor>,
}

/// One history query request shared by initial, refresh, and Load more (E6).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRequest {
    pub scope: HistoryScope,
    #[serde(default)]
    pub group_filter_ids: Vec<String>,
    #[serde(default)]
    pub repositories: Vec<String>,
    #[serde(default)]
    pub continuation: Option<HistoryContinuation>,
    #[serde(default)]
    pub page_size: Option<i64>,
}

impl HistoryRequest {
    /// Effective page size: default 50, clamped to `1..=200` (contract C2/C6).
    pub fn effective_page_size(&self) -> usize {
        normalize_page_size(self.page_size)
    }
}

/// Normalizes a requested page size (contract C2/C6).
pub fn normalize_page_size(raw: Option<i64>) -> usize {
    let value = raw.unwrap_or(HISTORY_PAGE_SIZE as i64);
    value.clamp(1, HISTORY_MAX_PAGE_SIZE as i64) as usize
}

/// One response page of the flat timeline (E7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
    #[serde(default)]
    pub cursors: Vec<HistorySourceCursor>,
    #[serde(default)]
    pub sources: Vec<HistorySourceStatus>,
}

/// One parsed commit record returned by a source query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryCommit {
    pub hash: String,
    pub short_hash: String,
    pub message: String,
    pub author: String,
    pub timestamp: i64,
    pub parent_count: usize,
    pub is_merge: bool,
    pub is_root: bool,
}

/// Raw result of asking one source for a bounded page of commits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySourceChunk {
    /// Checked-out HEAD anchor, or `None` for an unborn/empty repository.
    pub anchor: Option<String>,
    #[serde(default)]
    pub commits: Vec<HistoryCommit>,
}

/// True for a 7–64 character hexadecimal hash.
pub fn is_valid_hash(value: &str) -> bool {
    (7..=64).contains(&value.len()) && value.chars().all(|character| character.is_ascii_hexdigit())
}

/// Parses the shared NUL-delimited Git-log output, skipping malformed records
/// instead of fabricating entries (contract C4, research R2).
pub fn parse_log_records(raw: &str) -> Vec<HistoryCommit> {
    if raw.contains('\0') {
        raw.split('\0').filter_map(parse_log_record).collect()
    } else {
        raw.lines().filter_map(parse_log_record).collect()
    }
}

fn parse_log_record(record: &str) -> Option<HistoryCommit> {
    let record = record.trim_matches(|character| character == '\n' || character == '\r');
    if record.is_empty() {
        return None;
    }

    let mut fields = record.splitn(6, FIELD_SEPARATOR);
    let hash = fields.next()?.to_string();
    let short = fields.next()?.to_string();
    let author = fields.next()?.to_string();
    let timestamp_raw = fields.next()?;
    let parents = fields.next()?;
    let message = fields.next()?.to_string();

    if !is_valid_hash(&hash) {
        return None;
    }
    let timestamp = timestamp_raw.trim().parse::<i64>().ok()?;
    if timestamp < 0 {
        return None;
    }

    let short_hash = if !short.is_empty() && is_valid_hash(short.as_str()) {
        short
    } else {
        hash.chars().take(7).collect()
    };
    let parent_count = parents.split_whitespace().count();

    Some(HistoryCommit {
        hash,
        short_hash,
        message,
        author,
        timestamp,
        parent_count,
        is_merge: parent_count > 1,
        is_root: parent_count == 0,
    })
}

/// Sorts commit records in the per-source `(timestamp DESC, hash ASC)` order.
pub fn sort_commit_records(commits: &mut [HistoryCommit]) {
    commits.sort_by(|left, right| {
        right
            .timestamp
            .cmp(&left.timestamp)
            .then_with(|| left.hash.cmp(&right.hash))
    });
}

/// Filters an exclusive cursor boundary, sorts, dedupes and truncates commits.
pub fn select_commits(
    commits: Vec<HistoryCommit>,
    cursor: Option<&HistoryCursor>,
    limit: usize,
) -> Vec<HistoryCommit> {
    let boundary = cursor.and_then(HistoryCursor::boundary);
    let mut filtered: Vec<HistoryCommit> = commits
        .into_iter()
        .filter(|commit| match &boundary {
            Some((timestamp, hash)) => {
                commit.timestamp < *timestamp
                    || (commit.timestamp == *timestamp && commit.hash.to_ascii_lowercase() > *hash)
            }
            None => true,
        })
        .collect();
    sort_commit_records(&mut filtered);
    let mut seen = HashSet::new();
    filtered.retain(|commit| seen.insert(commit.hash.to_ascii_lowercase()));
    filtered.truncate(limit);
    filtered
}

/// Resolves a request scope to sorted, deduplicated source descriptors
/// (contract C3). Also validates every repository key supplied with the
/// request so invalid keys fail with `path-unsupported` for every scope.
pub fn resolve_sources(
    scope: &HistoryScope,
    group_filter_ids: &[String],
    repositories: &[String],
    groups: &[RepoGroup],
) -> Result<Vec<HistorySource>, String> {
    let mut snapshot: BTreeMap<String, HistorySource> = BTreeMap::new();
    for raw in repositories {
        let key = RepoKey::parse(raw)?;
        let source = HistorySource::from_key(&key);
        snapshot.insert(source.key.clone(), source);
    }

    match scope {
        HistoryScope::Repo { repo_key } => {
            let key = RepoKey::parse(repo_key)?;
            Ok(vec![HistorySource::from_key(&key)])
        }
        HistoryScope::Group { group_id } => {
            let group = groups
                .iter()
                .find(|group| group.id == *group_id)
                .ok_or_else(|| "group-not-found".to_string())?;
            let mut members: BTreeMap<String, HistorySource> = BTreeMap::new();
            for raw in &group.repo_paths {
                let key = RepoKey::parse(raw)?;
                let source = HistorySource::from_key(&key);
                members.insert(source.key.clone(), source);
            }
            Ok(members.into_values().collect())
        }
        HistoryScope::All => {
            let selected = if group_filter_ids.is_empty() {
                None
            } else {
                let mut union: BTreeSet<String> = BTreeSet::new();
                for id in group_filter_ids {
                    let group = groups
                        .iter()
                        .find(|group| group.id == *id)
                        .ok_or_else(|| "group-not-found".to_string())?;
                    for raw in &group.repo_paths {
                        let key = RepoKey::parse(raw)?;
                        union.insert(key.format());
                    }
                }
                Some(union)
            };

            Ok(snapshot
                .into_values()
                .filter(|source| match &selected {
                    Some(union) => union.contains(&source.key),
                    None => true,
                })
                .collect())
        }
    }
}

/// Validates continuation sources and cursors before any source is queried.
pub fn validate_continuation_sources(continuation: &HistoryContinuation) -> Result<(), String> {
    for entry in &continuation.sources {
        let _ = RepoKey::parse(&entry.source.key)?;
        entry.cursor.validate()?;
    }
    Ok(())
}

/// Total order of timeline entries: `timestamp DESC, hash ASC, repoKey ASC`.
pub fn entry_sort_cmp(left: &HistoryEntry, right: &HistoryEntry) -> Ordering {
    right
        .timestamp
        .cmp(&left.timestamp)
        .then_with(|| left.hash.cmp(&right.hash))
        .then_with(|| left.repo_key.cmp(&right.repo_key))
}

/// Sorts entries by the deterministic total order.
pub fn sort_entries(entries: &mut [HistoryEntry]) {
    entries.sort_by(entry_sort_cmp);
}

/// Dedupes entries by `(repoKey, hash)`, preserving the first occurrence.
pub fn dedupe_entries(entries: Vec<HistoryEntry>) -> Vec<HistoryEntry> {
    let mut seen: HashSet<(String, String)> = HashSet::new();
    entries
        .into_iter()
        .filter(|entry| seen.insert((entry.repo_key.clone(), entry.hash.clone())))
        .collect()
}

/// Merges, sorts, dedupes, and slices entries into one page and `hasMore`.
pub fn slice_page(mut merged: Vec<HistoryEntry>, page_size: usize) -> (Vec<HistoryEntry>, bool) {
    sort_entries(&mut merged);
    let merged = dedupe_entries(merged);
    let has_more = merged.len() > page_size;
    let entries = merged.into_iter().take(page_size).collect();
    (entries, has_more)
}

/// Advances one source cursor. A source with no anchor (empty/unavailable)
/// emits no cursor; a source that consumed no entry keeps its previous cursor.
pub fn advance_cursor(
    anchor: Option<&str>,
    previous: Option<&HistoryCursor>,
    last_consumed: Option<&HistoryEntry>,
) -> Option<HistoryCursor> {
    let anchor = anchor?;
    if let Some(entry) = last_consumed {
        return Some(HistoryCursor {
            anchor: anchor.to_string(),
            last_timestamp: Some(entry.timestamp),
            last_hash: Some(entry.hash.clone()),
        });
    }
    Some(previous.cloned().unwrap_or_else(|| HistoryCursor {
        anchor: anchor.to_string(),
        last_timestamp: None,
        last_hash: None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GroupSettings;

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

    fn entry(repo: &str, hash: &str, timestamp: i64) -> HistoryEntry {
        HistoryEntry {
            repo_key: repo.to_string(),
            repo_name: repo.rsplit('/').next().unwrap_or(repo).to_string(),
            machine: None,
            hash: hash.to_string(),
            short_hash: hash.chars().take(7).collect(),
            message: format!("message {hash}"),
            author: "Author".to_string(),
            timestamp,
            is_merge: false,
            is_root: false,
        }
    }

    #[test]
    fn serializes_and_round_trips_history_dtos_camel_case() {
        let scope = HistoryScope::Repo {
            repo_key: "/srv/a".into(),
        };
        assert_eq!(
            serde_json::to_value(&scope).unwrap(),
            serde_json::json!({"kind": "repo", "repoKey": "/srv/a"})
        );
        assert_eq!(
            serde_json::from_value::<HistoryScope>(
                serde_json::json!({"kind": "group", "groupId": "g1"})
            )
            .unwrap(),
            HistoryScope::Group {
                group_id: "g1".into()
            }
        );
        assert_eq!(
            serde_json::from_value::<HistoryScope>(serde_json::json!({"kind": "all"})).unwrap(),
            HistoryScope::All
        );

        let request: HistoryRequest = serde_json::from_value(serde_json::json!({
            "scope": {"kind": "all"},
            "groupFilterIds": ["g1"],
            "repositories": ["/srv/a"],
            "continuation": null,
            "pageSize": 25
        }))
        .unwrap();
        assert_eq!(request.group_filter_ids, vec!["g1".to_string()]);
        assert_eq!(request.repositories, vec!["/srv/a".to_string()]);
        assert_eq!(request.effective_page_size(), 25);

        let defaults: HistoryRequest =
            serde_json::from_value(serde_json::json!({"scope": {"kind": "all"}})).unwrap();
        assert!(defaults.group_filter_ids.is_empty());
        assert!(defaults.repositories.is_empty());
        assert!(defaults.continuation.is_none());
        assert_eq!(defaults.effective_page_size(), HISTORY_PAGE_SIZE);

        let page = HistoryPage {
            entries: vec![entry("/srv/a", "abcdef1", 10)],
            has_more: true,
            cursors: vec![HistorySourceCursor {
                source: HistorySource::from_key(&RepoKey::parse("/srv/a").unwrap()),
                cursor: HistoryCursor {
                    anchor: "abcdef1".into(),
                    last_timestamp: Some(10),
                    last_hash: Some("abcdef1".into()),
                },
            }],
            sources: vec![HistorySourceStatus {
                source: HistorySource::from_key(&RepoKey::parse("/srv/a").unwrap()),
                state: HistorySourceState::Ok,
                error_code: None,
            }],
        };
        let json = serde_json::to_value(&page).unwrap();
        assert_eq!(json["hasMore"], true);
        assert_eq!(json["entries"][0]["repoKey"], "/srv/a");
        assert_eq!(json["entries"][0]["shortHash"], "abcdef1");
        assert_eq!(json["entries"][0]["isMerge"], false);
        assert_eq!(json["entries"][0]["isRoot"], false);
        assert_eq!(json["cursors"][0]["cursor"]["lastTimestamp"], 10);
        assert_eq!(json["sources"][0]["errorCode"], serde_json::Value::Null);
        let round_trip: HistoryPage = serde_json::from_value(json).unwrap();
        assert_eq!(round_trip, page);
    }

    #[test]
    fn clamps_page_size_to_the_documented_range() {
        assert_eq!(normalize_page_size(None), 50);
        assert_eq!(normalize_page_size(Some(0)), 1);
        assert_eq!(normalize_page_size(Some(-20)), 1);
        assert_eq!(normalize_page_size(Some(1)), 1);
        assert_eq!(normalize_page_size(Some(200)), 200);
        assert_eq!(normalize_page_size(Some(10_000)), 200);
    }

    #[test]
    fn validates_cursor_hashes_and_paired_boundary_fields() {
        let anchor = "a".repeat(40);
        let hash = "b".repeat(40);
        let valid = HistoryCursor {
            anchor: anchor.clone(),
            last_timestamp: Some(1_700_000_000),
            last_hash: Some(hash.clone()),
        };
        assert!(valid.validate().is_ok());
        assert!(HistoryCursor {
            anchor: anchor.clone(),
            last_timestamp: None,
            last_hash: None,
        }
        .validate()
        .is_ok());

        for invalid in [
            HistoryCursor {
                anchor: "xyz".into(),
                last_timestamp: None,
                last_hash: None,
            },
            HistoryCursor {
                anchor: "abc".into(),
                last_timestamp: None,
                last_hash: None,
            },
            HistoryCursor {
                anchor: anchor.clone(),
                last_timestamp: Some(1),
                last_hash: None,
            },
            HistoryCursor {
                anchor: anchor.clone(),
                last_timestamp: None,
                last_hash: Some(hash.clone()),
            },
            HistoryCursor {
                anchor: anchor.clone(),
                last_timestamp: Some(0),
                last_hash: Some(hash.clone()),
            },
            HistoryCursor {
                anchor: anchor.clone(),
                last_timestamp: Some(1),
                last_hash: Some("not-hex".into()),
            },
        ] {
            assert_eq!(invalid.validate().unwrap_err(), "history-cursor-invalid");
        }
    }

    #[test]
    fn parses_unicode_empty_subject_root_and_merge_records() {
        let full = "0123456789abcdef0123456789abcdef01234567";
        let root = "1111111111111111111111111111111111111111";
        let merge = "2222222222222222222222222222222222222222";
        let raw = format!(
            "{full}\x1f{short}\x1fJörg Müller\x1f1700000000\x1f{root} {merge}\x1fübergrößentest\tmit tab\0\
             {root}\x1f{root7}\x1fAuthor\x1f1699999999\x1f\x1f\0\
             bad-record\x1fshort\x1fAuthor\x1fnot-a-time\x1f\x1fmsg\0\
             {merge}\x1f{merge7}\x1fAuthor\x1fnot-a-time\x1f\x1fmsg\0",
            short = &full[..7],
            root7 = &root[..7],
            merge7 = &merge[..7],
        );
        let parsed = parse_log_records(&raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].message, "übergrößentest\tmit tab");
        assert_eq!(parsed[0].author, "Jörg Müller");
        assert_eq!(parsed[0].parent_count, 2);
        assert!(parsed[0].is_merge);
        assert!(!parsed[0].is_root);
        assert_eq!(parsed[1].message, "");
        assert_eq!(parsed[1].parent_count, 0);
        assert!(parsed[1].is_root);
        assert!(!parsed[1].is_merge);
        assert_eq!(parsed[1].short_hash, &root[..7]);
    }

    #[test]
    fn falls_back_to_seven_character_short_hash_when_abbreviated_hash_is_missing() {
        let hash = "abcdef1234567890abcdef1234567890abcdef12";
        let raw = format!("{hash}\x1f\x1fAuthor\x1f1700000000\x1f\x1fsubject\0");
        let parsed = parse_log_records(&raw);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].short_hash, "abcdef1");
    }

    #[test]
    fn derives_source_descriptors_from_local_and_remote_keys() {
        let local = HistorySource::from_key(&RepoKey::parse("/srv/shops/shop-a").unwrap());
        assert_eq!(local.key, "/srv/shops/shop-a");
        assert_eq!(local.name, "shop-a");
        assert_eq!(local.parent_name.as_deref(), Some("shops"));
        assert_eq!(local.path, "/srv/shops/shop-a");
        assert_eq!(local.machine, None);

        let remote =
            HistorySource::from_key(&RepoKey::parse("build-box:/srv/shops/shop-b").unwrap());
        assert_eq!(remote.key, "build-box:/srv/shops/shop-b");
        assert_eq!(remote.name, "shop-b");
        assert_eq!(remote.parent_name.as_deref(), Some("shops"));
        assert_eq!(remote.path, "/srv/shops/shop-b");
        assert_eq!(remote.machine.as_deref(), Some("build-box"));

        let root = HistorySource::from_key(&RepoKey::parse("/repo").unwrap());
        assert_eq!(root.name, "repo");
        assert_eq!(root.parent_name, None);
    }

    #[test]
    fn resolves_repo_group_and_all_scopes_with_dedupe_and_filter_union() {
        let groups = vec![
            group("g1", "One", &["/srv/b", "/srv/a", "/srv/a"]),
            group("g2", "Two", &["/srv/a", "box:/srv/c"]),
            group("empty", "Empty", &[]),
        ];

        let repo = resolve_sources(
            &HistoryScope::Repo {
                repo_key: "/srv/a".into(),
            },
            &[],
            &["/srv/a".into(), "/srv/a".into()],
            &groups,
        )
        .unwrap();
        assert_eq!(repo.len(), 1);
        assert_eq!(repo[0].key, "/srv/a");

        let group = resolve_sources(
            &HistoryScope::Group {
                group_id: "g1".into(),
            },
            &[],
            &[],
            &groups,
        )
        .unwrap();
        assert_eq!(
            group.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
            vec!["/srv/a", "/srv/b"]
        );
        assert_eq!(
            resolve_sources(
                &HistoryScope::Group {
                    group_id: "missing".into()
                },
                &[],
                &[],
                &groups
            )
            .unwrap_err(),
            "group-not-found"
        );
        assert!(resolve_sources(
            &HistoryScope::Group {
                group_id: "empty".into()
            },
            &[],
            &[],
            &groups
        )
        .unwrap()
        .is_empty());

        let all = resolve_sources(
            &HistoryScope::All,
            &[],
            &[
                "box:/srv/c".into(),
                "/srv/b".into(),
                "/srv/a".into(),
                "/srv/a".into(),
                "/srv/unlisted".into(),
            ],
            &groups,
        )
        .unwrap();
        assert_eq!(
            all.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
            vec!["/srv/a", "/srv/b", "/srv/unlisted", "box:/srv/c"]
        );

        let filtered = resolve_sources(
            &HistoryScope::All,
            &["g1".into(), "g2".into()],
            &["/srv/a".into(), "/srv/b".into(), "box:/srv/c".into()],
            &groups,
        )
        .unwrap();
        assert_eq!(
            filtered.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
            vec!["/srv/a", "/srv/b", "box:/srv/c"]
        );

        assert_eq!(
            resolve_sources(
                &HistoryScope::All,
                &["missing".into()],
                &["/srv/a".into()],
                &groups
            )
            .unwrap_err(),
            "group-not-found"
        );
        assert_eq!(
            resolve_sources(
                &HistoryScope::Repo {
                    repo_key: "relative".into()
                },
                &[],
                &[],
                &groups
            )
            .unwrap_err(),
            "path-unsupported"
        );
        assert_eq!(
            resolve_sources(&HistoryScope::All, &[], &["relative".into()], &groups).unwrap_err(),
            "path-unsupported"
        );
        assert_eq!(
            resolve_sources(
                &HistoryScope::All,
                &["g1".into()],
                &["relative".into()],
                &groups
            )
            .unwrap_err(),
            "path-unsupported"
        );
    }

    #[test]
    fn orders_dedupes_and_pages_entries_deterministically() {
        let merged = vec![
            entry("/b", "bbbbbbb", 10),
            entry("/a", "bbbbbbb", 10),
            entry("/a", "aaaaaaa", 10),
            entry("/a", "ccccccc", 11),
            entry("/a", "bbbbbbb", 10),
        ];
        let (page, has_more) = slice_page(merged, 2);
        assert!(has_more);
        assert_eq!(
            page.iter()
                .map(|item| (item.repo_key.as_str(), item.hash.as_str()))
                .collect::<Vec<_>>(),
            vec![("/a", "ccccccc"), ("/a", "aaaaaaa")]
        );

        let (all, no_more) = slice_page(
            vec![entry("/a", "aaaaaaa", 10), entry("/a", "aaaaaaa", 10)],
            10,
        );
        assert!(!no_more);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn validates_continuation_sources_and_advances_cursors() {
        let source = HistorySource::from_key(&RepoKey::parse("/srv/a").unwrap());
        let hash = "a".repeat(40);
        let cont = HistoryContinuation {
            sources: vec![HistorySourceCursor {
                source: source.clone(),
                cursor: HistoryCursor {
                    anchor: hash.clone(),
                    last_timestamp: None,
                    last_hash: None,
                },
            }],
        };
        assert!(validate_continuation_sources(&cont).is_ok());

        let invalid = HistoryContinuation {
            sources: vec![HistorySourceCursor {
                source: source.clone(),
                cursor: HistoryCursor {
                    anchor: "not-a-hash".into(),
                    last_timestamp: None,
                    last_hash: None,
                },
            }],
        };
        assert_eq!(
            validate_continuation_sources(&invalid).unwrap_err(),
            "history-cursor-invalid"
        );
        let invalid_key = HistoryContinuation {
            sources: vec![HistorySourceCursor {
                source: HistorySource {
                    key: "relative".into(),
                    ..source.clone()
                },
                cursor: HistoryCursor {
                    anchor: hash.clone(),
                    last_timestamp: None,
                    last_hash: None,
                },
            }],
        };
        assert_eq!(
            validate_continuation_sources(&invalid_key).unwrap_err(),
            "path-unsupported"
        );

        assert!(advance_cursor(None, None, None).is_none());
        let initial = advance_cursor(Some(&hash), None, None).unwrap();
        assert_eq!(initial.anchor, hash);
        assert_eq!(initial.last_timestamp, None);
        assert_eq!(initial.last_hash, None);

        let consumed = entry("/srv/a", "bbbbbbb", 123);
        let advanced = advance_cursor(Some(&hash), Some(&initial), Some(&consumed)).unwrap();
        assert_eq!(advanced.last_timestamp, Some(123));
        assert_eq!(advanced.last_hash.as_deref(), Some("bbbbbbb"));

        let kept = advance_cursor(Some(&hash), Some(&advanced), None).unwrap();
        assert_eq!(kept, advanced);
    }
}
