//! Unix domain socket NDJSON server (`$XDG_RUNTIME_DIR/magi/gateway.sock`).
//!
//! Designed for local Wayland/Quickshell widgets, Waybar/eww, Neovim, and shell scripts without
//! requiring TCP ports or bearer tokens (peer identity is enforced by `SO_PEERCRED`).

use crate::hub::{GlobalEvent, Hub, passes_filter};
use crate::sessions::{self, SpawnRequest};
use magi_ipc::{FrameReader, FrameWriter, PeerCred};
use magi_proto::{Cursor, HarnessEvent, UiCommand};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

#[derive(Clone)]
pub(crate) struct UnixState {
    pub(crate) runtime_root: PathBuf,
    pub(crate) magi_bin: PathBuf,
    pub(crate) hub: Hub,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
enum RequestOp {
    Ping,
    ListSessions,
    Inspect {
        id: String,
    },
    SpawnSession(SpawnRequest),
    StopSession {
        id: String,
    },
    Send {
        id: String,
        body: UiCommand,
    },
    SubscribeAll {
        #[serde(default)]
        deltas: bool,
    },
    Attach {
        id: String,
        #[serde(default)]
        from_cursor: Option<u64>,
        #[serde(default)]
        draws: bool,
        #[serde(default)]
        watch: bool,
    },
}

#[derive(Debug, Deserialize)]
struct Envelope {
    #[serde(default)]
    req: Option<serde_json::Value>,
    #[serde(flatten)]
    op: RequestOp,
}

pub(crate) async fn serve(listener: UnixListener, state: UnixState) -> std::io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let Ok(cred) = PeerCred::of(&stream) else {
            continue;
        };
        if !cred.is_same_user() {
            continue;
        }
        let state = state.clone();
        tokio::spawn(async move {
            let _ = handle_client(stream, state).await;
        });
    }
}

async fn handle_client(stream: UnixStream, state: UnixState) -> std::io::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let env: Envelope = match serde_json::from_str(trimmed) {
            Ok(env) => env,
            Err(why) => {
                write_line(
                    &mut write_half,
                    &serde_json::json!({ "ok": false, "error": format!("invalid json: {why}") }),
                )
                .await?;
                continue;
            }
        };
        let req_id = env.req;
        match env.op {
            RequestOp::Ping => {
                write_reply(
                    &mut write_half,
                    req_id,
                    serde_json::json!({ "ok": true, "pong": true }),
                )
                .await?;
            }
            RequestOp::ListSessions => {
                let list = sessions::discover(&state.runtime_root).await;
                write_reply(
                    &mut write_half,
                    req_id,
                    serde_json::json!({ "ok": true, "sessions": list }),
                )
                .await?;
            }
            RequestOp::Inspect { id } => {
                let Some(info) = state.hub.resolve(&id).await else {
                    write_reply(
                        &mut write_half,
                        req_id,
                        serde_json::json!({ "ok": false, "error": "session not found" }),
                    )
                    .await?;
                    continue;
                };
                write_reply(
                    &mut write_half,
                    req_id,
                    serde_json::json!({ "ok": true, "session": info }),
                )
                .await?;
            }
            RequestOp::SpawnSession(spawn_req) => {
                match sessions::spawn(&state.magi_bin, &state.runtime_root, &spawn_req).await {
                    Ok(info) => {
                        state.hub.trigger_refresh();
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": true, "session": info }),
                        )
                        .await?;
                    }
                    Err(why) => {
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": false, "error": why }),
                        )
                        .await?;
                    }
                }
            }
            RequestOp::StopSession { id } => {
                let Some(info) = state.hub.resolve(&id).await else {
                    write_reply(
                        &mut write_half,
                        req_id,
                        serde_json::json!({ "ok": false, "error": "session not found" }),
                    )
                    .await?;
                    continue;
                };
                match sessions::stop(Path::new(&info.socket)).await {
                    Ok(()) => {
                        state.hub.trigger_refresh();
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": true, "id": info.id }),
                        )
                        .await?;
                    }
                    Err(why) => {
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": false, "error": why }),
                        )
                        .await?;
                    }
                }
            }
            RequestOp::Send { id, body: command } => {
                let Some(info) = state.hub.resolve(&id).await else {
                    write_reply(
                        &mut write_half,
                        req_id,
                        serde_json::json!({ "ok": false, "error": "session not found" }),
                    )
                    .await?;
                    continue;
                };
                let expect_reply = matches!(command, UiCommand::Memory { .. });
                match sessions::send_one(Path::new(&info.socket), command, expect_reply).await {
                    Ok(reply) => {
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": true, "reply": reply }),
                        )
                        .await?;
                    }
                    Err(why) => {
                        write_reply(
                            &mut write_half,
                            req_id,
                            serde_json::json!({ "ok": false, "error": why }),
                        )
                        .await?;
                    }
                }
            }
            RequestOp::SubscribeAll { deltas } => {
                write_reply(
                    &mut write_half,
                    req_id,
                    serde_json::json!({ "ok": true, "subscribed": true }),
                )
                .await?;
                stream_global(write_half, state.hub, deltas).await?;
                return Ok(());
            }
            RequestOp::Attach {
                id,
                from_cursor,
                draws,
                watch,
            } => {
                let Some(info) = state.hub.resolve(&id).await else {
                    write_reply(
                        &mut write_half,
                        req_id,
                        serde_json::json!({ "ok": false, "error": "session not found" }),
                    )
                    .await?;
                    continue;
                };
                write_reply(
                    &mut write_half,
                    req_id,
                    serde_json::json!({ "ok": true, "attached": info.id }),
                )
                .await?;
                stream_session(
                    lines,
                    write_half,
                    Path::new(&info.socket),
                    from_cursor.map(Cursor),
                    draws,
                    !watch,
                )
                .await?;
                return Ok(());
            }
        }
    }
    Ok(())
}

async fn stream_global(
    mut writer: tokio::net::unix::OwnedWriteHalf,
    hub: Hub,
    include_deltas: bool,
) -> std::io::Result<()> {
    let mut rx = hub.subscribe();
    let snap = GlobalEvent::SessionsSnapshot {
        sessions: hub.snapshot().await,
    };
    write_line(&mut writer, &snap).await?;
    loop {
        match rx.recv().await {
            Ok(ev) => {
                if !passes_filter(&ev, include_deltas) {
                    continue;
                }
                if write_line(&mut writer, &ev).await.is_err() {
                    break;
                }
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                let snap = GlobalEvent::SessionsSnapshot {
                    sessions: hub.snapshot().await,
                };
                if write_line(&mut writer, &snap).await.is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    Ok(())
}

async fn stream_session(
    mut client_lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    mut client_out: tokio::net::unix::OwnedWriteHalf,
    socket: &Path,
    from_cursor: Option<Cursor>,
    draws: bool,
    controls: bool,
) -> std::io::Result<()> {
    let Ok(ipc) = magi_ipc::connect(socket).await else {
        let _ = write_line(
            &mut client_out,
            &serde_json::json!({ "event": "error", "class": "transport", "cursor": 0, "message": "cannot connect to session" }),
        )
        .await;
        return Ok(());
    };
    let (ipc_read, ipc_write) = ipc.into_split();
    let mut host_in = FrameReader::new(ipc_read);
    let mut host_out = FrameWriter::new(ipc_write);
    let key = controls.then(|| magi_ipc::read_key(socket)).flatten();
    let attach = match from_cursor {
        Some(cursor) => UiCommand::Attach {
            session: None,
            from_cursor: cursor,
            draws: draws && key.is_some(),
            key,
        },
        None => UiCommand::AttachLatest {
            draws: draws && key.is_some(),
            key,
        },
    };
    if host_out.write(&attach).await.is_err() {
        return Ok(());
    }

    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::channel::<HarnessEvent>(128);
    let reader_task = tokio::spawn(async move {
        while let Ok(ev) = host_in.read::<HarnessEvent>().await {
            if ev_tx.send(ev).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            ev = ev_rx.recv() => match ev {
                Some(event) => {
                    if write_line(&mut client_out, &event).await.is_err() {
                        break;
                    }
                }
                None => break,
            },
            line = client_lines.next_line() => match line {
                Ok(Some(text)) => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<UiCommand>(trimmed) {
                        Ok(cmd) => {
                            if host_out.write(&cmd).await.is_err() {
                                break;
                            }
                            if matches!(cmd, UiCommand::Detach) {
                                break;
                            }
                        }
                        Err(why) => {
                            let refused = HarnessEvent::Refused {
                                cursor: Cursor::ZERO,
                                message: format!("invalid command JSON: {why}"),
                            };
                            if write_line(&mut client_out, &refused).await.is_err() {
                                break;
                            }
                        }
                    }
                }
                Ok(None) | Err(_) => {
                    let _ = host_out.write(&UiCommand::Detach).await;
                    break;
                }
            }
        }
    }
    reader_task.abort();
    Ok(())
}

async fn write_reply(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    req: Option<serde_json::Value>,
    mut payload: serde_json::Value,
) -> std::io::Result<()> {
    if let (Some(req_id), Some(map)) = (req, payload.as_object_mut()) {
        map.insert("req".to_owned(), req_id);
    }
    write_line(writer, &payload).await
}

async fn write_line<T: serde::Serialize>(
    writer: &mut tokio::net::unix::OwnedWriteHalf,
    value: &T,
) -> std::io::Result<()> {
    let mut bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await
}
