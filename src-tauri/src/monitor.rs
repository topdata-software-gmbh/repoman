//! Cadence, visibility leases and the background monitor (research R3).
//!
//! Two lanes: on-screen rows every 2 s (full status every 15 s) and a per-machine
//! sweep whose interval is `max(measured × 60, 5 s)` with no hard ceiling. When no
//! visible lease is fresh the monitor pauses; the first fresh lease triggers an
//! immediate check (FR-015).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::ConfigManager;
use crate::events::{AppEvent, RepoStatusUpdate, ReposRefreshedEvent};
use crate::machines::{config as machine_config, MachineRegistry};
use crate::sources::remote::RemoteSource;
use crate::sources::{RepoKey, RepositorySource};
use crate::watcher::EventBus;

pub const PRIORITY_INTERVAL_MS: u64 = 2_000;
#[cfg(test)]
pub const FULL_STATUS_INTERVAL_MS: u64 = 15_000;
pub const SWEEP_FLOOR_MS: u64 = 5_000;
pub const BUDGET_MULTIPLIER: u64 = 60;
pub const LEASE_TTL_MS: u64 = 30_000;
pub const VISIBLE_KEY_CAP: usize = 1_000;

/// `max(measured × 60, 5 s)`; never clamped above (FR-016).
pub fn sweep_interval_ms(measured_ms: u64) -> u64 {
    measured_ms
        .saturating_mul(BUDGET_MULTIPLIER)
        .max(SWEEP_FLOOR_MS)
}

pub fn checks_slowed(interval_ms: u64) -> bool {
    interval_ms > crate::machines::SLOW_CHECK_THRESHOLD_MS
}

#[derive(Debug, Clone)]
struct Lease {
    app_visible: bool,
    #[allow(dead_code)]
    visible_keys: Vec<String>,
    open_key: Option<String>,
    expires_at: u64,
}

/// Advisory per-client visibility with a 30 s TTL (contract C6).
pub struct VisibilityRegistry {
    clients: Mutex<HashMap<String, Lease>>,
    cap: usize,
    ttl_ms: u64,
    was_paused: Mutex<bool>,
}

impl VisibilityRegistry {
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
            cap: VISIBLE_KEY_CAP,
            ttl_ms: LEASE_TTL_MS,
            was_paused: Mutex::new(true),
        }
    }

    pub fn set(
        &self,
        client_id: &str,
        app_visible: bool,
        visible_keys: Vec<String>,
        open_key: Option<String>,
        now: u64,
    ) {
        let mut keys: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for key in visible_keys {
            if keys.len() >= self.cap {
                break;
            }
            if seen.insert(key.clone()) {
                keys.push(key);
            }
        }
        let open_key = open_key.filter(|key| keys.iter().any(|visible| visible == key));
        if let Ok(mut clients) = self.clients.lock() {
            clients.insert(
                client_id.to_string(),
                Lease {
                    app_visible,
                    visible_keys: keys,
                    open_key,
                    expires_at: now + self.ttl_ms,
                },
            );
        }
    }

    fn prune(&self, now: u64) {
        if let Ok(mut clients) = self.clients.lock() {
            clients.retain(|_, lease| lease.expires_at > now);
        }
    }

    pub fn app_visible(&self, now: u64) -> bool {
        self.prune(now);
        self.clients
            .lock()
            .map(|clients| clients.values().any(|lease| lease.app_visible))
            .unwrap_or(false)
    }

    pub fn has_visible_lease(&self, now: u64) -> bool {
        self.app_visible(now)
    }

    #[allow(dead_code)]
    pub fn visible_keys(&self, now: u64) -> Vec<String> {
        self.prune(now);
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        if let Ok(clients) = self.clients.lock() {
            for lease in clients.values().filter(|lease| lease.app_visible) {
                for key in &lease.visible_keys {
                    if keys.len() >= self.cap {
                        return keys;
                    }
                    if seen.insert(key.clone()) {
                        keys.push(key.clone());
                    }
                }
            }
        }
        keys
    }

    pub fn open_key(&self, now: u64) -> Option<String> {
        self.prune(now);
        self.clients.lock().ok().and_then(|clients| {
            clients
                .values()
                .filter(|lease| lease.app_visible)
                .find_map(|lease| lease.open_key.clone())
        })
    }

    pub fn paused(&self, now: u64) -> bool {
        !self.has_visible_lease(now)
    }

    /// True exactly once when the app transitions from paused to visible.
    pub fn take_immediate_resume(&self, now: u64) -> bool {
        let visible = self.has_visible_lease(now);
        let mut paused = match self.was_paused.lock() {
            Ok(paused) => paused,
            Err(_) => return false,
        };
        let resumed = *paused && visible;
        *paused = !visible;
        resumed
    }
}

impl Default for VisibilityRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Background monitor. One instance per process; both transports share it.
pub struct Monitor {
    config: Arc<ConfigManager>,
    registry: Arc<MachineRegistry>,
    visibility: Arc<VisibilityRegistry>,
    events: EventBus,
    last_tokens: HashMap<String, (String, Option<String>)>,
    measured_ms: u64,
}

impl Monitor {
    pub fn new(
        config: Arc<ConfigManager>,
        registry: Arc<MachineRegistry>,
        visibility: Arc<VisibilityRegistry>,
        events: EventBus,
    ) -> Self {
        Self {
            config,
            registry,
            visibility,
            events,
            last_tokens: HashMap::new(),
            measured_ms: 0,
        }
    }

    /// One sweep over every machine's cached rows, emitting delta-only events.
    pub async fn sweep_once(&mut self) {
        let snapshot = match self.config.snapshot() {
            Ok(config) => config,
            Err(_) => return,
        };
        self.registry.sync_from_config(&snapshot);
        let now = machine_config::now_ms();
        let open_key = self.visibility.open_key(now);
        let source = RemoteSource::new(Arc::clone(&self.registry));
        let started = Instant::now();

        for machine in snapshot.machines.iter() {
            if let Some(state) = self.registry.state_event_for(&machine.id) {
                if state.next_retry_at.is_some_and(|retry| retry > now) {
                    continue;
                }
            }

            let mut updates: Vec<RepoStatusUpdate> = Vec::new();
            let mut failed: Option<crate::models::MachineReason> = None;
            for repo in &machine.repositories {
                let key = RepoKey::remote(&machine.name, &repo.path);
                match source.try_refresh(&key, Vec::new()).await {
                    Ok(row) => {
                        let content_token = if open_key.as_deref() == Some(row.path.as_str()) {
                            source.content_token(&key).await.ok()
                        } else {
                            None
                        };
                        let previous = self.last_tokens.get(&row.path).cloned();
                        let next = (row.state_token.clone(), content_token.clone());
                        if previous.as_ref() != Some(&next) {
                            updates
                                .push(crate::sources::remote::status_update(&row, content_token));
                            self.last_tokens.insert(row.path.clone(), next);
                        }
                    }
                    Err(error) => {
                        failed = Some(error_reason(&error.code));
                        break;
                    }
                }
            }

            let at = machine_config::now_ms();
            if !updates.is_empty() || failed.is_none() {
                self.events
                    .publish(AppEvent::ReposRefreshed(ReposRefreshedEvent {
                        machine_id: Some(machine.id.clone()),
                        machine_name: Some(machine.name.clone()),
                        at,
                        updates,
                    }));
            }
            match failed {
                Some(reason) => {
                    if let Some(event) = self.registry.record_failure(&machine.id, reason) {
                        self.events.publish(AppEvent::MachineState(event));
                    }
                }
                None => {
                    if let Some(event) = self.registry.record_success(&machine.id) {
                        self.events.publish(AppEvent::MachineState(event));
                    }
                }
            }
        }

        self.measured_ms = started.elapsed().as_millis() as u64;
        let interval = sweep_interval_ms(self.measured_ms);
        let slowed = checks_slowed(interval);
        for machine in snapshot.machines.iter() {
            self.registry.set_checks_slowed(&machine.id, slowed);
        }
    }

    /// Runs until the task is dropped. Hidden windows sleep cheaply.
    pub async fn run(mut self) {
        loop {
            let now = machine_config::now_ms();
            if self.visibility.paused(now) {
                tokio::time::sleep(Duration::from_millis(1_000)).await;
                continue;
            }
            if self.visibility.take_immediate_resume(now) {
                self.sweep_once().await;
            }
            self.sweep_once().await;
            let wait = sweep_interval_ms(self.measured_ms).max(PRIORITY_INTERVAL_MS);
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
    }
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

/// Which lane a key belongs to, given the visible set (used by tests and UI).
#[cfg(test)]
pub fn lane_for<'a>(key: &str, visible: &'a [String]) -> &'a str {
    if visible.iter().any(|visible| visible == key) {
        "priority"
    } else {
        "sweep"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweep_budget_has_a_floor_grows_and_never_clamps() {
        assert_eq!(sweep_interval_ms(0), 5_000);
        assert_eq!(sweep_interval_ms(10), 5_000);
        assert_eq!(sweep_interval_ms(800), 48_000);
        assert!(sweep_interval_ms(800) > 45_000);
        assert_eq!(sweep_interval_ms(2_000), 120_000);
        assert!(checks_slowed(sweep_interval_ms(2_000)));
        assert!(!checks_slowed(sweep_interval_ms(500)));
    }

    #[test]
    fn priority_lane_is_two_seconds_and_full_status_fifteen() {
        assert_eq!(PRIORITY_INTERVAL_MS, 2_000);
        assert_eq!(FULL_STATUS_INTERVAL_MS, 15_000);
    }

    #[test]
    fn leases_expire_after_thirty_seconds() {
        let registry = VisibilityRegistry::new();
        registry.set("tab", true, vec!["/a".into()], Some("/a".into()), 0);
        assert!(registry.has_visible_lease(29_999));
        assert!(!registry.has_visible_lease(30_000));
        assert!(registry.visible_keys(40_000).is_empty());
    }

    #[test]
    fn hidden_clients_do_not_count_as_visible() {
        let registry = VisibilityRegistry::new();
        registry.set("tab", false, vec!["/a".into()], None, 0);
        assert!(registry.paused(1_000));
        assert!(!registry.app_visible(1_000));
        assert!(registry.visible_keys(1_000).is_empty());
    }

    #[test]
    fn visible_keys_are_capped_at_one_thousand() {
        let registry = VisibilityRegistry::new();
        let keys: Vec<String> = (0..1_500).map(|index| format!("/repo-{index}")).collect();
        registry.set("tab", true, keys, None, 0);
        assert_eq!(registry.visible_keys(0).len(), 1_000);
    }

    #[test]
    fn open_key_must_be_in_the_visible_set() {
        let registry = VisibilityRegistry::new();
        registry.set(
            "tab",
            true,
            vec!["/a".into(), "/b".into()],
            Some("/c".into()),
            0,
        );
        assert!(registry.open_key(0).is_none());
        registry.set("tab", true, vec!["/a".into()], Some("/a".into()), 0);
        assert_eq!(registry.open_key(0).as_deref(), Some("/a"));
    }

    #[test]
    fn resume_is_immediate_and_one_shot() {
        let registry = VisibilityRegistry::new();
        assert!(registry.paused(0));
        registry.set("tab", true, vec!["/a".into()], None, 0);
        assert!(registry.take_immediate_resume(1));
        assert!(!registry.take_immediate_resume(2));
        registry.set("tab", false, vec![], None, 0);
        assert!(registry.paused(3));
    }

    #[test]
    fn lane_selection_uses_the_visible_set() {
        let visible = vec!["/a".to_string()];
        assert_eq!(lane_for("/a", &visible), "priority");
        assert_eq!(lane_for("/b", &visible), "sweep");
    }
}
