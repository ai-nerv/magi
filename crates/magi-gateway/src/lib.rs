//! Pure-Rust multi-transport headless gateway for `magi`.
//!
//! Exposes all live `magi` sessions (headless or TUI) over:
//! - HTTP/1.1 + WebSocket JSON (`127.0.0.1:7780` default, Bearer token auth)
//! - Unix domain socket NDJSON (`$XDG_RUNTIME_DIR/magi/gateway.sock`, `SO_PEERCRED` auth)
//! - A global multiplexed event feed across all sessions for Quickshell / status bars / notifications.

mod http;
pub mod hub;
pub mod sessions;
mod sha1;
mod unix;
mod ws;

use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_PORT: u16 = 7780;

#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("ipc: {0}")]
    Ipc(#[from] magi_ipc::IpcError),
    #[error("neither HTTP nor Unix socket transport is enabled")]
    NoTransports,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub bind: Option<SocketAddr>,
    pub unix: Option<PathBuf>,
    pub token_file: PathBuf,
    pub allow_origins: Vec<String>,
    pub magi_bin: PathBuf,
    pub runtime_root: PathBuf,
}

impl Config {
    #[must_use]
    pub fn defaults(magi_bin: PathBuf) -> Self {
        let runtime_root = magi_ipc::runtime_base("magi");
        Self {
            bind: Some(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                DEFAULT_PORT,
            )),
            unix: Some(runtime_root.join("gateway.sock")),
            token_file: runtime_root.join("gateway.token"),
            allow_origins: Vec::new(),
            magi_bin,
            runtime_root,
        }
    }
}

/// Load an existing private `0600` bearer token or generate a fresh 32-byte hex token.
pub fn ensure_token(path: &Path) -> Result<String, GatewayError> {
    if let Some(existing) = magi_ipc::read_private(path, 256)
        && !existing.is_empty()
        && existing.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(existing);
    }
    if let Some(parent) = path.parent() {
        magi_ipc::private_dirs(parent)?;
    }
    let _ = std::fs::remove_file(path);
    let token = magi_ipc::random_hex(32)?;
    let mut file = magi_ipc::private_file(path)?;
    file.write_all(token.as_bytes())?;
    Ok(token)
}

/// Run the gateway until SIGINT or SIGTERM arrives.
pub async fn serve(config: Config) -> Result<(), GatewayError> {
    if config.bind.is_none() && config.unix.is_none() {
        return Err(GatewayError::NoTransports);
    }
    let hub = hub::Hub::start(config.runtime_root.clone());

    let http_task = if let Some(addr) = config.bind {
        let token = ensure_token(&config.token_file)?;
        let listener = http::bind_tcp(addr).await?;
        let bound = listener.local_addr()?;
        eprintln!(
            "magi serve: http+ws listening on http://{bound} (token in {})",
            config.token_file.display()
        );
        let state = http::HttpState {
            runtime_root: config.runtime_root.clone(),
            magi_bin: config.magi_bin.clone(),
            token: Arc::from(token),
            allow_origins: Arc::new(config.allow_origins.clone()),
            hub: hub.clone(),
        };
        Some(tokio::spawn(
            async move { http::serve(listener, state).await },
        ))
    } else {
        None
    };

    let unix_path = config.unix.clone();
    let unix_task = if let Some(ref path) = unix_path {
        let listener = magi_ipc::bind(path).await?;
        eprintln!("magi serve: unix ndjson listening on {}", path.display());
        let state = unix::UnixState {
            runtime_root: config.runtime_root.clone(),
            magi_bin: config.magi_bin.clone(),
            hub: hub.clone(),
        };
        Some(tokio::spawn(
            async move { unix::serve(listener, state).await },
        ))
    } else {
        None
    };

    shutdown_signal().await;

    if let Some(task) = http_task {
        task.abort();
    }
    if let Some(task) = unix_task {
        task.abort();
    }
    if let Some(path) = unix_path {
        magi_ipc::unbind(&path);
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                let _ = sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = ctrl_c => {}
        () = term => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn http_health_and_auth_gate_work_end_to_end() {
        let dir = magi_model::scratch::Scratch::new("magi-gw", "http");
        let token_path = dir.join("gateway.token");
        let token = ensure_token(&token_path).unwrap_or_default();
        assert_eq!(token.len(), 64);

        let listener = http::bind_tcp(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
            .await
            .ok();
        let Some(listener) = listener else {
            return;
        };
        let addr = listener
            .local_addr()
            .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        let hub = hub::Hub::start(dir.to_path_buf());
        let state = http::HttpState {
            runtime_root: dir.to_path_buf(),
            magi_bin: PathBuf::from("magi"),
            token: Arc::from(token.clone()),
            allow_origins: Arc::new(Vec::new()),
            hub,
        };
        let server = tokio::spawn(async move { http::serve(listener, state).await });

        // 1. Unauthenticated /v1/health succeeds
        let mut s = tokio::net::TcpStream::connect(addr).await.ok();
        if let Some(ref mut s) = s {
            let _ = s
                .write_all(b"GET /v1/health HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .await;
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp).await;
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
            assert!(resp.contains("\"ok\":true"), "{resp}");
        }

        // 2. Unauthenticated /v1/sessions is rejected with 401
        if let Ok(mut s) = tokio::net::TcpStream::connect(addr).await {
            let _ = s
                .write_all(b"GET /v1/sessions HTTP/1.1\r\nHost: localhost\r\n\r\n")
                .await;
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp).await;
            assert!(resp.starts_with("HTTP/1.1 401 Unauthorized"), "{resp}");
        }

        // 3. Authenticated /v1/sessions returns 200 JSON array
        if let Ok(mut s) = tokio::net::TcpStream::connect(addr).await {
            let req = format!(
                "GET /v1/sessions HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n\r\n"
            );
            let _ = s.write_all(req.as_bytes()).await;
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp).await;
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
            assert!(resp.contains("\"sessions\":[]"), "{resp}");
        }

        server.abort();
    }

    #[tokio::test]
    async fn unix_ndjson_ping_and_list_sessions_work() {
        let dir = magi_model::scratch::Scratch::new("magi-gw", "unix");
        let sock = dir.join("gateway.sock");
        let Ok(listener) = magi_ipc::bind(&sock).await else {
            return;
        };
        let hub = hub::Hub::start(dir.to_path_buf());
        let state = unix::UnixState {
            runtime_root: dir.to_path_buf(),
            magi_bin: PathBuf::from("magi"),
            hub,
        };
        let server = tokio::spawn(async move { unix::serve(listener, state).await });

        if let Ok(stream) = magi_ipc::connect(&sock).await {
            let (r, mut w) = stream.into_split();
            let mut lines = BufReader::new(r).lines();
            let _ = w.write_all(b"{\"req\":1,\"command\":\"ping\"}\n").await;
            let first = lines.next_line().await.ok().flatten().unwrap_or_default();
            assert!(first.contains("\"pong\":true"), "{first}");
            assert!(first.contains("\"req\":1"), "{first}");

            let _ = w
                .write_all(b"{\"req\":2,\"command\":\"list_sessions\"}\n")
                .await;
            let second = lines.next_line().await.ok().flatten().unwrap_or_default();
            assert!(second.contains("\"sessions\":[]"), "{second}");
        }

        server.abort();
        magi_ipc::unbind(&sock);
    }
}
