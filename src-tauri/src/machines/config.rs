//! Machine configuration CRUD, validation, rename and removal report.
//!
//! All of this is pure in-memory work on [`AppConfig`]; the service owns the
//! single atomic save so a crash cannot leave half a rename behind.

use crate::models::{
    AffectedGroup, AppConfig, CachedRepository, Machine, MachineRemovalReport, MachineStateKind,
};

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

/// Case- and punctuation-insensitive comparison key (FR-002).
pub fn fold(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(|character| character.to_lowercase())
        .collect()
}

fn has_control_characters(value: &str) -> bool {
    value.chars().any(|character| character.is_control())
}

/// Validates name/target/command against the current machine list.
pub fn validate_machine(
    name: &str,
    target: &str,
    connect_command: Option<&str>,
    existing: &[Machine],
    except_id: Option<&str>,
) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > 64
        || trimmed.contains(':')
        || trimmed.starts_with('/')
        || has_control_characters(trimmed)
    {
        return Err("machine-name-invalid".to_string());
    }

    let target = target.trim();
    if target.is_empty()
        || target.chars().count() > 512
        || target.contains('\n')
        || target.contains('\r')
        || target.contains('\0')
        || target.starts_with('-')
    {
        return Err("machine-target-invalid".to_string());
    }

    if let Some(command) = connect_command.filter(|value| !value.trim().is_empty()) {
        crate::machines::connection::split_command(command)
            .map_err(|_| "machine-command-invalid".to_string())?;
    }

    let folded = fold(trimmed);
    let conflict = existing
        .iter()
        .any(|machine| Some(machine.id.as_str()) != except_id && fold(&machine.name) == folded);
    if conflict {
        return Err("machine-name-conflict".to_string());
    }

    Ok(())
}

/// Adds a validated machine record. The caller persists and probes.
pub fn add_machine_record(
    config: &mut AppConfig,
    name: &str,
    target: &str,
    connect_command: Option<String>,
) -> Result<Machine, String> {
    validate_machine(
        name,
        target,
        connect_command.as_deref(),
        &config.machines,
        None,
    )?;
    let now = now_ms();
    let machine = Machine {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.trim().to_string(),
        target: target.trim().to_string(),
        connect_command: connect_command.filter(|value| !value.trim().is_empty()),
        repositories: Vec::new(),
        last_state: MachineStateKind::OutOfDate,
        last_checked_at: None,
        last_ok_at: None,
        last_reason: None,
        created_at: now,
    };
    config.machines.push(machine.clone());
    Ok(machine)
}

/// Updates name/target/command, preserving id, cache and persisted state.
/// A rename rewrites the `<old>:` prefix in every group's member keys.
pub fn update_machine_record(
    config: &mut AppConfig,
    id: &str,
    name: &str,
    target: &str,
    connect_command: Option<String>,
) -> Result<Machine, String> {
    validate_machine(
        name,
        target,
        connect_command.as_deref(),
        &config.machines,
        Some(id),
    )?;

    let index = config
        .machines
        .iter()
        .position(|machine| machine.id == id)
        .ok_or_else(|| "machine-not-found".to_string())?;
    let old_name = config.machines[index].name.clone();
    let new_name = name.trim().to_string();

    {
        let machine = &mut config.machines[index];
        machine.name = new_name.clone();
        machine.target = target.trim().to_string();
        machine.connect_command = connect_command.filter(|value| !value.trim().is_empty());
    }

    if old_name != new_name {
        let old_prefix = format!("{old_name}:");
        let new_prefix = format!("{new_name}:");
        for group in &mut config.groups {
            for path in &mut group.repo_paths {
                if let Some(rest) = path.strip_prefix(&old_prefix) {
                    *path = format!("{new_prefix}{rest}");
                }
            }
        }
        // Cached repositories store the machine-side path; their key is derived,
        // so no cache rewrite is needed beyond the name change itself.
        let _: &Vec<CachedRepository> = &config.machines[index].repositories;
    }

    Ok(config.machines[index].clone())
}

/// Removes a machine, its scan paths and group memberships; reports the damage.
pub fn remove_machine_record(
    config: &mut AppConfig,
    id: &str,
) -> Result<MachineRemovalReport, String> {
    let index = config
        .machines
        .iter()
        .position(|machine| machine.id == id)
        .ok_or_else(|| "machine-not-found".to_string())?;
    let machine = config.machines.remove(index);
    let prefix = format!("{}:", machine.name);

    let removed_scan_paths = config
        .scan_paths
        .iter()
        .filter(|scan_path| scan_path.machine_id.as_deref() == Some(machine.id.as_str()))
        .count();
    config
        .scan_paths
        .retain(|scan_path| scan_path.machine_id.as_deref() != Some(machine.id.as_str()));

    let mut affected_groups = Vec::new();
    for group in &mut config.groups {
        let removed: Vec<String> = group
            .repo_paths
            .iter()
            .filter(|path| path.starts_with(&prefix))
            .cloned()
            .collect();
        if removed.is_empty() {
            continue;
        }
        group.repo_paths.retain(|path| !path.starts_with(&prefix));
        affected_groups.push(AffectedGroup {
            id: group.id.clone(),
            name: group.name.clone(),
            removed_repo_paths: removed,
        });
    }

    Ok(MachineRemovalReport {
        machine_name: machine.name,
        removed_repositories: machine.repositories.len(),
        removed_scan_paths,
        affected_groups,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{GroupSettings, RepoGroup, ScanPath};

    fn empty() -> AppConfig {
        AppConfig::default()
    }

    #[test]
    fn folded_names_collide_across_case_and_punctuation() {
        assert_eq!(fold("Build Box"), fold("build-box"));
        assert_eq!(fold("build-box"), fold("build_box"));
        assert_eq!(fold("Build Box"), fold("build_box"));
    }

    #[test]
    fn rejects_invalid_names_and_targets() {
        let config = empty();
        assert_eq!(
            validate_machine("", "host", None, &config.machines, None).unwrap_err(),
            "machine-name-invalid"
        );
        assert_eq!(
            validate_machine("a:b", "host", None, &config.machines, None).unwrap_err(),
            "machine-name-invalid"
        );
        assert_eq!(
            validate_machine("/abs", "host", None, &config.machines, None).unwrap_err(),
            "machine-name-invalid"
        );
        assert_eq!(
            validate_machine(&"x".repeat(65), "host", None, &config.machines, None).unwrap_err(),
            "machine-name-invalid"
        );
        assert_eq!(
            validate_machine("build", "", None, &config.machines, None).unwrap_err(),
            "machine-target-invalid"
        );
        assert_eq!(
            validate_machine("build", "-oProxy", None, &config.machines, None).unwrap_err(),
            "machine-target-invalid"
        );
        assert_eq!(
            validate_machine(
                "build",
                "host",
                Some("'unterminated"),
                &config.machines,
                None
            )
            .unwrap_err(),
            "machine-command-invalid"
        );
    }

    #[test]
    fn duplicate_names_are_rejected() {
        let mut config = empty();
        add_machine_record(&mut config, "Build Box", "host", None).unwrap();
        assert_eq!(
            add_machine_record(&mut config, "build-box", "host2", None).unwrap_err(),
            "machine-name-conflict"
        );
    }

    #[test]
    fn rename_rewrites_group_keys_and_keeps_state() {
        let mut config = empty();
        let machine = add_machine_record(&mut config, "old", "host", None).unwrap();
        config.groups.push(RepoGroup {
            id: "grp".into(),
            name: "Shops".into(),
            color: "#fff".into(),
            repo_paths: vec!["old:/srv/a".into(), "/srv/local".into()],
            settings: GroupSettings {
                sync_branching: true,
                auto_stash_on_switch: true,
                default_base_branch: "main".into(),
            },
        });
        config.machines[0].last_state = MachineStateKind::UpToDate;
        config.machines[0].last_ok_at = Some(42);

        let updated =
            update_machine_record(&mut config, &machine.id, "new", "host2", None).unwrap();
        assert_eq!(updated.name, "new");
        assert_eq!(updated.last_state, MachineStateKind::UpToDate);
        assert_eq!(updated.last_ok_at, Some(42));
        assert_eq!(
            config.groups[0].repo_paths,
            vec!["new:/srv/a".to_string(), "/srv/local".to_string()]
        );
    }

    #[test]
    fn removal_prunes_scan_paths_and_reports_groups() {
        let mut config = empty();
        let machine = add_machine_record(&mut config, "build", "host", None).unwrap();
        config.machines[0].repositories.push(CachedRepository {
            path: "/srv/a".into(),
            name: "a".into(),
            kind: Default::default(),
            discovered_at: 1,
        });
        config.scan_paths.push(ScanPath {
            id: "scan".into(),
            path: "/srv".into(),
            max_depth: 3,
            enabled: true,
            exclude_patterns: vec![],
            machine_id: Some(machine.id.clone()),
        });
        config.groups.push(RepoGroup {
            id: "grp".into(),
            name: "Shops".into(),
            color: "#fff".into(),
            repo_paths: vec!["build:/srv/a".into(), "/local".into()],
            settings: GroupSettings {
                sync_branching: true,
                auto_stash_on_switch: true,
                default_base_branch: "main".into(),
            },
        });

        let report = remove_machine_record(&mut config, &machine.id).unwrap();
        assert_eq!(report.machine_name, "build");
        assert_eq!(report.removed_repositories, 1);
        assert_eq!(report.removed_scan_paths, 1);
        assert_eq!(report.affected_groups.len(), 1);
        assert_eq!(
            report.affected_groups[0].removed_repo_paths,
            vec!["build:/srv/a".to_string()]
        );
        assert!(config.machines.is_empty());
        assert!(config.scan_paths.is_empty());
        assert_eq!(config.groups[0].repo_paths, vec!["/local".to_string()]);
    }

    #[test]
    fn unknown_ids_report_machine_not_found() {
        let mut config = empty();
        assert_eq!(
            update_machine_record(&mut config, "nope", "x", "host", None).unwrap_err(),
            "machine-not-found"
        );
        assert_eq!(
            remove_machine_record(&mut config, "nope").unwrap_err(),
            "machine-not-found"
        );
    }
}
