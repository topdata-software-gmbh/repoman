//! Session-only machine runtime: live state, retry ladder, connection access.
//!
//! Persisted truth lives in `config.json`; this module mirrors it and adds
//! high-churn values (`nextRetryAt`, `checksSlowed`, tokens) that never touch
//! disk (specs/006, data-model E3/E10).

pub mod config;
pub mod connection;
pub mod discovery;
pub mod protocol;
pub mod scripts;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use crate::events::MachineStateEvent;
use crate::models::{AppConfig, Machine, MachineReason, MachineStateKind};

use connection::Transport;

/// Retry delays in milliseconds: 2 min → 5 min → 10 min (ADR 261129-1).
pub const RETRY_LADDER_MS: [u64; 3] = [2 * 60 * 1000, 5 * 60 * 1000, 10 * 60 * 1000];
/// Interval above which the UI says checks are slower (FR-016).
pub const SLOW_CHECK_THRESHOLD_MS: u64 = 45_000;

/// Persisted summary returned by [`MachineRegistry::persisted_state`].
pub type PersistedMachineState = (
    MachineStateKind,
    Option<MachineReason>,
    Option<u64>,
    Option<u64>,
);

pub fn retry_delay_ms(attempt: usize) -> u64 {
    RETRY_LADDER_MS[attempt.min(RETRY_LADDER_MS.len() - 1)]
}

/// Pure transition rule (data-model E3) used by the service and tests.
pub fn next_state(
    success: bool,
    failure_reason: Option<MachineReason>,
) -> (MachineStateKind, Option<MachineReason>) {
    if success {
        return (MachineStateKind::UpToDate, None);
    }
    match failure_reason {
        Some(reason @ (MachineReason::AuthRequired | MachineReason::HostKeyUnknown)) => {
            (MachineStateKind::NeedsLogin, Some(reason))
        }
        Some(reason) => (MachineStateKind::OutOfDate, Some(reason)),
        None => (
            MachineStateKind::OutOfDate,
            Some(MachineReason::Unreachable),
        ),
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeState {
    pub state: MachineStateKind,
    pub reason: Option<MachineReason>,
    pub last_checked_at: Option<u64>,
    pub last_ok_at: Option<u64>,
    pub next_retry_at: Option<u64>,
    pub checks_slowed: bool,
    pub retry_attempt: usize,
}

impl RuntimeState {
    fn from_machine(machine: &Machine) -> Self {
        Self {
            state: machine.last_state,
            reason: machine.last_reason,
            last_checked_at: machine.last_checked_at,
            last_ok_at: machine.last_ok_at,
            next_retry_at: None,
            checks_slowed: false,
            retry_attempt: 0,
        }
    }
}

pub struct MachineRuntime {
    pub id: String,
    pub name: String,
    pub target: String,
    pub connect_command: Option<String>,
    pub state: Mutex<RuntimeState>,
}

impl MachineRuntime {
    pub fn to_machine(&self) -> Machine {
        Machine {
            id: self.id.clone(),
            name: self.name.clone(),
            target: self.target.clone(),
            connect_command: self.connect_command.clone(),
            repositories: Vec::new(),
            last_state: self.state.lock().map(|s| s.state).unwrap_or_default(),
            last_checked_at: self.state.lock().ok().and_then(|s| s.last_checked_at),
            last_ok_at: self.state.lock().ok().and_then(|s| s.last_ok_at),
            last_reason: self.state.lock().ok().and_then(|s| s.reason),
            created_at: 0,
        }
    }

    fn current(&self) -> RuntimeState {
        self.state
            .lock()
            .map(|state| state.clone())
            .unwrap_or(RuntimeState {
                state: MachineStateKind::OutOfDate,
                reason: None,
                last_checked_at: None,
                last_ok_at: None,
                next_retry_at: None,
                checks_slowed: false,
                retry_attempt: 0,
            })
    }

    fn event(&self, now: u64) -> MachineStateEvent {
        let state = self.current();
        let _ = now;
        MachineStateEvent {
            machine_id: self.id.clone(),
            name: self.name.clone(),
            state: state.state,
            reason: state.reason,
            last_checked_at: state.last_checked_at,
            last_ok_at: state.last_ok_at,
            next_retry_at: state.next_retry_at,
            checks_slowed: state.checks_slowed,
        }
    }
}

/// Live view of every configured machine plus the shared transport.
pub struct MachineRegistry {
    machines: RwLock<HashMap<String, Arc<MachineRuntime>>>,
    transport: Arc<dyn Transport>,
}

#[allow(dead_code)]
impl MachineRegistry {
    pub fn new(transport: Arc<dyn Transport>) -> Self {
        Self {
            machines: RwLock::new(HashMap::new()),
            transport,
        }
    }

    pub fn transport(&self) -> Arc<dyn Transport> {
        Arc::clone(&self.transport)
    }

    /// Mirrors the persisted machine list, keeping live state for known ids.
    pub fn sync_from_config(&self, config: &AppConfig) {
        let Ok(mut machines) = self.machines.write() else {
            return;
        };
        machines.retain(|id, _| config.machines.iter().any(|machine| &machine.id == id));
        for machine in &config.machines {
            let unchanged = machines.get(&machine.id).is_some_and(|runtime| {
                runtime.name == machine.name
                    && runtime.target == machine.target
                    && runtime.connect_command == machine.connect_command
            });
            if unchanged {
                continue;
            }
            let state = machines
                .get(&machine.id)
                .map(|runtime| runtime.current())
                .unwrap_or_else(|| RuntimeState::from_machine(machine));
            machines.insert(
                machine.id.clone(),
                Arc::new(MachineRuntime {
                    id: machine.id.clone(),
                    name: machine.name.clone(),
                    target: machine.target.clone(),
                    connect_command: machine.connect_command.clone(),
                    state: Mutex::new(state),
                }),
            );
        }
    }

    pub fn machine_by_id(&self, id: &str) -> Option<Machine> {
        self.machines
            .read()
            .ok()
            .and_then(|machines| machines.get(id).map(|runtime| runtime.to_machine()))
    }

    pub fn machine_by_name(&self, name: &str) -> Option<Machine> {
        let folded = config::fold(name);
        self.machines.read().ok().and_then(|machines| {
            machines
                .values()
                .find(|runtime| config::fold(&runtime.name) == folded)
                .map(|runtime| runtime.to_machine())
        })
    }

    pub fn runtime_by_name(&self, name: &str) -> Option<Arc<MachineRuntime>> {
        let folded = config::fold(name);
        self.machines.read().ok().and_then(|machines| {
            machines
                .values()
                .find(|runtime| config::fold(&runtime.name) == folded)
                .cloned()
        })
    }

    pub fn runtime_by_id(&self, id: &str) -> Option<Arc<MachineRuntime>> {
        self.machines
            .read()
            .ok()
            .and_then(|machines| machines.get(id).cloned())
    }

    pub fn all_runtimes(&self) -> Vec<Arc<MachineRuntime>> {
        self.machines
            .read()
            .map(|machines| machines.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn state_events(&self) -> Vec<MachineStateEvent> {
        let now = config::now_ms();
        let mut events: Vec<MachineStateEvent> = self
            .all_runtimes()
            .iter()
            .map(|runtime| runtime.event(now))
            .collect();
        events.sort_by(|a, b| a.name.cmp(&b.name));
        events
    }

    /// Records a completed check and returns the new live event.
    pub fn record_result(
        &self,
        id: &str,
        success: bool,
        reason: Option<MachineReason>,
        now: u64,
    ) -> Option<MachineStateEvent> {
        let runtime = self.runtime_by_id(id)?;
        let (state, reason) = next_state(success, reason);
        let mut current = runtime.state.lock().ok()?;
        current.last_checked_at = Some(now);
        current.state = state;
        current.reason = reason;
        if success {
            current.last_ok_at = Some(now);
            current.retry_attempt = 0;
            current.next_retry_at = None;
        } else {
            current.retry_attempt = current.retry_attempt.saturating_add(1);
            current.next_retry_at = Some(now + retry_delay_ms(current.retry_attempt - 1));
        }
        drop(current);
        Some(runtime.event(now))
    }

    /// A machine-level failure keeps `lastOkAt`; only the badge state moves.
    pub fn record_failure(&self, id: &str, reason: MachineReason) -> Option<MachineStateEvent> {
        self.record_result(id, false, Some(reason), config::now_ms())
    }

    pub fn record_success(&self, id: &str) -> Option<MachineStateEvent> {
        self.record_result(id, true, None, config::now_ms())
    }

    pub fn set_checks_slowed(&self, id: &str, slowed: bool) {
        if let Some(runtime) = self.runtime_by_id(id) {
            if let Ok(mut state) = runtime.state.lock() {
                state.checks_slowed = slowed;
            }
        }
    }

    pub fn state_event_for(&self, id: &str) -> Option<MachineStateEvent> {
        self.runtime_by_id(id)
            .map(|runtime| runtime.event(config::now_ms()))
    }

    /// Values the service persists on a transition.
    pub fn persisted_state(&self, id: &str) -> Option<PersistedMachineState> {
        let runtime = self.runtime_by_id(id)?;
        let state = runtime.current();
        Some((
            state.state,
            state.reason,
            state.last_checked_at,
            state.last_ok_at,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CachedRepository, Machine};

    fn machine(id: &str, name: &str) -> Machine {
        Machine {
            id: id.into(),
            name: name.into(),
            target: "host".into(),
            connect_command: None,
            repositories: vec![CachedRepository {
                path: "/srv/a".into(),
                name: "a".into(),
                kind: Default::default(),
                discovered_at: 1,
            }],
            last_state: MachineStateKind::OutOfDate,
            last_checked_at: None,
            last_ok_at: None,
            last_reason: None,
            created_at: 0,
        }
    }

    #[test]
    fn retry_ladder_is_two_five_ten_minutes_and_repeats() {
        assert_eq!(retry_delay_ms(0), 120_000);
        assert_eq!(retry_delay_ms(1), 300_000);
        assert_eq!(retry_delay_ms(2), 600_000);
        assert_eq!(retry_delay_ms(9), 600_000);
    }

    #[test]
    fn state_transitions_cover_login_and_recovery() {
        assert_eq!(next_state(true, None), (MachineStateKind::UpToDate, None));
        assert_eq!(
            next_state(false, Some(MachineReason::Unreachable)),
            (
                MachineStateKind::OutOfDate,
                Some(MachineReason::Unreachable)
            )
        );
        assert_eq!(
            next_state(false, Some(MachineReason::AuthRequired)),
            (
                MachineStateKind::NeedsLogin,
                Some(MachineReason::AuthRequired)
            )
        );
        assert_eq!(
            next_state(false, Some(MachineReason::HostKeyUnknown)),
            (
                MachineStateKind::NeedsLogin,
                Some(MachineReason::HostKeyUnknown)
            )
        );
        assert_eq!(
            next_state(true, Some(MachineReason::AuthRequired)),
            (MachineStateKind::UpToDate, None)
        );
    }

    #[test]
    fn registry_tracks_retries_resets_and_keeps_last_ok() {
        let registry = MachineRegistry::new(Arc::new(connection::LocalShTransport::new("/")));
        let mut config = AppConfig::default();
        config.machines.push(machine("m1", "build"));
        registry.sync_from_config(&config);

        let first = registry
            .record_result("m1", false, Some(MachineReason::Timeout), 1_000)
            .unwrap();
        assert_eq!(first.state, MachineStateKind::OutOfDate);
        assert_eq!(first.next_retry_at, Some(1_000 + 120_000));

        // A second failure moves to the 5-minute rung.
        let second = registry
            .record_result("m1", false, Some(MachineReason::Unreachable), 2_000)
            .unwrap();
        assert_eq!(second.next_retry_at, Some(2_000 + 300_000));

        let ok = registry.record_success("m1").unwrap();
        assert_eq!(ok.state, MachineStateKind::UpToDate);
        assert!(ok.last_ok_at.is_some());
        assert!(ok.next_retry_at.is_none());

        // A later failure keeps lastOkAt.
        let last_ok = ok.last_ok_at;
        let failed = registry
            .record_failure("m1", MachineReason::Unreachable)
            .unwrap();
        assert_eq!(failed.last_ok_at, last_ok);
        assert_eq!(failed.state, MachineStateKind::OutOfDate);
    }

    #[test]
    fn sync_keeps_live_state_and_drops_removed_machines() {
        let registry = MachineRegistry::new(Arc::new(connection::LocalShTransport::new("/")));
        let mut config = AppConfig::default();
        config.machines.push(machine("m1", "build"));
        registry.sync_from_config(&config);
        registry.record_success("m1");
        registry.set_checks_slowed("m1", true);

        registry.sync_from_config(&config);
        let event = registry.state_event_for("m1").unwrap();
        assert_eq!(event.state, MachineStateKind::UpToDate);
        assert!(event.checks_slowed);

        config.machines.clear();
        registry.sync_from_config(&config);
        assert!(registry.state_event_for("m1").is_none());
    }

    #[test]
    fn resolves_by_folded_name() {
        let registry = MachineRegistry::new(Arc::new(connection::LocalShTransport::new("/")));
        let mut config = AppConfig::default();
        config.machines.push(machine("m1", "Build Box"));
        registry.sync_from_config(&config);
        assert!(registry.runtime_by_name("build-box").is_some());
        assert!(registry.runtime_by_name("build_box").is_some());
        assert!(registry.runtime_by_name("other").is_none());
    }
}
