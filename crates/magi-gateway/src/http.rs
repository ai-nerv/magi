//! Bounded HTTP/1.1 + WebSocket JSON server for Web UIs and Qt6 WebSocket (Quickshell) clients.

mod stream;

use crate::hub::Hub;
use crate::sessions::{self, SpawnRequest};
use magi_proto::{Cursor, HarnessEvent, UiCommand};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone)]
pub(crate) struct HttpState {
    pub(crate) runtime_root: PathBuf,
    pub(crate) magi_bin: PathBuf,
    pub(crate) token: Arc<str>,
    pub(crate) allow_origins: Arc<Vec<String>>,
    pub(crate) hub: Hub,
}

pub(crate) async fn serve(listener: TcpListener, state: HttpState) -> std::io::Result<()> {
    loop {
        let (stream, _peer) = listener.accept().await?;
        let state = state.clone();
        tokio::spawn(async move {
            let _ = handle_connection(stream, state).await;
        });
    }
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

async fn handle_connection(stream: TcpStream, state: HttpState) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream);
    let Some(req) = read_request(&mut reader).await? else {
        return Ok(());
    };
    let origin = req.headers.get("origin").cloned();
    let cors_origin = origin
        .as_deref()
        .filter(|o| origin_allowed(o, &state.allow_origins))
        .map(str::to_owned);

    if req.method == "OPTIONS" {
        let mut stream = reader.into_inner();
        write_response(
            &mut stream,
            204,
            "No Content",
            cors_origin.as_deref(),
            "text/plain",
            b"",
        )
        .await?;
        return Ok(());
    }

    if req.method == "GET" && req.path == "/v1/health" {
        let payload = serde_json::json!({
            "ok": true,
            "version": env!("CARGO_PKG_VERSION"),
            "protocol_version": magi_proto::PROTOCOL_VERSION,
        });
        let mut stream = reader.into_inner();
        write_json(&mut stream, 200, cors_origin.as_deref(), &payload).await?;
        return Ok(());
    }

    if !authorized(&req, &state.token) {
        let mut stream = reader.into_inner();
        write_json(
            &mut stream,
            401,
            cors_origin.as_deref(),
            &serde_json::json!({ "error": "unauthorized" }),
        )
        .await?;
        return Ok(());
    }

    if is_ws_upgrade(&req) {
        if let Some(ref orig) = origin
            && !origin_allowed(orig, &state.allow_origins)
        {
            let mut stream = reader.into_inner();
            write_json(
                &mut stream,
                403,
                None,
                &serde_json::json!({ "error": "origin not allowed" }),
            )
            .await?;
            return Ok(());
        }
        return handle_ws(reader.into_inner(), req, state).await;
    }

    let mut stream = reader.into_inner();
    route_rest(&mut stream, req, &state, cors_origin.as_deref()).await
}

async fn route_rest(
    stream: &mut TcpStream,
    req: Request,
    state: &HttpState,
    cors: Option<&str>,
) -> std::io::Result<()> {
    let segments: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match (req.method.as_str(), segments.as_slice()) {
        ("GET", ["v1", "sessions"]) => {
            let list = sessions::discover(&state.runtime_root).await;
            write_json(stream, 200, cors, &serde_json::json!({ "sessions": list })).await
        }
        ("POST", ["v1", "sessions"]) => {
            let parsed: Result<SpawnRequest, _> = serde_json::from_slice(&req.body);
            match parsed {
                Ok(spawn_req) => {
                    match sessions::spawn(&state.magi_bin, &state.runtime_root, &spawn_req).await {
                        Ok(info) => {
                            state.hub.trigger_refresh();
                            write_json(stream, 201, cors, &info).await
                        }
                        Err(why) => {
                            write_json(stream, 400, cors, &serde_json::json!({ "error": why }))
                                .await
                        }
                    }
                }
                Err(why) => {
                    write_json(
                        stream,
                        400,
                        cors,
                        &serde_json::json!({ "error": format!("invalid json: {why}") }),
                    )
                    .await
                }
            }
        }
        ("GET", ["v1", "sessions", id]) => {
            let Some(info) = state.hub.resolve(id).await else {
                return write_json(
                    stream,
                    404,
                    cors,
                    &serde_json::json!({ "error": "not found" }),
                )
                .await;
            };
            let meta = sessions::send_one(
                Path::new(&info.socket),
                UiCommand::Memory {
                    verb: "session_meta".to_owned(),
                    arg: serde_json::json!({}),
                },
                true,
            )
            .await;
            let extra = match meta {
                Ok(Some(HarnessEvent::MemoryAnswered { answer, .. })) => Some(answer),
                _ => None,
            };
            write_json(
                stream,
                200,
                cors,
                &serde_json::json!({ "session": info, "meta": extra }),
            )
            .await
        }
        ("DELETE", ["v1", "sessions", id]) => {
            let Some(info) = state.hub.resolve(id).await else {
                return write_json(
                    stream,
                    404,
                    cors,
                    &serde_json::json!({ "error": "not found" }),
                )
                .await;
            };
            match sessions::stop(Path::new(&info.socket)).await {
                Ok(()) => {
                    state.hub.trigger_refresh();
                    write_json(
                        stream,
                        200,
                        cors,
                        &serde_json::json!({ "ok": true, "id": info.id }),
                    )
                    .await
                }
                Err(why) => {
                    write_json(stream, 500, cors, &serde_json::json!({ "error": why })).await
                }
            }
        }
        ("POST", ["v1", "sessions", id, "command"]) => {
            let Some(info) = state.hub.resolve(id).await else {
                return write_json(
                    stream,
                    404,
                    cors,
                    &serde_json::json!({ "error": "not found" }),
                )
                .await;
            };
            let cmd: UiCommand = match serde_json::from_slice(&req.body) {
                Ok(cmd) => cmd,
                Err(why) => {
                    return write_json(
                        stream,
                        400,
                        cors,
                        &serde_json::json!({ "error": format!("invalid command: {why}") }),
                    )
                    .await;
                }
            };
            let expect_reply = matches!(cmd, UiCommand::Memory { .. });
            match sessions::send_one(Path::new(&info.socket), cmd, expect_reply).await {
                Ok(reply) => {
                    write_json(
                        stream,
                        200,
                        cors,
                        &serde_json::json!({ "ok": true, "reply": reply }),
                    )
                    .await
                }
                Err(why) => {
                    write_json(stream, 502, cors, &serde_json::json!({ "error": why })).await
                }
            }
        }
        ("GET", ["v1", "sessions", id, "files"]) => {
            let Some(info) = state.hub.resolve(id).await else {
                return write_json(
                    stream,
                    404,
                    cors,
                    &serde_json::json!({ "error": "not found" }),
                )
                .await;
            };
            let q = req.query.get("q").cloned().unwrap_or_default();
            let limit = req
                .query
                .get("limit")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(100);
            match sessions::send_one(
                Path::new(&info.socket),
                UiCommand::Memory {
                    verb: "files".to_owned(),
                    arg: serde_json::json!({ "query": q, "limit": limit }),
                },
                true,
            )
            .await
            {
                Ok(Some(HarnessEvent::MemoryAnswered { answer, .. })) => {
                    write_json(stream, 200, cors, &serde_json::json!({ "files": answer })).await
                }
                Ok(_) => {
                    write_json(
                        stream,
                        502,
                        cors,
                        &serde_json::json!({ "error": "no reply" }),
                    )
                    .await
                }
                Err(why) => {
                    write_json(stream, 502, cors, &serde_json::json!({ "error": why })).await
                }
            }
        }
        ("GET", ["v1", "sessions", id, "history"]) => {
            let Some(info) = state.hub.resolve(id).await else {
                return write_json(
                    stream,
                    404,
                    cors,
                    &serde_json::json!({ "error": "not found" }),
                )
                .await;
            };
            match sessions::send_one(
                Path::new(&info.socket),
                UiCommand::Memory {
                    verb: "sessions_recorded".to_owned(),
                    arg: serde_json::json!({}),
                },
                true,
            )
            .await
            {
                Ok(Some(HarnessEvent::MemoryAnswered { answer, .. })) => {
                    write_json(
                        stream,
                        200,
                        cors,
                        &serde_json::json!({ "sessions": answer }),
                    )
                    .await
                }
                Ok(_) => {
                    write_json(
                        stream,
                        502,
                        cors,
                        &serde_json::json!({ "error": "no reply" }),
                    )
                    .await
                }
                Err(why) => {
                    write_json(stream, 502, cors, &serde_json::json!({ "error": why })).await
                }
            }
        }
        _ => {
            write_json(
                stream,
                404,
                cors,
                &serde_json::json!({ "error": "unknown route" }),
            )
            .await
        }
    }
}

async fn handle_ws(mut stream: TcpStream, req: Request, state: HttpState) -> std::io::Result<()> {
    let Some(ws_key) = req.headers.get("sec-websocket-key") else {
        write_json(
            &mut stream,
            400,
            None,
            &serde_json::json!({ "error": "missing Sec-WebSocket-Key" }),
        )
        .await?;
        return Ok(());
    };
    let segments: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    match segments.as_slice() {
        ["v1", "events"] => {
            stream::complete_ws_handshake(&mut stream, ws_key).await?;
            let deltas = req
                .query
                .get("deltas")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            stream::ws_global_events(stream, state.hub, deltas).await
        }
        ["v1", "sessions", id, "stream"] => {
            let Some(info) = state.hub.resolve(id).await else {
                write_json(
                    &mut stream,
                    404,
                    None,
                    &serde_json::json!({ "error": "session not found" }),
                )
                .await?;
                return Ok(());
            };
            stream::complete_ws_handshake(&mut stream, ws_key).await?;
            let from_cursor = req
                .query
                .get("from_cursor")
                .and_then(|v| v.parse::<u64>().ok())
                .map(Cursor);
            let draws = req
                .query
                .get("draws")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
            let watch_only = req
                .query
                .get("watch")
                .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                || req
                    .query
                    .get("approves")
                    .is_some_and(|v| v == "0" || v.eq_ignore_ascii_case("false"));
            stream::ws_session_stream(
                stream,
                Path::new(&info.socket),
                from_cursor,
                draws,
                !watch_only,
            )
            .await
        }
        _ => {
            write_json(
                &mut stream,
                404,
                None,
                &serde_json::json!({ "error": "unknown websocket route" }),
            )
            .await
        }
    }
}

async fn read_request(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<Request>> {
    let mut head_bytes = 0usize;
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).await?;
    if n == 0 {
        return Ok(None);
    }
    head_bytes += n;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or("/");
    let (raw_path, raw_query) = target.split_once('?').unwrap_or((target, ""));
    let path = percent_decode(raw_path);
    let query = parse_query(raw_query);

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Ok(None);
        }
        head_bytes += read;
        if head_bytes > MAX_HEADER_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "headers too large",
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_BODY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "body too large",
        ));
    }
    let mut body = vec![0_u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body).await?;
    }

    Ok(Some(Request {
        method,
        path,
        query,
        headers,
        body,
    }))
}

fn authorized(req: &Request, expected: &str) -> bool {
    if let Some(auth) = req.headers.get("authorization")
        && let Some(token) = auth
            .strip_prefix("Bearer ")
            .or_else(|| auth.strip_prefix("bearer "))
        && magi_ipc::same_key(token.trim(), expected)
    {
        return true;
    }
    if is_ws_upgrade(req)
        && let Some(token) = req.query.get("token")
        && magi_ipc::same_key(token.trim(), expected)
    {
        return true;
    }
    false
}

fn is_ws_upgrade(req: &Request) -> bool {
    req.method == "GET"
        && req
            .headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

fn origin_allowed(origin: &str, explicit: &[String]) -> bool {
    if explicit
        .iter()
        .any(|allowed| allowed == "*" || allowed == origin)
    {
        return true;
    }
    origin == "null"
        || origin.starts_with("http://localhost")
        || origin.starts_with("http://127.0.0.1")
        || origin.starts_with("http://[::1]")
        || origin.starts_with("https://localhost")
        || origin.starts_with("https://127.0.0.1")
}

async fn write_json<T: serde::Serialize>(
    stream: &mut TcpStream,
    code: u16,
    cors: Option<&str>,
    value: &T,
) -> std::io::Result<()> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    let reason = match code {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        502 => "Bad Gateway",
        _ => "Internal Server Error",
    };
    write_response(stream, code, reason, cors, "application/json", &body).await
}

async fn write_response(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    cors: Option<&str>,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {code} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n",
        body.len()
    );
    if let Some(origin) = cors {
        head.push_str(&format!(
            "Access-Control-Allow-Origin: {origin}\r\n\
             Access-Control-Allow-Headers: Authorization, Content-Type\r\n\
             Access-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n\
             Vary: Origin\r\n"
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await
}

fn parse_query(raw: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        out.insert(percent_decode(k), percent_decode(v));
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%'
            && let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex_val(hi), hex_val(lo))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(if b == b'+' { b' ' } else { b });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub(crate) async fn bind_tcp(addr: SocketAddr) -> std::io::Result<TcpListener> {
    TcpListener::bind(addr).await
}
