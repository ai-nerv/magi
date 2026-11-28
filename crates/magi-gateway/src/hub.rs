//! Global multiplexed event bus across all live `magi-host` sessions.
//!
//! Keeps one read-only (`key: None`) watcher per live `.host` socket so monitoring never counts as
//! an interactive approver or interferes with unattended approval policies.

use crate::sessions::{self, SessionInfo};
use magi_ipc::{FrameReader, FrameWriter};
use magi_proto::{HarnessEvent, UiCommand};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, RwLock, broadcast};
use tokio::task::JoinHandle;

const RECONCILE_INTERVAL: Duration = Duration::from_secs(1);
const BUS_BUFFER: usize = 512;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum GlobalEvent {
    SessionsSnapshot { sessions: Vec<SessionInfo> },
    SessionAdded { session: Box<SessionInfo> },
    SessionRemoved { id: String },
    SessionEvent { id: String, body: Box<HarnessEvent> },
}

#[derive(Clone)]
pub struct Hub {
    runtime_root: PathBuf,
    sessions: Arc<RwLock<BTreeMap<String, SessionInfo>>>,
    bus: broadcast::Sender<GlobalEvent>,
    refresh: Arc<Notify>,
}

impl Hub {
    #[must_use]
    pub fn start(runtime_root: PathBuf) -> Self {
        let (bus, _) = broadcast::channel(BUS_BUFFER);
        let hub = Self {
            runtime_root,
            sessions: Arc::new(RwLock::new(BTreeMap::new())),
            bus,
            refresh: Arc::new(Notify::new()),
        };
        let worker = hub.clone();
        tokio::spawn(async move {
            worker.reconcile_loop().await;
        });
        hub
    }

    pub fn trigger_refresh(&self) {
        self.refresh.notify_one();
    }

    pub fn subscribe(&self) -> broadcast::Receiver<GlobalEvent> {
        self.bus.subscribe()
    }

    pub async fn snapshot(&self) -> Vec<SessionInfo> {
        self.sessions.read().await.values().cloned().collect()
    }

    pub async fn resolve(&self, id: &str) -> Option<SessionInfo> {
        {
            let guard = self.sessions.read().await;
            if let Some(found) = guard.values().find(|s| matches_id(s, id)) {
                return Some(found.clone());
            }
        }
        sessions::resolve(&self.runtime_root, id).await
    }

    async fn reconcile_loop(self) {
        let mut watchers: BTreeMap<String, JoinHandle<()>> = BTreeMap::new();
        let mut tick = tokio::time::interval(RECONCILE_INTERVAL);
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                () = self.refresh.notified() => {}
            }
            let discovered = sessions::discover(&self.runtime_root).await;
            let mut next_map = BTreeMap::new();
            for info in discovered {
                next_map.insert(info.id.clone(), info);
            }

            let (added, removed) = {
                let mut current = self.sessions.write().await;
                let mut added = Vec::new();
                let mut removed = Vec::new();
                for (id, info) in &next_map {
                    if !current.contains_key(id) {
                        added.push(info.clone());
                    }
                }
                for id in current.keys() {
                    if !next_map.contains_key(id) {
                        removed.push(id.clone());
                    }
                }
                *current = next_map;
                (added, removed)
            };

            for id in removed {
                if let Some(handle) = watchers.remove(&id) {
                    handle.abort();
                }
                let _ = self.bus.send(GlobalEvent::SessionRemoved { id });
            }

            watchers.retain(|_, handle| !handle.is_finished());

            for info in added {
                let id = info.id.clone();
                let socket = PathBuf::from(&info.socket);
                let _ = self.bus.send(GlobalEvent::SessionAdded {
                    session: Box::new(info),
                });
                let bus = self.bus.clone();
                let refresh = Arc::clone(&self.refresh);
                let handle = tokio::spawn(watch_session(id.clone(), socket, bus, refresh));
                watchers.insert(id, handle);
            }
        }
    }
}

/// Filter out high-volume token deltas unless the subscriber explicitly opted into `deltas`.
#[must_use]
pub fn passes_filter(event: &GlobalEvent, include_deltas: bool) -> bool {
    if include_deltas {
        return true;
    }
    !matches!(
        event,
        GlobalEvent::SessionEvent { body, .. }
            if matches!(
                body.as_ref(),
                HarnessEvent::AssistantDelta { .. }
                    | HarnessEvent::Drew { .. }
                    | HarnessEvent::ContextLaid { .. }
                    | HarnessEvent::CacheFrame { .. }
                    | HarnessEvent::ProviderFrame { .. }
                    | HarnessEvent::RequestAdmitted { .. }
            )
    )
}

fn matches_id(info: &SessionInfo, id: &str) -> bool {
    info.id == id
        || info.session_id == id
        || info.named.as_deref() == Some(id)
        || info.named.as_deref().and_then(|n| n.rsplit('/').next()) == Some(id)
}

async fn watch_session(
    id: String,
    socket: PathBuf,
    bus: broadcast::Sender<GlobalEvent>,
    refresh: Arc<Notify>,
) {
    let Ok(stream) = magi_ipc::connect(&socket).await else {
        refresh.notify_one();
        return;
    };
    let (read_half, write_half) = stream.into_split();
    let mut reader = FrameReader::new(read_half);
    let mut writer = FrameWriter::new(write_half);
    if writer
        .write(&UiCommand::AttachLatest {
            draws: false,
            key: None,
        })
        .await
        .is_err()
    {
        refresh.notify_one();
        return;
    }
    while let Ok(event) = reader.read::<HarnessEvent>().await {
        if matches!(event, HarnessEvent::SessionSnapshot { .. }) {
            continue;
        }
        let _ = bus.send(GlobalEvent::SessionEvent {
            id: id.clone(),
            body: Box::new(event),
        });
    }
    refresh.notify_one();
}
