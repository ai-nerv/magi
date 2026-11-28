//! Host-side session metadata, session listing/CRUD, and bounded workspace file discovery
//! exposed to any attached UI (TUI, Web, Quickshell, gateway) over the native protocol.

use crate::asking::Pending;
use crate::refreshing::Models;
use crate::session::Session;
use magi_proto::HarnessEvent;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

const MAX_WALKED: usize = 2_000;
const MAX_FILES: usize = 200;

#[derive(Default, Clone)]
struct RuntimeInfo {
    peers: Vec<serde_json::Value>,
    siblings: [bool; 2],
    children_active: usize,
}

static RUNTIME: std::sync::OnceLock<std::sync::RwLock<RuntimeInfo>> = std::sync::OnceLock::new();

fn runtime_slot() -> &'static std::sync::RwLock<RuntimeInfo> {
    RUNTIME.get_or_init(|| std::sync::RwLock::new(RuntimeInfo::default()))
}

/// Publish the live sibling roster (`melchior` peers) for `Inspect` and `session_meta`.
pub fn set_peers(peers: Vec<serde_json::Value>) {
    if let Ok(mut guard) = runtime_slot().write() {
        guard.peers = peers;
    }
}

/// Publish sibling liveness (`[melchior, balthasar]`) for attached UIs.
pub fn set_siblings(melchior: bool, balthasar: bool) {
    if let Ok(mut guard) = runtime_slot().write() {
        guard.siblings = [melchior, balthasar];
    }
}

/// Publish how many child agents this session currently has active.
pub fn set_children_active(count: usize) {
    if let Ok(mut guard) = runtime_slot().write() {
        guard.children_active = count;
    }
}

/// Extended read-only session inspection payload returned for `UiCommand::Inspect`.
#[derive(serde::Serialize)]
pub(crate) struct Inspected {
    #[serde(flatten)]
    pub(crate) details: magi_proto::monitoring::AgentDetails,
    pub(crate) events: crate::events::collection::runtime::Status,
    pub(crate) session_id: String,
    pub(crate) cwd: String,
    pub(crate) project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) named: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) parent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) run: Option<String>,
    pub(crate) children_active: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) profile: Option<String>,
    pub(crate) profiles: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_status: Option<String>,
    pub(crate) unattended: &'static str,
    pub(crate) approvers: usize,
    pub(crate) commands: Vec<(String, String)>,
    pub(crate) peers: Vec<serde_json::Value>,
    pub(crate) siblings: [bool; 2],
}

pub(crate) async fn inspect(
    session: &Arc<Mutex<Session>>,
    models: &Arc<Models>,
    pending: &Pending,
) -> Inspected {
    let catalog = models.catalog.read().await.clone();
    let held = session.lock().await;
    let details = held.details(pending.counts());
    let session_id = held.id().as_str().to_owned();
    let profile = held.profile().map(str::to_owned);
    let profiles = held.profiles().to_vec();
    let plugin_status = held.plugin_status().map(str::to_owned);
    drop(held);

    let named = named_from(&catalog.environ);
    let parent = catalog
        .environ
        .get("MAGI_MELCHIOR_PARENT")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let role = catalog
        .environ
        .get("MAGI_MELCHIOR_ROLE")
        .and_then(|s| s.lines().next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let run = catalog
        .environ
        .get("MAGI_MELCHIOR_SESSION")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| Some(session_id.clone()));
    let project = project_name(&catalog.cwd, &catalog.environ);
    let runtime = runtime_slot()
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    Inspected {
        details,
        events: crate::events::collection::runtime::status(),
        session_id,
        cwd: catalog.cwd.display().to_string(),
        project,
        named,
        parent,
        role,
        run,
        children_active: runtime.children_active,
        profile,
        profiles,
        plugin_status,
        unattended: catalog.unattended.as_str(),
        approvers: pending.approvers(),
        commands: catalog.commands,
        peers: runtime.peers,
        siblings: runtime.siblings,
    }
}

/// Whether `verb` is a host metadata/session/file verb handled directly by `magi-host`.
#[must_use]
pub(crate) fn handles(verb: &str) -> bool {
    matches!(
        verb,
        "session_meta"
            | "sessions_recorded"
            | "sessions_archived"
            | "session_rename"
            | "session_archive"
            | "session_purge"
            | "files"
    )
}

pub(crate) async fn answer(
    verb: &str,
    arg: &serde_json::Value,
    session: &Arc<Mutex<Session>>,
    models: &Arc<Models>,
    pending: &Pending,
) -> HarnessEvent {
    let refusal = |message: String| HarnessEvent::Refused {
        cursor: magi_proto::Cursor::ZERO,
        message,
    };
    match verb {
        "session_meta" => {
            let info = inspect(session, models, pending).await;
            let catalog = models.catalog.read().await.clone();
            let no_model = info
                .details
                .model
                .is_none()
                .then(|| crate::no_model(&catalog));
            let tools: Vec<String> = catalog
                .tools
                .iter()
                .map(|(name, _)| name.clone())
                .filter(|name| catalog.tool_filter.allows(name))
                .collect();
            let commands: Vec<serde_json::Value> = info
                .commands
                .iter()
                .map(|(name, description)| {
                    serde_json::json!({ "name": name, "description": description })
                })
                .collect();
            HarnessEvent::MemoryAnswered {
                verb: verb.to_owned(),
                answer: serde_json::json!({
                    "session_id": info.session_id,
                    "cwd": info.cwd,
                    "project": info.project,
                    "named": info.named,
                    "parent": info.parent,
                    "role": info.role,
                    "run": info.run,
                    "children_active": info.children_active,
                    "model": info.details.model,
                    "thinking": info.details.thinking,
                    "status": info.details.status,
                    "approvals": info.details.approvals,
                    "questions": info.details.questions,
                    "approvers": info.approvers,
                    "unattended": info.unattended,
                    "profile": info.profile,
                    "profiles": info.profiles,
                    "plugin_status": info.plugin_status,
                    "commands": commands,
                    "tools": tools,
                    "peers": info.peers,
                    "siblings": info.siblings,
                    "no_model": no_model,
                }),
            }
        }
        "sessions_recorded" => {
            let rows: Vec<serde_json::Value> = crate::paths::recorded()
                .into_iter()
                .map(|s| {
                    serde_json::json!({
                        "id": s.id,
                        "title": s.title,
                        "entries": s.entries,
                    })
                })
                .collect();
            HarnessEvent::MemoryAnswered {
                verb: verb.to_owned(),
                answer: serde_json::Value::Array(rows),
            }
        }
        "sessions_archived" => {
            let rows: Vec<serde_json::Value> = crate::paths::archived()
                .into_iter()
                .map(|s| {
                    serde_json::json!({
                        "id": s.id,
                        "title": s.title,
                        "entries": s.entries,
                    })
                })
                .collect();
            HarnessEvent::MemoryAnswered {
                verb: verb.to_owned(),
                answer: serde_json::Value::Array(rows),
            }
        }
        "session_rename" => {
            let id = arg
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let name = arg
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if id.is_empty() || name.is_empty() {
                return refusal("session_rename requires non-empty `id` and `name`".into());
            }
            match crate::paths::rename(id, name) {
                Ok(()) => HarnessEvent::MemoryAnswered {
                    verb: verb.to_owned(),
                    answer: serde_json::json!({ "ok": true, "id": id, "name": name }),
                },
                Err(why) => refusal(format!("session_rename: {why}")),
            }
        }
        "session_archive" => {
            let id = arg
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if id.is_empty() {
                return refusal("session_archive requires `id`".into());
            }
            let ok = crate::paths::put_away(id);
            HarnessEvent::MemoryAnswered {
                verb: verb.to_owned(),
                answer: serde_json::json!({ "ok": ok, "id": id }),
            }
        }
        "session_purge" => {
            let id = arg
                .get("id")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if id.is_empty() {
                return refusal("session_purge requires `id`".into());
            }
            match crate::paths::purge(id) {
                Ok(()) => HarnessEvent::MemoryAnswered {
                    verb: verb.to_owned(),
                    answer: serde_json::json!({ "ok": true, "id": id }),
                },
                Err(why) => refusal(format!("session_purge: {why}")),
            }
        }
        "files" => {
            let query = arg
                .get("query")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            let limit = arg
                .get("limit")
                .and_then(serde_json::Value::as_u64)
                .map_or(100, |n| {
                    usize::try_from(n).unwrap_or(MAX_FILES).min(MAX_FILES)
                });
            let cwd = models.catalog.read().await.cwd.clone();
            let files = tokio::task::spawn_blocking(move || list_files(&cwd, &query, limit))
                .await
                .unwrap_or_default();
            HarnessEvent::MemoryAnswered {
                verb: verb.to_owned(),
                answer: serde_json::json!(files),
            }
        }
        _ => refusal(format!("unknown host metadata verb `{verb}`")),
    }
}

fn named_from(environ: &std::collections::BTreeMap<String, String>) -> Option<String> {
    let project = environ.get("MAGI_MELCHIOR_PROJECT")?;
    let role = environ.get("MAGI_MELCHIOR_ROLE")?;
    let id = environ.get("MAGI_MELCHIOR_ID")?;
    Some(format!("{project}/{role}/{id}"))
}

fn project_name(cwd: &Path, environ: &std::collections::BTreeMap<String, String>) -> String {
    if let Some(project) = environ
        .get("MAGI_MELCHIOR_PROJECT")
        .filter(|s| !s.is_empty())
    {
        return project.clone();
    }
    cwd.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "magi".to_owned())
}

fn list_files(root: &Path, query: &str, limit: usize) -> Vec<String> {
    let needle = query.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    let mut queue = VecDeque::new();
    queue.push_back(root.to_path_buf());
    let mut walked = 0usize;
    while let Some(dir) = queue.pop_front() {
        if walked >= MAX_WALKED || out.len() >= limit {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<_> = entries.flatten().collect();
        children.sort_by_key(std::fs::DirEntry::file_name);
        for entry in children {
            walked += 1;
            if walked > MAX_WALKED || out.len() >= limit {
                break;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if matches!(
                name_str.as_ref(),
                ".git" | "target" | "node_modules" | ".direnv" | ".balthasar"
            ) {
                continue;
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if ft.is_dir() {
                queue.push_back(path);
            } else if needle.is_empty() || rel_str.to_ascii_lowercase().contains(&needle) {
                out.push(rel_str);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_files_filters_and_skips_ignored_dirs() {
        let dir = magi_model::scratch::Scratch::new("magi-meta-files", "walk");
        std::fs::create_dir_all(dir.join("src")).expect("src");
        std::fs::create_dir_all(dir.join("target")).expect("target");
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").expect("main");
        std::fs::write(dir.join("README.md"), "hi").expect("readme");
        std::fs::write(dir.join("target/junk.rs"), "junk").expect("junk");

        let all = list_files(&dir, "", 50);
        assert!(all.contains(&"README.md".to_owned()));
        assert!(all.contains(&"src/main.rs".to_owned()));
        assert!(!all.iter().any(|p| p.starts_with("target/")));

        let filtered = list_files(&dir, "main", 50);
        assert_eq!(filtered, vec!["src/main.rs".to_owned()]);
    }
}
