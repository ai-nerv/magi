//! WebSocket upgrade handshake and bidirectional session / global event bridges.

use crate::hub::{GlobalEvent, Hub, passes_filter};
use crate::sha1;
use crate::ws::{Message as WsMessage, WsReader, WsWriter};
use magi_ipc::{FrameReader, FrameWriter};
use magi_proto::{Cursor, HarnessEvent, UiCommand};
use std::path::Path;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

pub(super) async fn complete_ws_handshake(
    stream: &mut TcpStream,
    client_key: &str,
) -> std::io::Result<()> {
    let accept = sha1::accept_key(client_key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

pub(super) async fn ws_global_events(
    stream: TcpStream,
    hub: Hub,
    include_deltas: bool,
) -> std::io::Result<()> {
    let (read_half, write_half) = stream.into_split();
    let mut ws_in = WsReader::new(read_half);
    let mut ws_out = WsWriter::new(write_half);
    let mut rx = hub.subscribe();
    let initial = GlobalEvent::SessionsSnapshot {
        sessions: hub.snapshot().await,
    };
    if let Ok(text) = serde_json::to_string(&initial)
        && ws_out.write_text(&text).await.is_err()
    {
        return Ok(());
    }

    let (msg_tx, mut msg_rx) = tokio::sync::mpsc::channel::<WsMessage>(16);
    let reader_task = tokio::spawn(async move {
        while let Ok(Some(msg)) = ws_in.read().await {
            if msg_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(event) => {
                    if !passes_filter(&event, include_deltas) {
                        continue;
                    }
                    if let Ok(text) = serde_json::to_string(&event)
                        && ws_out.write_text(&text).await.is_err()
                    {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let snap = GlobalEvent::SessionsSnapshot {
                        sessions: hub.snapshot().await,
                    };
                    if let Ok(text) = serde_json::to_string(&snap)
                        && ws_out.write_text(&text).await.is_err()
                    {
                        break;
                    }
                }
                Err(_) => break,
            },
            incoming = msg_rx.recv() => match incoming {
                Some(WsMessage::Ping(data)) => {
                    if ws_out.write_pong(&data).await.is_err() {
                        break;
                    }
                }
                Some(WsMessage::Close) | None => {
                    let _ = ws_out.write_close().await;
                    break;
                }
                Some(WsMessage::Text(_) | WsMessage::Pong(_)) => {}
            }
        }
    }
    reader_task.abort();
    Ok(())
}

pub(super) async fn ws_session_stream(
    stream: TcpStream,
    socket: &Path,
    from_cursor: Option<Cursor>,
    draws: bool,
    controls: bool,
) -> std::io::Result<()> {
    let (read_half, write_half) = stream.into_split();
    let mut ws_in = WsReader::new(read_half);
    let mut ws_out = WsWriter::new(write_half);

    let Ok(ipc) = magi_ipc::connect(socket).await else {
        let _ = ws_out
            .write_text(
                r#"{"event":"error","class":"transport","cursor":0,"message":"cannot connect to session"}"#,
            )
            .await;
        let _ = ws_out.write_close().await;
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
        let _ = ws_out.write_close().await;
        return Ok(());
    }

    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::channel::<HarnessEvent>(128);
    let host_reader = tokio::spawn(async move {
        while let Ok(ev) = host_in.read::<HarnessEvent>().await {
            if ev_tx.send(ev).await.is_err() {
                break;
            }
        }
    });
    let (ws_tx, mut ws_rx) = tokio::sync::mpsc::channel::<WsMessage>(32);
    let ws_reader = tokio::spawn(async move {
        while let Ok(Some(msg)) = ws_in.read().await {
            if ws_tx.send(msg).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            ev = ev_rx.recv() => match ev {
                Some(event) => {
                    if let Ok(text) = serde_json::to_string(&event)
                        && ws_out.write_text(&text).await.is_err()
                    {
                        break;
                    }
                }
                None => {
                    let _ = ws_out.write_close().await;
                    break;
                }
            },
            msg = ws_rx.recv() => match msg {
                Some(WsMessage::Text(text)) => {
                    match serde_json::from_str::<UiCommand>(&text) {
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
                            if let Ok(json) = serde_json::to_string(&refused)
                                && ws_out.write_text(&json).await.is_err()
                            {
                                break;
                            }
                        }
                    }
                }
                Some(WsMessage::Ping(data)) => {
                    if ws_out.write_pong(&data).await.is_err() {
                        break;
                    }
                }
                Some(WsMessage::Close) | None => {
                    let _ = host_out.write(&UiCommand::Detach).await;
                    let _ = ws_out.write_close().await;
                    break;
                }
                Some(WsMessage::Pong(_)) => {}
            }
        }
    }
    host_reader.abort();
    ws_reader.abort();
    Ok(())
}
