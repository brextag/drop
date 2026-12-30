use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

use drop_core::fs_utils::{deduplicate_path, sanitize_rel_path};
use drop_core::protocol::{
    now_ms, DeviceKind, DevicePlatform, DropEvent, FileManifestItem, PeerInfo, PeerTransport,
    PrepareRequest, PrepareResponse, PROTOCOL_VERSION, WsClientMessage,
    WsServerMessage,
};
use drop_core::{DropConfig, DropEngine};
use futures_util::{SinkExt, StreamExt};
use tempfile::TempDir;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

fn make_test_config(id: &str, alias: &str, download_dir: PathBuf, auto_accept: bool) -> DropConfig {
    let mut cfg = DropConfig::with_defaults(id.into(), alias.into(), download_dir);
    cfg.auto_accept = auto_accept;
    cfg.bind_ip = Some("127.0.0.1".into());
    cfg.preferred_port = Some(0);
    cfg.enable_discovery = false;
    cfg
}

fn make_mobile_peer(id: &str, alias: &str, platform: DevicePlatform) -> PeerInfo {
    PeerInfo {
        id: id.into(),
        alias: alias.into(),
        platform,
        kind: DeviceKind::Mobile,
        ip: "127.0.0.1".into(),
        port: 0,
        transport: PeerTransport::WsClient,
        relay_host_id: None,
        relay_host_ip: None,
        relay_host_port: None,
        protocol_version: PROTOCOL_VERSION.into(),
        last_seen_ms: now_ms(),
    }
}

#[test]
fn sanitize_rel_path_security_matrix() {
    // Reject dangerous inputs
    let bad_paths = [
        "",
        "   ",
        "/etc/passwd",
        "\\windows\\system32\\cmd.exe",
        "\\\\server\\share\\file.txt",
        "C:\\Windows\\win.ini",
        "d:/secret.txt",
        "../outside.txt",
        "folder/../../outside.txt",
        "folder\\..\\..\\outside.txt",
        "bad\0name.txt",
        ".",
        "..",
    ];
    for path in bad_paths {
        assert!(
            sanitize_rel_path(path).is_err(),
            "Expected '{path}' to be rejected"
        );
    }

    // Valid nested path preserved cleanly
    assert_eq!(
        sanitize_rel_path("Photos/2026/beach.jpg").unwrap(),
        PathBuf::from("Photos").join("2026").join("beach.jpg")
    );
    // Windows backslash normalized
    assert_eq!(
        sanitize_rel_path("Docs\\Q4\\report.pdf").unwrap(),
        PathBuf::from("Docs").join("Q4").join("report.pdf")
    );
    // Windows reserved names escaped
    assert_eq!(sanitize_rel_path("CON.txt").unwrap(), PathBuf::from("_CON.txt"));
    assert_eq!(sanitize_rel_path("dir/NUL").unwrap(), PathBuf::from("dir").join("_NUL"));
    // Invalid Windows chars scrubbed
    assert_eq!(
        sanitize_rel_path("hello:world?.txt").unwrap(),
        PathBuf::from("hello_world_.txt")
    );
}

#[test]
fn deduplicate_path_appends_counter() {
    let dir = TempDir::new().unwrap();
    let first = dir.path().join("report.pdf");
    assert_eq!(deduplicate_path(&first), first);
    fs::write(&first, b"one").unwrap();

    let second = deduplicate_path(&first);
    assert_eq!(second, dir.path().join("report (1).pdf"));
    fs::write(&second, b"two").unwrap();

    let third = deduplicate_path(&first);
    assert_eq!(third, dir.path().join("report (2).pdf"));
}

#[tokio::test]
async fn desktop_to_desktop_file_and_nested_folder_transfer() {
    let src_dir = TempDir::new().unwrap();
    let dl_a = TempDir::new().unwrap();
    let dl_b = TempDir::new().unwrap();

    // Prepare single file + nested folder
    let single_file = src_dir.path().join("notes.txt");
    let single_content = b"Hello from Drop desktop A!".to_vec();
    fs::write(&single_file, &single_content).unwrap();

    let folder = src_dir.path().join("ProjectBundle");
    fs::create_dir_all(folder.join("assets/images")).unwrap();
    let nested_a = folder.join("README.md");
    let nested_b = folder.join("assets/images/logo.bin");
    let large_payload: Vec<u8> = (0..(256 * 1024)).map(|i| (i % 251) as u8).collect();
    fs::write(&nested_a, b"# Bundle\n").unwrap();
    fs::write(&nested_b, &large_payload).unwrap();

    let engine_a = DropEngine::start(make_test_config("desk-a", "Desk A", dl_a.path().into(), true))
        .await
        .unwrap();
    let engine_b = DropEngine::start(make_test_config("desk-b", "Desk B", dl_b.path().into(), true))
        .await
        .unwrap();

    let info_b = engine_b.local_info().await;
    engine_a
        .probe_and_add_peer(&info_b.ip, info_b.port)
        .await
        .unwrap();

    // First transfer
    engine_a
        .send_paths(&info_b.id, &[single_file.clone(), folder.clone()])
        .await
        .unwrap();

    assert_eq!(fs::read(dl_b.path().join("notes.txt")).unwrap(), single_content);
    assert_eq!(
        fs::read(dl_b.path().join("ProjectBundle/README.md")).unwrap(),
        b"# Bundle\n"
    );
    assert_eq!(
        fs::read(dl_b.path().join("ProjectBundle/assets/images/logo.bin")).unwrap(),
        large_payload
    );

    // Second transfer of same file should deduplicate cleanly without overwriting
    engine_a
        .send_paths(&info_b.id, &[single_file])
        .await
        .unwrap();
    assert_eq!(
        fs::read(dl_b.path().join("notes (1).txt")).unwrap(),
        single_content
    );

    engine_a.shutdown();
    engine_b.shutdown();
}

#[tokio::test]
async fn desktop_decline_and_invalid_token_rejected() {
    let src_dir = TempDir::new().unwrap();
    let dl_a = TempDir::new().unwrap();
    let dl_b = TempDir::new().unwrap();

    let file = src_dir.path().join("secret.txt");
    fs::write(&file, b"top secret").unwrap();

    let engine_a = DropEngine::start(make_test_config("desk-a2", "Desk A2", dl_a.path().into(), true))
        .await
        .unwrap();
    let engine_b = DropEngine::start(make_test_config("desk-b2", "Desk B2", dl_b.path().into(), false))
        .await
        .unwrap();

    let info_b = engine_b.local_info().await;
    engine_a
        .probe_and_add_peer(&info_b.ip, info_b.port)
        .await
        .unwrap();

    // Auto-decline on B when IncomingRequest fires
    let mut rx_b = engine_b.subscribe_events();
    let engine_b_clone = engine_b.clone();
    tokio::spawn(async move {
        while let Ok(ev) = rx_b.recv().await {
            if let DropEvent::IncomingRequest { request } = ev {
                engine_b_clone.respond_to_request(&request.request_id, false).await;
                break;
            }
        }
    });

    let err = engine_a.send_paths(&info_b.id, &[file]).await.unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("declined"),
        "Expected declined error, got: {err}"
    );
    assert!(!dl_b.path().join("secret.txt").exists());

    // Direct upload with invalid token must return 401/404
    let client = reqwest::Client::new();
    let resp = client
        .post(format!(
            "http://{}:{}/api/v1/upload?sessionId=fake&fileId=fake&token=badtoken",
            info_b.ip, info_b.port
        ))
        .body("malicious")
        .send()
        .await
        .unwrap();
    assert!(
        resp.status() == reqwest::StatusCode::UNAUTHORIZED
            || resp.status() == reqwest::StatusCode::NOT_FOUND
    );

    // Invalid token against a real session must return 401
    let mut rx_b2 = engine_b.subscribe_events();
    let engine_b_accept = engine_b.clone();
    tokio::spawn(async move {
        while let Ok(ev) = rx_b2.recv().await {
            if let DropEvent::IncomingRequest { request } = ev {
                engine_b_accept.respond_to_request(&request.request_id, true).await;
                break;
            }
        }
    });
    let prep: PrepareResponse = client
        .post(format!("http://{}:{}/api/v1/prepare", info_b.ip, info_b.port))
        .json(&PrepareRequest {
            sender: make_mobile_peer("m1", "Phone", DevicePlatform::Ios),
            target_peer_id: None,
            files: vec![FileManifestItem {
                id: "f1".into(),
                rel_path: "a.txt".into(),
                name: "a.txt".into(),
                size: 3,
                mime_type: "text/plain".into(),
                sha256: None,
            }],
            total_size: 3,
            has_folders: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(prep.accepted);

    let bad_upload = client
        .post(format!(
            "http://{}:{}/api/v1/upload?sessionId={}&fileId=f1&token=wrong",
            info_b.ip, info_b.port, prep.session_id
        ))
        .body("abc")
        .send()
        .await
        .unwrap();
    assert_eq!(bad_upload.status(), reqwest::StatusCode::UNAUTHORIZED);
    assert!(!dl_b.path().join("a.txt").exists());

    engine_a.shutdown();
    engine_b.shutdown();
}

#[tokio::test]
async fn websocket_mobile_reverse_pull_file_and_zip() {
    let src_dir = TempDir::new().unwrap();
    let dl_desk = TempDir::new().unwrap();

    let folder = src_dir.path().join("Vacation");
    fs::create_dir_all(folder.join("day1")).unwrap();
    fs::write(folder.join("summary.txt"), b"Sunny!").unwrap();
    fs::write(folder.join("day1/photo.dat"), b"0123456789abcdef").unwrap();

    let desktop = DropEngine::start(make_test_config("desk-m", "MacBook", dl_desk.path().into(), true))
        .await
        .unwrap();
    let info = desktop.local_info().await;

    // Simulate Expo Go mobile device registering over WebSocket
    let (mut ws, _) = connect_async(format!("ws://{}:{}/api/v1/ws", info.ip, info.port))
        .await
        .unwrap();
    let mobile = make_mobile_peer("iphone-1", "Sam's iPhone", DevicePlatform::Ios);
    ws.send(Message::Text(
        serde_json::to_string(&WsClientMessage::Register {
            peer: mobile.clone(),
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();

    // Expect Registered response
    let reg_msg = tokio::time::timeout(Duration::from_secs(3), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let parsed: WsServerMessage = serde_json::from_str(reg_msg.to_text().unwrap()).unwrap();
    assert!(matches!(parsed, WsServerMessage::Registered { .. }));

    // Desktop pushes folder offer to mobile
    desktop.send_paths(&mobile.id, &[folder]).await.unwrap();

    // Receive TransferOffer over WebSocket (skipping PeersUpdated)
    let offer = loop {
        let frame = tokio::time::timeout(Duration::from_secs(3), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let msg: WsServerMessage = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        if let WsServerMessage::TransferOffer { offer } = msg {
            break offer;
        }
    };
    assert!(offer.has_folders);
    assert_eq!(offer.files.len(), 2);

    // Accept offer
    ws.send(Message::Text(
        serde_json::to_string(&WsClientMessage::OfferResponse {
            offer_id: offer.offer_id.clone(),
            accepted: true,
            reason: None,
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();

    // Download single file
    let client = reqwest::Client::new();
    let summary_item = offer
        .files
        .iter()
        .find(|f| f.name == "summary.txt")
        .unwrap();
    let body = client
        .get(format!(
            "http://{}:{}/api/v1/offers/{}/files/{}?token={}",
            offer.host_ip, offer.host_port, offer.offer_id, summary_item.id, offer.token
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(&body[..], b"Sunny!");

    // Download folder as ZIP and verify contents
    let zip_bytes = client
        .get(format!(
            "http://{}:{}/api/v1/offers/{}/zip?token={}",
            offer.host_ip, offer.host_port, offer.offer_id, offer.token
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();

    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).unwrap();
    assert_eq!(archive.len(), 2);
    let mut photo_data = Vec::new();
    archive
        .by_name("Vacation/day1/photo.dat")
        .unwrap()
        .read_to_end(&mut photo_data)
        .unwrap();
    assert_eq!(photo_data, b"0123456789abcdef");

    // Mark offer complete -> desktop cleans up cached zip
    ws.send(Message::Text(
        serde_json::to_string(&WsClientMessage::OfferComplete {
            offer_id: offer.offer_id,
            success: true,
            error: None,
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    desktop.shutdown();
}

#[tokio::test]
async fn mobile_to_mobile_relay_via_desktop_cleans_temp_files() {
    let dl_desk = TempDir::new().unwrap();
    let relay_dir = TempDir::new().unwrap();
    let mut cfg = make_test_config("hub-1", "Drop Hub", dl_desk.path().into(), true);
    cfg.relay_dir = Some(relay_dir.path().to_path_buf());
    let hub = DropEngine::start(cfg).await.unwrap();
    let info = hub.local_info().await;

    let (mut ws_b, _) = connect_async(format!("ws://{}:{}/api/v1/ws", info.ip, info.port))
        .await
        .unwrap();
    let phone_a = make_mobile_peer("phone-a", "Pixel A", DevicePlatform::Android);
    let phone_b = make_mobile_peer("phone-b", "iPhone B", DevicePlatform::Ios);

    ws_b.send(Message::Text(
        serde_json::to_string(&WsClientMessage::Register {
            peer: phone_b.clone(),
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();
    let _ = ws_b.next().await;

    let client = reqwest::Client::new();
    let payload = b"Cross-mobile Wi-Fi payload via Drop relay!";
    let prep: PrepareResponse = client
        .post(format!("http://{}:{}/api/v1/relay/prepare", info.ip, info.port))
        .json(&PrepareRequest {
            sender: phone_a,
            target_peer_id: Some(phone_b.id.clone()),
            files: vec![FileManifestItem {
                id: "rel-f1".into(),
                rel_path: "msg.txt".into(),
                name: "msg.txt".into(),
                size: payload.len() as u64,
                mime_type: "text/plain".into(),
                sha256: None,
            }],
            total_size: payload.len() as u64,
            has_folders: false,
        })
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(prep.accepted);
    let offer_id = prep.offer_id.unwrap();

    // Phone A uploads to relay
    let up = client
        .post(format!(
            "http://{}:{}/api/v1/relay/upload?sessionId={}&fileId=rel-f1&token={}",
            info.ip, info.port, prep.session_id, prep.token
        ))
        .body(payload.to_vec())
        .send()
        .await
        .unwrap();
    assert!(up.status().is_success());

    // Phone B receives relay offer over WebSocket
    let offer = loop {
        let frame = tokio::time::timeout(Duration::from_secs(3), ws_b.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let msg: WsServerMessage = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        if let WsServerMessage::TransferOffer { offer } = msg {
            break offer;
        }
    };
    assert!(offer.is_relay);
    assert_eq!(offer.offer_id, offer_id);

    // Phone B downloads relayed file
    let downloaded = client
        .get(format!(
            "http://{}:{}/api/v1/offers/{}/files/rel-f1?token={}",
            offer.host_ip, offer.host_port, offer.offer_id, offer.token
        ))
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(&downloaded[..], payload);

    // Temp relay dir exists until complete, removed immediately after complete
    assert!(relay_dir.path().join(&offer_id).exists());
    ws_b.send(Message::Text(
        serde_json::to_string(&WsClientMessage::OfferComplete {
            offer_id: offer.offer_id,
            success: true,
            error: None,
        })
        .unwrap()
        .into(),
    ))
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!relay_dir.path().join(&offer_id).exists());

    hub.shutdown();
}

#[tokio::test]
async fn local_ipc_share_enforces_token() {
    let dl = TempDir::new().unwrap();
    let engine = DropEngine::start(make_test_config("ipc-1", "IPC Desk", dl.path().into(), true))
        .await
        .unwrap();
    let info = engine.local_info().await;
    let token = engine.local_ipc_token().await;
    let mut rx = engine.subscribe_events();

    let client = reqwest::Client::new();
    let url = format!("http://{}:{}/api/v1/local/share", info.ip, info.port);

    // Invalid token -> 401
    let bad = client
        .post(&url)
        .header("X-Drop-Local-Token", "wrong-token")
        .json(&serde_json::json!({ "paths": ["/tmp/demo.txt"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), reqwest::StatusCode::UNAUTHORIZED);

    // Valid token -> 200 and emits LocalShareRequested
    let ok = client
        .post(&url)
        .header("X-Drop-Local-Token", &token)
        .json(&serde_json::json!({ "paths": ["/tmp/demo.txt", "/tmp/my-folder"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), reqwest::StatusCode::OK);

    let ev = tokio::time::timeout(Duration::from_secs(2), rx.recv())
        .await
        .unwrap()
        .unwrap();
    match ev {
        DropEvent::LocalShareRequested { paths } => {
            assert_eq!(paths, vec!["/tmp/demo.txt", "/tmp/my-folder"]);
        }
        other => panic!("Expected LocalShareRequested, got {other:?}"),
    }

    engine.shutdown();
}
