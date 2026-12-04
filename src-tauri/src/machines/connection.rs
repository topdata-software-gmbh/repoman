//! The SSH transport seam (research R1/R5).
//!
//! One multiplexed SSH master per machine, no remote daemon, nothing installed.
//! The custom connection command is parsed locally into argv; the target is one
//! argv element after `--`, so a shell never re-parses it.

use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::models::Machine;

/// Overall per-check timeout (FR-018).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
#[allow(dead_code)]
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
/// SSH options shared by every call (research R1).
pub const CONTROL_PERSIST_SECS: u64 = 600;
#[allow(dead_code)]
pub const PER_MACHINE_CONCURRENCY: usize = 4;

#[derive(Debug, Clone)]
pub struct TransportError {
    pub code: String,
    pub reason: crate::models::MachineReason,
    pub detail: String,
}

impl TransportError {
    fn new(reason: crate::models::MachineReason, code: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            reason,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

/// Runs one static script on a machine and returns raw stdout bytes.
#[async_trait]
pub trait Transport: Send + Sync {
    async fn exec(
        &self,
        machine: &Machine,
        script: &str,
        stdin: &[u8],
    ) -> Result<Vec<u8>, TransportError>;
}

/// Splits an argv-style command, honouring single and double quotes.
pub fn split_command(raw: &str) -> Result<Vec<String>, String> {
    let mut argv = Vec::new();
    let mut current = String::new();
    let mut chars = raw.chars().peekable();
    let mut quote: Option<char> = None;
    let mut saw_any = false;

    while let Some(character) = chars.next() {
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                } else if character == '\\' && open == '"' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else {
                    current.push(character);
                }
            }
            None => match character {
                '\'' | '"' => {
                    quote = Some(character);
                    saw_any = true;
                }
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                value if value.is_whitespace() => {
                    if !current.is_empty() {
                        argv.push(std::mem::take(&mut current));
                    }
                }
                value => {
                    current.push(value);
                    saw_any = true;
                }
            },
        }
    }

    if !current.is_empty() {
        argv.push(current);
    }
    if quote.is_some() || !saw_any || argv.is_empty() {
        return Err("machine-command-invalid".to_string());
    }
    Ok(argv)
}

/// Substitutes `{target}` / `{socket}` and guarantees the target appears once.
pub fn substitute_command(argv: &[String], target: &str, socket: &Path) -> Vec<String> {
    let socket = socket.to_string_lossy().to_string();
    let mut substituted: Vec<String> = argv
        .iter()
        .map(|part| {
            part.replace("{target}", target)
                .replace("{socket}", &socket)
        })
        .collect();
    if !argv.iter().any(|part| part.contains("{target}")) {
        substituted.push(target.to_string());
    }
    substituted
}

/// Location of the SSH control socket (research R1).
pub fn control_path_for(machine_id: &str, runtime_dir: Option<&str>) -> PathBuf {
    let name = socket_name(machine_id);
    if let Some(runtime) = runtime_dir.filter(|value| !value.is_empty()) {
        let candidate = PathBuf::from(runtime).join("repoman").join(&name);
        if candidate.as_os_str().len() <= 100 {
            return candidate;
        }
    }
    PathBuf::from(format!("/tmp/repoman-{}/{}", current_uid(), name))
}

fn socket_name(machine_id: &str) -> String {
    let hex: String = machine_id
        .chars()
        .filter(|character| character.is_ascii_hexdigit())
        .take(8)
        .collect();
    let hex = if hex.is_empty() {
        format!("{:08x}", simple_hash(machine_id))
    } else {
        format!("{hex:0<8}")
    };
    format!("ssh-{hex}")
}

fn simple_hash(value: &str) -> u32 {
    value.bytes().fold(0u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u32)
    })
}

fn current_uid() -> u32 {
    std::process::Command::new("id")
        .arg("-u")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// Passes a script to a fresh `sh` while leaving stdin free for request data.
///
/// `/bin/sh -c '<script>'` executes the script from an argument, so the inner
/// shell's stdin is still the request channel. Single quotes are escaped so any
/// script text (newlines, `$`, quotes) survives.
pub fn wrap_script(script: &str) -> String {
    format!("/bin/sh -c '{}'", script.replace('\'', "'\\''"))
}

/// Builds the full `ssh` argv (target as one element after `--`).
pub fn ssh_args(machine: &Machine, socket: &Path, script: &str) -> Result<Vec<String>, String> {
    let control = format!("ControlPath={}", socket.display());
    let mut args: Vec<String> = vec![
        "-T".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "ConnectTimeout=10".into(),
        "-o".into(),
        "ServerAliveInterval=15".into(),
        "-o".into(),
        "ServerAliveCountMax=3".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        "-o".into(),
        "ControlMaster=auto".into(),
        "-o".into(),
        format!("ControlPersist={CONTROL_PERSIST_SECS}"),
        "-o".into(),
        control,
    ];

    if let Some(command) = machine
        .connect_command
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let parsed = split_command(command)?;
        args = substitute_command(&parsed, &machine.target, socket);
    }

    if machine.connect_command.is_none() {
        args.push("--".into());
        args.push(machine.target.clone());
    }
    // The script travels as one command argument; the request body keeps stdin.
    args.push(wrap_script(script));
    Ok(args)
}

/// Maps ssh/git stderr to a stable machine reason (research R7).
pub fn classify_stderr(stderr: &str) -> crate::models::MachineReason {
    use crate::models::MachineReason;
    let lower = stderr.to_lowercase();
    if lower.contains("host key verification failed")
        || lower.contains("remote host identification has changed")
        || lower.contains("no matching host key")
    {
        MachineReason::HostKeyUnknown
    } else if lower.contains("permission denied")
        || lower.contains("authentication failed")
        || lower.contains("publickey")
    {
        MachineReason::AuthRequired
    } else if lower.contains("timed out") || lower.contains("connection timed out") {
        MachineReason::Timeout
    } else if lower.contains("command not found") && lower.contains("git") {
        MachineReason::GitMissing
    } else if lower.contains("no such file or directory") || lower.contains("not a git repository")
    {
        MachineReason::FolderUnreadable
    } else {
        MachineReason::Unreachable
    }
}

fn code_for_reason(reason: crate::models::MachineReason) -> &'static str {
    use crate::models::MachineReason;
    match reason {
        MachineReason::AuthRequired => "machine-auth-required",
        MachineReason::HostKeyUnknown => "machine-host-key-unknown",
        MachineReason::GitMissing => "machine-git-missing",
        MachineReason::FolderUnreadable => "machine-folder-unreadable",
        MachineReason::Timeout => "machine-timeout",
        _ => "machine-unreachable",
    }
}

/// Real transport: `ssh` against the saved target.
#[derive(Default)]
pub struct SshTransport;

impl SshTransport {
    fn prepare_socket(socket: &Path) -> Result<(), TransportError> {
        if let Some(parent) = socket.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                TransportError::new(
                    crate::models::MachineReason::Unreachable,
                    "machine-unreachable",
                    error.to_string(),
                )
            })?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
        Ok(())
    }
}

#[async_trait]
impl Transport for SshTransport {
    async fn exec(
        &self,
        machine: &Machine,
        script: &str,
        stdin: &[u8],
    ) -> Result<Vec<u8>, TransportError> {
        let socket = control_path_for(
            &machine.id,
            std::env::var("XDG_RUNTIME_DIR").ok().as_deref(),
        );
        Self::prepare_socket(&socket)?;
        let args = ssh_args(machine, &socket, script).map_err(|code| {
            TransportError::new(
                crate::models::MachineReason::Unreachable,
                &code,
                "connection command could not be parsed",
            )
        })?;
        let mut child = Command::new("ssh")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                TransportError::new(
                    crate::models::MachineReason::Unreachable,
                    "machine-unreachable",
                    format!("could not start ssh: {error}"),
                )
            })?;

        if let Some(mut handle) = child.stdin.take() {
            let _ = handle.write_all(stdin).await;
            let _ = handle.shutdown().await;
        }

        let output = match tokio::time::timeout(CHECK_TIMEOUT, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => {
                return Err(TransportError::new(
                    crate::models::MachineReason::Unreachable,
                    "machine-unreachable",
                    error.to_string(),
                ))
            }
            Err(_) => {
                return Err(TransportError::new(
                    crate::models::MachineReason::Timeout,
                    "machine-timeout",
                    "the check did not finish in time",
                ))
            }
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).to_string();
            let reason = classify_stderr(&stderr);
            return Err(TransportError::new(reason, code_for_reason(reason), stderr));
        }
        Ok(output.stdout)
    }
}

/// Best-effort close of the multiplexed master and its socket directory.
pub fn close_master(machine: &Machine) {
    let socket = control_path_for(
        &machine.id,
        std::env::var("XDG_RUNTIME_DIR").ok().as_deref(),
    );
    let _ = std::process::Command::new("ssh")
        .arg("-S")
        .arg(&socket)
        .arg("-O")
        .arg("exit")
        .arg(&machine.target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = std::fs::remove_file(&socket);
    if let Some(parent) = socket.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

/// Runs the same static script through the host `sh` (parity tests, R10).
#[cfg(test)]
pub struct LocalShTransport {
    pub cwd: PathBuf,
}

#[cfg(test)]
impl LocalShTransport {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self { cwd: cwd.into() }
    }
}

#[cfg(test)]
#[async_trait]
impl Transport for LocalShTransport {
    async fn exec(
        &self,
        _machine: &Machine,
        script: &str,
        stdin: &[u8],
    ) -> Result<Vec<u8>, TransportError> {
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(wrap_script(script))
            .current_dir(&self.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                TransportError::new(
                    crate::models::MachineReason::Unreachable,
                    "machine-unreachable",
                    error.to_string(),
                )
            })?;
        if let Some(mut handle) = child.stdin.take() {
            let _ = handle.write_all(stdin).await;
            let _ = handle.shutdown().await;
        }
        let output = tokio::time::timeout(CHECK_TIMEOUT, child.wait_with_output())
            .await
            .map_err(|_| {
                TransportError::new(
                    crate::models::MachineReason::Timeout,
                    "machine-timeout",
                    "local sh timed out",
                )
            })?
            .map_err(|error| {
                TransportError::new(
                    crate::models::MachineReason::Unreachable,
                    "machine-unreachable",
                    error.to_string(),
                )
            })?;
        if !output.status.success() {
            return Err(TransportError::new(
                crate::models::MachineReason::Unreachable,
                "machine-unreachable",
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
        Ok(output.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MachineReason;

    fn machine(id: &str, target: &str, command: Option<&str>) -> Machine {
        Machine {
            id: id.into(),
            name: "build-box".into(),
            target: target.into(),
            connect_command: command.map(str::to_string),
            repositories: vec![],
            last_state: Default::default(),
            last_checked_at: None,
            last_ok_at: None,
            last_reason: None,
            created_at: 0,
        }
    }

    #[test]
    fn splits_quoted_arguments() {
        assert_eq!(
            split_command("ssh -J 'bastion host' {target}").unwrap(),
            vec!["ssh", "-J", "bastion host", "{target}"]
        );
        assert_eq!(
            split_command("ssh -o \"ProxyCommand=nc %h %p\" {target}").unwrap(),
            vec!["ssh", "-o", "ProxyCommand=nc %h %p", "{target}"]
        );
        assert_eq!(split_command("   ").unwrap_err(), "machine-command-invalid");
        assert_eq!(
            split_command("'unterminated").unwrap_err(),
            "machine-command-invalid"
        );
    }

    #[test]
    fn substitutes_target_and_socket() {
        let argv = split_command("ssh -J jump {target} -o ControlPath={socket}").unwrap();
        let result = substitute_command(&argv, "deploy@example.com", Path::new("/tmp/sock"));
        assert!(result.contains(&"deploy@example.com".to_string()));
        assert!(result.contains(&"ControlPath=/tmp/sock".to_string()));
    }

    #[test]
    fn appends_the_target_when_the_command_omits_it() {
        let argv = split_command("ssh -J jump").unwrap();
        let result = substitute_command(&argv, "host", Path::new("/tmp/sock"));
        assert_eq!(result.last().map(String::as_str), Some("host"));
    }

    #[test]
    fn control_path_uses_the_runtime_dir_then_falls_back() {
        let path = control_path_for("12345678-abcd", Some("/run/user/1000"));
        assert_eq!(path, PathBuf::from("/run/user/1000/repoman/ssh-12345678"));

        let fallback = control_path_for("12345678-abcd", None);
        assert!(fallback.to_string_lossy().starts_with("/tmp/repoman-"));
        assert!(fallback.to_string_lossy().ends_with("ssh-12345678"));
    }

    #[test]
    fn ssh_args_keep_the_target_as_one_argument() {
        let args = ssh_args(
            &machine("id", "deploy@example.com:2222", None),
            Path::new("/tmp/s"),
            "echo ok",
        )
        .unwrap();
        let target_index = args.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(args[target_index + 1], "deploy@example.com:2222");
        assert!(args.iter().any(|arg| arg == "BatchMode=yes"));
        assert!(args.iter().any(|arg| arg == "StrictHostKeyChecking=yes"));
        assert!(args.iter().any(|arg| arg == "ControlPersist=600"));
    }

    #[test]
    fn custom_command_replaces_the_default_argv() {
        let args = ssh_args(
            &machine("id", "host", Some("ssh -J bastion {target}")),
            Path::new("/tmp/s"),
            "echo ok",
        )
        .unwrap();
        assert_eq!(args[0], "ssh");
        assert!(args.contains(&"bastion".to_string()));
        assert!(args.contains(&"host".to_string()));
        assert!(!args.contains(&"--".to_string()));
    }

    #[test]
    fn classifies_failures_from_stderr() {
        assert_eq!(
            classify_stderr("Host key verification failed."),
            MachineReason::HostKeyUnknown
        );
        assert_eq!(
            classify_stderr("Permission denied (publickey)."),
            MachineReason::AuthRequired
        );
        assert_eq!(
            classify_stderr("ssh: connect to host x port 22: Connection timed out"),
            MachineReason::Timeout
        );
        assert_eq!(
            classify_stderr("git: command not found"),
            MachineReason::GitMissing
        );
        assert_eq!(
            classify_stderr("fatal: not a git repository"),
            MachineReason::FolderUnreadable
        );
        assert_eq!(
            classify_stderr("ssh: connect to host x port 22: No route to host"),
            MachineReason::Unreachable
        );
    }
}
