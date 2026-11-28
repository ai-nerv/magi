//! Discovery, inspection, lifecycle management, and CBOR bridging for live `magi-host` sockets.

use magi_ipc::{FrameReader, FrameWriter, PeerCred};
use magi_proto::{Cursor, HarnessEvent, UiCommand};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const SPAWN_TIMEOUT: Duration = Duration::from_secs(15);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// Public session descriptor returned by `GET /v1/sessions` and Unix NDJSON `list_sessions`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: String,
    pub socket: String,
    pub session_id: String,
    pub cwd: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub named: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(default)]
    pub children_active: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<magi_proto::ModelInfo>,
    pub thinking: String,
    pub status: magi_proto::AgentStatus,
    pub approvals: usize,
    pub questions: usize,
    pub approvers: usize,
    pub unattended: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub profiles: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plugin_status: Option<String>,
    pub commands: Vec<(String, String)>,
    #[serde(default)]
    pub peers: Vec<serde_json::Value>,
    #[serde(default)]
    pub siblings: [bool; 2],
    pub cost_micros: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SpawnRequest {
    pub cwd: String,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub resume: bool,
    #[serde(default)]
    pub resume_run: Option<String>,
    #[serde(default)]
    pub on_unattended: Option<String>,
}

/// Raw JSON returned by `UiCommand::Inspect`.
#[derive(Debug, Deserialize)]
struct InspectedWire {
    #[serde(default)]
    session_id: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    project: String,
    #[serde(default)]
    named: Option<String>,
    #[serde(default)]
    parent: Option<String>,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    run: Option<String>,
    #[serde(default)]
    children_active: usize,
    #[serde(default)]
    model: Option<magi_proto::ModelInfo>,
    #[serde(default)]
    thinking: String,
    status: magi_proto::AgentStatus,
    #[serde(default)]
    approvals: usize,
    #[serde(default)]
    questions: usize,
    #[serde(default)]
    approvers: usize,
    #[serde(default)]
    unattended: String,
    #[serde(default)]
    profile: Option<String>,
    #[serde(default)]
    profiles: Vec<(String, String)>,
    #[serde(default)]
    plugin_status: Option<String>,
    #[serde(default)]
    commands: Vec<(String, String)>,
    #[serde(default)]
    peers: Vec<serde_json::Value>,
    #[serde(default)]
    siblings: [bool; 2],
    #[serde(default)]
    cost_micros: u64,
}

/// Scan `$XDG_RUNTIME_DIR/magi/*/*.host` and probe every live session belonging to this user.
pub async fn discover(runtime_root: &Path) -> Vec<SessionInfo> {
    let sockets = collect_host_sockets(runtime_root);
    let mut set = tokio::task::JoinSet::new();
    for path in sockets {
        set.spawn(async move { probe(&path).await });
    }
    let mut found = BTreeMap::new();
    while let Some(Ok(Some(info))) = set.join_next().await {
        found.insert(info.id.clone(), info);
    }
    found.into_values().collect()
}

/// Find a live session's info by its gateway `id`, socket stem, `session_id`, `named` agent id, or path.
pub async fn resolve(runtime_root: &Path, id: &str) -> Option<SessionInfo> {
    let path = Path::new(id);
    if path.is_absolute() && path.exists() {
        return probe(path).await;
    }
    let all = discover(runtime_root).await;
    all.into_iter().find(|s| {
        s.id == id
            || s.socket == id
            || Path::new(&s.socket)
                .file_stem()
                .and_then(|stem| stem.to_str())
                == Some(id)
            || s.session_id == id
            || s.named.as_deref() == Some(id)
            || s.named.as_deref().and_then(|n| n.rsplit('/').next()) == Some(id)
    })
}

/// Probe one `.host` Unix socket with `UiCommand::Inspect`.
pub async fn probe(socket: &Path) -> Option<SessionInfo> {
    let wire = tokio::time::timeout(PROBE_TIMEOUT, async {
        let stream = magi_ipc::connect(socket).await.ok()?;
        let (read, write) = stream.into_split();
        FrameWriter::new(write)
            .write(&UiCommand::Inspect)
            .await
            .ok()?;
        FrameReader::new(read).read::<InspectedWire>().await.ok()
    })
    .await
    .ok()
    .flatten()?;

    let id = socket_id(socket);
    Some(SessionInfo {
        id,
        socket: socket.display().to_string(),
        session_id: wire.session_id,
        cwd: wire.cwd,
        project: wire.project,
        named: wire.named,
        parent: wire.parent,
        role: wire.role,
        run: wire.run,
        children_active: wire.children_active,
        model: wire.model,
        thinking: wire.thinking,
        status: wire.status,
        approvals: wire.approvals,
        questions: wire.questions,
        approvers: wire.approvers,
        unattended: if wire.unattended.is_empty() {
            "deny".to_owned()
        } else {
            wire.unattended
        },
        profile: wire.profile,
        profiles: wire.profiles,
        plugin_status: wire.plugin_status,
        commands: wire.commands,
        peers: wire.peers,
        siblings: wire.siblings,
        cost_micros: wire.cost_micros,
    })
}

/// Spawn a new standalone `magi --headless` session in `req.cwd` and wait until its socket is ready.
pub async fn spawn(
    magi_bin: &Path,
    runtime_root: &Path,
    req: &SpawnRequest,
) -> Result<SessionInfo, String> {
    let cwd = PathBuf::from(req.cwd.trim());
    if !cwd.is_absolute() || !cwd.is_dir() {
        return Err(format!("invalid cwd: {:?}", req.cwd));
    }
    let project = cwd
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "magi".to_owned());
    let safe_project: String = project
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let hex = magi_ipc::random_hex(6).map_err(|e| format!("random id: {e}"))?;
    let socket = runtime_root
        .join(if safe_project.is_empty() {
            "-".to_owned()
        } else {
            safe_project
        })
        .join(format!("gw{hex}.host"));

    let mut cmd = tokio::process::Command::new(magi_bin);
    cmd.current_dir(&cwd)
        .arg("--headless")
        .arg("--detached")
        .arg("--socket")
        .arg(&socket)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(policy) = req
        .on_unattended
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        cmd.arg("--on-unattended").arg(policy.trim());
    }
    if let Some(profile) = req.profile.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.arg("--profile").arg(profile.trim());
    }
    if let Some(role) = req.role.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.arg("--role").arg(role.trim());
    }
    if req.resume {
        cmd.arg("--resume");
    }
    if let Some(run) = req.resume_run.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.arg("--resume-run").arg(run.trim());
    }
    if let Some(prompt) = req.prompt.as_deref().filter(|s| !s.trim().is_empty()) {
        cmd.arg(prompt);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn {}: {e}", magi_bin.display()))?;

    let deadline = Instant::now() + SPAWN_TIMEOUT;
    loop {
        if let Some(info) = probe(&socket).await {
            return Ok(info);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("headless session exited early ({status})"));
        }
        if Instant::now() >= deadline {
            let _ = child.kill().await;
            return Err("timed out waiting for headless session to bind".to_owned());
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

/// Gracefully stop a live session owned by the current user via `SO_PEERCRED` + `SIGTERM`.
pub async fn stop(socket: &Path) -> Result<(), String> {
    let stream = magi_ipc::connect(socket)
        .await
        .map_err(|e| format!("connect: {e}"))?;
    let cred = PeerCred::of(&stream).map_err(|e| format!("peercred: {e}"))?;
    if !cred.is_same_user() {
        return Err("refusing to stop another user's session".to_owned());
    }
    let Some(pid) = cred.pid.and_then(rustix::process::Pid::from_raw) else {
        return Err("invalid session pid".to_owned());
    };
    drop(stream);
    rustix::process::kill_process(pid, rustix::process::Signal::Term)
        .map_err(|e| format!("signal failed: {e}"))
}

/// Send one `UiCommand` to a session using its local `.key` and return the immediate response event
/// (if one arrives within a short window, e.g. `MemoryAnswered` or `Refused`).
pub async fn send_one(
    socket: &Path,
    command: UiCommand,
    expect_reply: bool,
) -> Result<Option<HarnessEvent>, String> {
    let key = magi_ipc::read_key(socket)
        .ok_or_else(|| "missing local controller key for session".to_owned())?;
    tokio::time::timeout(COMMAND_TIMEOUT, async {
        let stream = magi_ipc::connect(socket)
            .await
            .map_err(|e| format!("connect: {e}"))?;
        let (read_half, write_half) = stream.into_split();
        let mut reader = FrameReader::new(read_half);
        let mut writer = FrameWriter::new(write_half);
        writer
            .write(&UiCommand::Attach {
                session: None,
                from_cursor: Cursor(u64::MAX),
                draws: false,
                key: Some(key),
            })
            .await
            .map_err(|e| format!("attach: {e}"))?;
        // Drain initial snapshot/profile/status/pending events until we see SessionSnapshot.
        loop {
            let ev = reader
                .read::<HarnessEvent>()
                .await
                .map_err(|e| format!("snapshot: {e}"))?;
            if matches!(ev, HarnessEvent::SessionSnapshot { .. }) {
                break;
            }
        }
        writer
            .write(&command)
            .await
            .map_err(|e| format!("send: {e}"))?;

        let reply = if expect_reply {
            loop {
                match reader.read::<HarnessEvent>().await {
                    Ok(
                        ev @ (HarnessEvent::MemoryAnswered { .. } | HarnessEvent::Refused { .. }),
                    ) => {
                        break Some(ev);
                    }
                    Ok(_) => continue,
                    Err(e) => return Err(format!("reply: {e}")),
                }
            }
        } else {
            let _ = tokio::time::timeout(Duration::from_millis(250), reader.read::<HarnessEvent>())
                .await;
            None
        };
        let _ = writer.write(&UiCommand::Detach).await;
        Ok(reply)
    })
    .await
    .map_err(|_| "command timed out".to_owned())?
}

/// Stable gateway ID derived from `<project>/<stem>` of a `.host` socket path.
#[must_use]
pub fn socket_id(socket: &Path) -> String {
    let stem = socket
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session".to_owned());
    let parent = socket
        .parent()
        .and_then(Path::file_name)
        .map(|s| s.to_string_lossy().into_owned());
    match parent {
        Some(dir) if !dir.is_empty() && dir != "magi" => format!("{dir}-{stem}"),
        _ => stem,
    }
}

fn collect_host_sockets(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_socket() && path.extension().is_some_and(|e| e == "host") {
            out.push(path);
        } else if ft.is_dir()
            && let Ok(sub) = std::fs::read_dir(&path)
        {
            for item in sub.flatten() {
                let p = item.path();
                if item.file_type().is_ok_and(|k| k.is_socket())
                    && p.extension().is_some_and(|e| e == "host")
                {
                    out.push(p);
                }
            }
        }
    }
    out
}
