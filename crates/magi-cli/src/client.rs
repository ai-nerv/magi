//! Pure-client session lifecycle helpers: spawn detached hosts, resolve live sessions,
//! list them, and stop them. Every session is a standalone host process; the TUI is one client.

use anyhow::{Context, Result, bail};
use magi_gateway::sessions::{self, SessionInfo};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(30);

pub struct SpawnOptions<'a> {
    pub socket: Option<&'a Path>,
    pub resume: bool,
    pub resume_run: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub role: Option<&'a str>,
    pub role_description: Option<&'a str>,
    pub on_unattended: Option<&'a str>,
    pub logs: Option<&'a Path>,
    pub verbose: bool,
}

/// Spawn a detached session host process and wait until its `.host` socket answers `Inspect`.
pub async fn spawn_session(
    cwd: &Path,
    project: &str,
    opts: SpawnOptions<'_>,
) -> Result<(PathBuf, SessionInfo)> {
    let key = crate::session::key();
    let socket = opts
        .socket
        .map(Path::to_path_buf)
        .unwrap_or_else(|| crate::session::socket_for(project, &key));
    let logs_dir = magi_ipc::private_dir(&magi_ipc::runtime_dir("magi")?.join("sessions"))?;
    let log_path = logs_dir.join(format!("{key}.log"));
    let log_file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&log_path)
        .with_context(|| format!("creating session startup log {}", log_path.display()))?;

    let bin = std::env::current_exe().context("locating current magi binary")?;
    let mut cmd = tokio::process::Command::new(&bin);
    cmd.current_dir(cwd)
        .arg("--headless")
        .arg("--detached")
        .arg("--socket")
        .arg(&socket)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file));

    if opts.resume {
        cmd.arg("--resume");
    }
    if let Some(run) = opts.resume_run {
        cmd.arg("--resume-run").arg(run);
    }
    if let Some(profile) = opts.profile {
        cmd.arg("--profile").arg(profile);
    }
    if let Some(role) = opts.role {
        cmd.arg("--role").arg(role);
    }
    if let Some(desc) = opts.role_description {
        cmd.arg("--role-description").arg(desc);
    }
    if let Some(policy) = opts.on_unattended {
        cmd.arg("--on-unattended").arg(policy);
    }
    if let Some(logs) = opts.logs {
        if logs.as_os_str().is_empty() {
            cmd.arg("--logs");
        } else {
            cmd.arg("--logs").arg(logs);
        }
    }
    if opts.verbose {
        cmd.arg("--verbose");
    }

    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawning session host {}", bin.display()))?;

    let deadline = Instant::now() + STARTUP_TIMEOUT;
    loop {
        if let Some(info) = sessions::probe(&socket).await {
            if std::fs::metadata(&log_path).is_ok_and(|m| m.len() == 0) {
                let _ = std::fs::remove_file(&log_path);
            }
            return Ok((socket, info));
        }
        if let Ok(Some(status)) = child.try_wait() {
            let err = std::fs::read_to_string(&log_path).unwrap_or_default();
            let _ = std::fs::remove_file(&log_path);
            let trimmed = err.trim();
            if !trimmed.is_empty() {
                eprintln!("{trimmed}");
                return Err(crate::ReportedFailure.into());
            }
            bail!("session host exited early ({status})");
        }
        if Instant::now() >= deadline {
            let _ = child.kill().await;
            let err = std::fs::read_to_string(&log_path).unwrap_or_default();
            let _ = std::fs::remove_file(&log_path);
            let trimmed = err.trim();
            if !trimmed.is_empty() {
                eprintln!("{trimmed}");
            }
            bail!(
                "timed out waiting for session host to bind {}",
                socket.display()
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Resolve an existing live session by id/path, or pick the sole live session when `target` is `None`.
pub async fn resolve_target(
    target: Option<&str>,
    explicit_socket: Option<&Path>,
    cwd: &Path,
) -> Result<(PathBuf, Option<SessionInfo>)> {
    if let Some(path) = explicit_socket
        && path.exists()
    {
        let info = sessions::probe(path).await;
        return Ok((path.to_path_buf(), info));
    }

    let root = magi_ipc::runtime_base("magi");
    if let Some(id) = target {
        let candidate = Path::new(id);
        if candidate.exists() {
            let info = sessions::probe(candidate).await;
            return Ok((candidate.to_path_buf(), info));
        }
        if let Some(info) = sessions::resolve(&root, id).await {
            let path = PathBuf::from(&info.socket);
            return Ok((path, Some(info)));
        }
        let all = sessions::discover(&root).await;
        let matches: Vec<SessionInfo> = all
            .into_iter()
            .filter(|s| {
                s.id.starts_with(id)
                    || s.session_id.starts_with(id)
                    || s.named
                        .as_deref()
                        .and_then(|n| n.rsplit('/').next())
                        .is_some_and(|short| short.starts_with(id))
            })
            .collect();
        return match matches.as_slice() {
            [only] => Ok((PathBuf::from(&only.socket), Some(only.clone()))),
            [] => {
                bail!("no live session matching {id:?}; run `magi sessions` to list live sessions")
            }
            many => {
                let ids: Vec<&str> = many.iter().map(|s| s.id.as_str()).collect();
                bail!("ambiguous session {id:?}; matches: {}", ids.join(", "));
            }
        };
    }

    let all = sessions::discover(&root).await;
    if all.is_empty() {
        bail!("no live sessions running");
    }
    let cwd_str = cwd.display().to_string();
    let here: Vec<SessionInfo> = all.iter().filter(|s| s.cwd == cwd_str).cloned().collect();
    let pool = if !here.is_empty() { here } else { all };
    if let [only] = pool.as_slice() {
        return Ok((PathBuf::from(&only.socket), Some(only.clone())));
    }
    let mut lines = vec!["multiple live sessions; pass an id (`magi attach <id>`):".to_owned()];
    for s in pool {
        lines.push(format!(
            "  {}  [{}]  {}  ({})",
            s.id,
            status_label(&s.status),
            s.named.as_deref().unwrap_or(&s.project),
            s.cwd
        ));
    }
    bail!("{}", lines.join("\n"));
}

/// Print all live sessions on this machine as a parent -> subagent tree.
pub async fn list_sessions(how: crate::verbs::As) -> Result<()> {
    let root = magi_ipc::runtime_base("magi");
    let list = sessions::discover(&root).await;
    if how.framed() {
        let value = serde_json::to_value(&list)?;
        crate::verbs::say(&magi_ipc::family::Reply::of(value), how);
        return Ok(());
    }
    if list.is_empty() {
        println!("no live sessions");
        return Ok(());
    }
    let short_id = |s: &SessionInfo| -> String {
        s.named
            .as_deref()
            .and_then(|n| n.rsplit('/').next())
            .unwrap_or(&s.id)
            .to_owned()
    };
    let known: std::collections::HashSet<String> = list.iter().map(short_id).collect();
    let mut by_parent: std::collections::BTreeMap<Option<String>, Vec<&SessionInfo>> =
        std::collections::BTreeMap::new();
    for s in &list {
        let key = s.parent.clone().filter(|p| known.contains(p));
        by_parent.entry(key).or_default().push(s);
    }
    fn print_tree(
        parent: Option<&str>,
        depth: usize,
        by_parent: &std::collections::BTreeMap<Option<String>, Vec<&SessionInfo>>,
        short_id: &impl Fn(&SessionInfo) -> String,
    ) {
        let Some(nodes) = by_parent.get(&parent.map(ToOwned::to_owned)) else {
            return;
        };
        for s in nodes {
            let indent = if depth == 0 {
                String::new()
            } else {
                format!("{}└─ ", "  ".repeat(depth - 1))
            };
            let model = s.model.as_ref().map_or("-", |m| m.name.as_str());
            let label = s.named.as_deref().unwrap_or(&s.project);
            let profile = s
                .profile
                .as_deref()
                .map(|p| format!(" [{p}]"))
                .unwrap_or_default();
            println!(
                "{indent}{}  {:8}  ui={}  {}{profile}  {}  {}",
                s.id,
                status_label(&s.status),
                s.approvers,
                label,
                model,
                s.cwd
            );
            print_tree(Some(&short_id(s)), depth + 1, by_parent, short_id);
        }
    }
    print_tree(None, 0, &by_parent, &short_id);
    Ok(())
}

/// Stop a live session by id or socket path.
pub async fn stop_session(target: &str) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let (socket, info) = resolve_target(Some(target), None, &cwd).await?;
    sessions::stop(&socket)
        .await
        .map_err(|why| anyhow::anyhow!("{why}"))?;
    let label = info.as_ref().map_or(target, |s| s.id.as_str());
    println!("stopped {label}");
    Ok(())
}

/// Attach the TUI to an existing live session without starting a local host.
pub async fn attach_tui(
    cwd: &Path,
    target: Option<&str>,
    explicit_socket: Option<&Path>,
    view_only: bool,
    prompt: Option<String>,
    profile: Option<String>,
) -> Result<()> {
    let loaded = crate::config::for_session()?;
    let project = crate::session::project(loaded.as_ref().and_then(|l| l.config.string("project")));
    let (socket, info) = resolve_target(target, explicit_socket, cwd).await?;
    let id = info
        .as_ref()
        .map(|s| s.id.clone())
        .unwrap_or_else(|| sessions::socket_id(&socket));
    let exit = crate::driver::run(
        &socket,
        prompt,
        loaded,
        &project,
        crate::driver::Launch {
            info,
            view_only,
            profile,
        },
    )
    .await?;
    if exit == crate::driver::Exit::Detached {
        eprintln!("detached from {id} (reattach: magi attach {id})");
    }
    Ok(())
}

/// Spawn a detached session host and immediately attach the TUI as a pure client.
pub async fn launch_tui(
    cwd: &Path,
    opts: SpawnOptions<'_>,
    view_only: bool,
    prompt: Option<String>,
    profile: Option<String>,
) -> Result<()> {
    let loaded = crate::config::for_session()?;
    let project = crate::session::project(loaded.as_ref().and_then(|l| l.config.string("project")));
    let (socket, info) = spawn_session(cwd, &project, opts).await?;
    let id = info.id.clone();
    let exit = crate::driver::run(
        &socket,
        prompt,
        loaded,
        &project,
        crate::driver::Launch {
            info: Some(info),
            view_only,
            profile,
        },
    )
    .await?;
    if exit == crate::driver::Exit::Detached {
        eprintln!("detached from {id} (reattach: magi attach {id})");
    }
    Ok(())
}

/// Start the multi-transport `magi serve` gateway with CLI overrides.
pub async fn run_serve(
    bind: Option<std::net::SocketAddr>,
    no_http: bool,
    unix: Option<PathBuf>,
    no_unix: bool,
    token_file: Option<PathBuf>,
    allow_origin: Vec<String>,
) -> Result<()> {
    let bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("magi"));
    let mut cfg = magi_gateway::Config::defaults(bin);
    if no_http {
        cfg.bind = None;
    } else if let Some(addr) = bind {
        cfg.bind = Some(addr);
    }
    if no_unix {
        cfg.unix = None;
    } else if let Some(path) = unix {
        cfg.unix = Some(path);
    }
    if let Some(path) = token_file {
        cfg.token_file = path;
    }
    cfg.allow_origins = allow_origin;
    magi_gateway::serve(cfg).await?;
    Ok(())
}

fn status_label(status: &magi_proto::AgentStatus) -> &'static str {
    match status {
        magi_proto::AgentStatus::Idle => "idle",
        magi_proto::AgentStatus::Working { .. } => "working",
        magi_proto::AgentStatus::Retrying { .. } => "retrying",
    }
}
