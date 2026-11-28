//! End-to-end integration tests wiring a real `magi-host` session through `magi-gateway`.

use magi_gateway::{Config, ensure_token, serve};
use magi_host::catalog::{Catalog, Unattended};
use magi_host::session::Session;
use magi_proto::SessionId;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn real_host_session_bridges_over_unix_ndjson_and_http_rest() {
    let dir = magi_model::scratch::Scratch::new("magi-gw-e2e", "bridge");
    let workspace = dir.join("workspace");
    let _ = std::fs::create_dir_all(workspace.join("src"));
    let _ = std::fs::write(workspace.join("src/hello.rs"), "fn main() {}");

    let runtime = dir.join("run");
    let host_sock = runtime.join("repo/s1.host");
    let host_listener = match magi_ipc::bind(&host_sock).await {
        Ok(listener) => listener,
        Err(why) => panic!("bind host socket {}: {why}", host_sock.display()),
    };
    let mut catalog = Catalog::empty();
    catalog.cwd = workspace.clone();
    catalog.unattended = Unattended::JudgeThenPark;
    catalog.commands = vec![("goal".into(), "Run a goal loop".into())];
    let session = Session::recorded(SessionId::new("run-e2e"), Vec::new());
    let host_task = tokio::spawn(async move {
        let _ = magi_host::serve_catalog(host_listener, session, None, catalog).await;
    });

    // Pick a free ephemeral TCP port by binding and dropping a temporary listener.
    let probe = tokio::net::TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
        .await
        .ok();
    let Some(probe) = probe else {
        panic!("bind ephemeral port");
    };
    let port = probe.local_addr().map_or(0, |a| a.port());
    drop(probe);

    let gw_sock = runtime.join("gateway.sock");
    let token_path = runtime.join("gateway.token");
    let token = ensure_token(&token_path).unwrap_or_default();
    let cfg = Config {
        bind: Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)),
        unix: Some(gw_sock.clone()),
        token_file: token_path,
        allow_origins: Vec::new(),
        magi_bin: PathBuf::from("magi"),
        runtime_root: runtime,
    };
    let gw_task = tokio::spawn(async move {
        let _ = serve(cfg).await;
    });

    // Wait for gateway Unix socket to come up.
    for _ in 0..40 {
        if magi_ipc::connect(&gw_sock).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // 1. Unix NDJSON: list_sessions discovers the real host with enriched Inspect fields.
    let Ok(stream) = magi_ipc::connect(&gw_sock).await else {
        panic!("connect gateway unix");
    };
    let (r, mut w) = stream.into_split();
    let mut lines = BufReader::new(r).lines();
    let _ = w
        .write_all(b"{\"req\":1,\"command\":\"list_sessions\"}\n")
        .await;
    let listed = lines.next_line().await.ok().flatten().unwrap_or_default();
    let parsed: serde_json::Value = serde_json::from_str(&listed).unwrap_or_default();
    assert_eq!(parsed["ok"], true, "{listed}");
    let sessions = parsed["sessions"].as_array().cloned().unwrap_or_default();
    assert_eq!(sessions.len(), 1, "{listed}");
    assert_eq!(
        sessions.first().and_then(|s| s["session_id"].as_str()),
        Some("run-e2e")
    );
    assert_eq!(
        sessions.first().and_then(|s| s["unattended"].as_str()),
        Some("judge")
    );
    // Hub watcher uses key=None, so approvers must stay 0!
    assert_eq!(
        sessions.first().and_then(|s| s["approvers"].as_u64()),
        Some(0)
    );

    // 2. HTTP REST: GET /v1/sessions/run-e2e returns inspect + session_meta (commands, cwd).
    let http_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    if let Ok(mut s) = tokio::net::TcpStream::connect(http_addr).await {
        let req = format!(
            "GET /v1/sessions/run-e2e HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n\r\n"
        );
        let _ = s.write_all(req.as_bytes()).await;
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp).await;
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains("\"goal\""), "{resp}");
        assert!(resp.contains("Run a goal loop"), "{resp}");
    } else {
        panic!("connect gateway http");
    }

    // 3. HTTP REST: GET /v1/sessions/run-e2e/files?q=hello returns workspace files.
    if let Ok(mut s) = tokio::net::TcpStream::connect(http_addr).await {
        let req = format!(
            "GET /v1/sessions/run-e2e/files?q=hello HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {token}\r\n\r\n"
        );
        let _ = s.write_all(req.as_bytes()).await;
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp).await;
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains("src/hello.rs"), "{resp}");
    } else {
        panic!("connect gateway http files");
    }

    // 4. Unix NDJSON bidirectional attach: send SetMode -> receive ModeChanged!
    let _ = w
        .write_all(b"{\"req\":2,\"command\":\"attach\",\"id\":\"run-e2e\",\"from_cursor\":0}\n")
        .await;
    let ack = lines.next_line().await.ok().flatten().unwrap_or_default();
    assert!(ack.contains("\"attached\""), "{ack}");
    let snap = lines.next_line().await.ok().flatten().unwrap_or_default();
    assert!(snap.contains("\"session_snapshot\""), "{snap}");
    let _ = w
        .write_all(b"{\"command\":\"set_mode\",\"mode\":\"edits\"}\n")
        .await;
    let changed = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
        .unwrap_or_default();
    assert!(changed.contains("\"mode_changed\""), "{changed}");
    assert!(changed.contains("\"edits\""), "{changed}");

    gw_task.abort();
    host_task.abort();
    magi_ipc::unbind(&gw_sock);
    magi_ipc::unbind(&host_sock);
}
