use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::Body;
use sha2::{Digest, Sha256};
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, Mutex};
use uuid::Uuid;

use crate::fs_utils::collect_paths_manifest;
use crate::protocol::{
    now_ms, DropError, DropResult, PeerInfo, PeerTransport, PrepareRequest, PrepareResponse,
    TransferDirection, TransferOffer, TransferProgressEvent, TransferStatus, WsServerMessage,
};
use crate::transfer::{generate_token, OutgoingOffer, SharedState};

const PARALLEL_UPLOADS: usize = 3;

pub async fn send_paths_to_peer(
    state: SharedState,
    peer_id: &str,
    paths: &[PathBuf],
) -> DropResult<String> {
    let peer = state
        .peers
        .read()
        .await
        .get(peer_id)
        .cloned()
        .ok_or_else(|| DropError::PeerNotFound(peer_id.to_string()))?;

    let (staged, manifest, total_size, has_folders) = collect_paths_manifest(paths)?;

    match peer.transport {
        PeerTransport::DirectHttp => {
            send_to_desktop_peer(state, peer, staged, manifest, total_size, has_folders).await
        }
        PeerTransport::WsClient => {
            send_to_ws_peer(state, peer, staged, manifest, total_size, has_folders).await
        }
        PeerTransport::Relay => {
            let relay_ip = peer
                .relay_host_ip
                .clone()
                .ok_or_else(|| DropError::Network("Missing relay host IP".into()))?;
            let relay_port = peer
                .relay_host_port
                .ok_or_else(|| DropError::Network("Missing relay host port".into()))?;
            send_via_relay_desktop(
                state,
                peer,
                relay_ip,
                relay_port,
                staged,
                manifest,
                total_size,
                has_folders,
            )
            .await
        }
    }
}

async fn send_to_desktop_peer(
    state: SharedState,
    peer: PeerInfo,
    staged: Vec<crate::fs_utils::StagedFile>,
    manifest: Vec<crate::protocol::FileManifestItem>,
    total_size: u64,
    has_folders: bool,
) -> DropResult<String> {
    let transfer_id = Uuid::new_v4().to_string();
    let base_url = format!("http://{}:{}", peer.ip, peer.port);
    let sender = state.local_peer_info().await;

    state.emit_progress(TransferProgressEvent {
        transfer_id: transfer_id.clone(),
        session_id: String::new(),
        direction: TransferDirection::Send,
        peer_id: peer.id.clone(),
        peer_alias: peer.alias.clone(),
        bytes_transferred: 0,
        total_bytes: total_size,
        speed_bytes_per_sec: 0.0,
        files_completed: 0,
        total_files: manifest.len(),
        current_file: manifest.first().map(|f| f.name.clone()),
        status: TransferStatus::WaitingApproval,
        error: None,
        saved_paths: Vec::new(),
        timestamp_ms: now_ms(),
    });

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| DropError::Network(e.to_string()))?;

    let prepare_req = PrepareRequest {
        sender,
        target_peer_id: None,
        files: manifest.clone(),
        total_size,
        has_folders,
    };

    let resp = client
        .post(format!("{base_url}/api/v1/prepare"))
        .json(&prepare_req)
        .send()
        .await
        .map_err(|e| DropError::Network(format!("Prepare failed: {e}")))?;

    if resp.status() == reqwest::StatusCode::FORBIDDEN {
        state.emit_progress(TransferProgressEvent {
            transfer_id: transfer_id.clone(),
            session_id: String::new(),
            direction: TransferDirection::Send,
            peer_id: peer.id,
            peer_alias: peer.alias,
            bytes_transferred: 0,
            total_bytes: total_size,
            speed_bytes_per_sec: 0.0,
            files_completed: 0,
            total_files: manifest.len(),
            current_file: None,
            status: TransferStatus::Declined,
            error: Some("Declined by recipient".into()),
            saved_paths: Vec::new(),
            timestamp_ms: now_ms(),
        });
        return Err(DropError::Declined("Declined by recipient".into()));
    }

    if !resp.status().is_success() {
        let msg = resp.text().await.unwrap_or_default();
        return Err(DropError::Network(format!("Prepare rejected: {msg}")));
    }

    let prep: PrepareResponse = resp
        .json()
        .await
        .map_err(|e| DropError::Protocol(format!("Invalid prepare response: {e}")))?;

    if !prep.accepted {
        return Err(DropError::Declined(
            prep.reason.unwrap_or_else(|| "Declined".into()),
        ));
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    state
        .register_cancellation(transfer_id.clone(), cancel_flag.clone())
        .await;
    let total_bytes_sent = Arc::new(AtomicU64::new(0));
    let completed_count = Arc::new(AtomicU64::new(0));
    let last_emit = Arc::new(Mutex::new(Instant::now()));
    let started_at = Instant::now();
    let total_files = staged.len();

    let upload_url_base = format!("{base_url}/api/v1/upload");

    let results = futures_util::stream::iter(staged.into_iter().map(|file| {
        let client = client.clone();
        let state = state.clone();
        let upload_url_base = upload_url_base.clone();
        let session_id = prep.session_id.clone();
        let token = prep.token.clone();
        let transfer_id = transfer_id.clone();
        let peer_id = peer.id.clone();
        let peer_alias = peer.alias.clone();
        let cancel_flag = cancel_flag.clone();
        let total_bytes_sent = total_bytes_sent.clone();
        let completed_count = completed_count.clone();
        let last_emit = last_emit.clone();

        async move {
            if cancel_flag.load(Ordering::SeqCst) {
                return Err(DropError::Cancelled);
            }

            // Compute SHA-256 while streaming? For LAN speed and exact integrity header verification,
            // compute SHA-256 quickly in a blocking read pass or stream raw and compare returned sha256!
            // Streaming once + verifying returned sha256 is 2x faster on large SSD reads.
            let mut src_for_stream = File::open(&file.abs_path).await?;
            let (tx, rx) = mpsc::channel::<Result<Vec<u8>, std::io::Error>>(16);

            let hash_handle = tokio::spawn(async move {
                let mut hasher = Sha256::new();
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    match src_for_stream.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            hasher.update(&buf[..n]);
                            if tx.send(Ok(buf[..n].to_vec())).await.is_err() {
                                return Err(DropError::Cancelled);
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Err(e)).await;
                            return Err(DropError::Network("Source file read failed".into()));
                        }
                    }
                }
                Ok(hex::encode(hasher.finalize()))
            });

            let t_bytes = total_bytes_sent.clone();
            let c_count = completed_count.clone();
            let l_emit = last_emit.clone();
            let st = state.clone();
            let tid = transfer_id.clone();
            let sid = session_id.clone();
            let pid = peer_id.clone();
            let palias = peer_alias.clone();
            let fname = file.name.clone();
            let cflag = cancel_flag.clone();

            let stream = futures_util::stream::unfold(rx, move |mut rx| {
                let t_bytes = t_bytes.clone();
                let c_count = c_count.clone();
                let l_emit = l_emit.clone();
                let st = st.clone();
                let tid = tid.clone();
                let sid = sid.clone();
                let pid = pid.clone();
                let palias = palias.clone();
                let fname = fname.clone();
                let cflag = cflag.clone();
                async move {
                    if cflag.load(Ordering::SeqCst) {
                        return Some((
                            Err(std::io::Error::new(
                                std::io::ErrorKind::Interrupted,
                                "cancelled",
                            )),
                            rx,
                        ));
                    }
                    let chunk = rx.recv().await?;
                    if let Ok(ref data) = chunk {
                        let sent = t_bytes.fetch_add(data.len() as u64, Ordering::Relaxed)
                            + data.len() as u64;
                        let mut guard = l_emit.lock().await;
                        if guard.elapsed() >= Duration::from_millis(100) {
                            let elapsed = started_at.elapsed().as_secs_f64().max(0.001);
                            st.emit_progress(TransferProgressEvent {
                                transfer_id: tid,
                                session_id: sid,
                                direction: TransferDirection::Send,
                                peer_id: pid,
                                peer_alias: palias,
                                bytes_transferred: sent,
                                total_bytes: total_size,
                                speed_bytes_per_sec: sent as f64 / elapsed,
                                files_completed: c_count.load(Ordering::Relaxed) as usize,
                                total_files,
                                current_file: Some(fname),
                                status: TransferStatus::Transferring,
                                error: None,
                                saved_paths: Vec::new(),
                                timestamp_ms: now_ms(),
                            });
                            *guard = Instant::now();
                        }
                    }
                    Some((chunk, rx))
                }
            });

            let resp = client
                .post(&upload_url_base)
                .query(&[
                    ("sessionId", session_id.as_str()),
                    ("fileId", file.id.as_str()),
                    ("token", token.as_str()),
                ])
                .header("Content-Type", file.mime_type.as_str())
                .body(Body::wrap_stream(stream))
                .send()
                .await
                .map_err(|e| {
                    if cancel_flag.load(Ordering::SeqCst) {
                        DropError::Cancelled
                    } else {
                        DropError::Network(format!("Upload failed for {}: {e}", file.name))
                    }
                })?;

            let local_sha = hash_handle
                .await
                .map_err(|e| DropError::Network(e.to_string()))??;

            if !resp.status().is_success() {
                let text = resp.text().await.unwrap_or_default();
                return Err(DropError::Network(format!(
                    "Upload rejected for {}: {text}",
                    file.name
                )));
            }

            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(remote_sha) = json.get("sha256").and_then(|v| v.as_str()) {
                    if !remote_sha.eq_ignore_ascii_case(&local_sha) {
                        return Err(DropError::IntegrityMismatch(format!(
                            "Checksum mismatch on {}",
                            file.name
                        )));
                    }
                }
            }

            let done = completed_count.fetch_add(1, Ordering::Relaxed) + 1;
            let sent = total_bytes_sent.load(Ordering::Relaxed);
            let elapsed = started_at.elapsed().as_secs_f64().max(0.001);
            state.emit_progress(TransferProgressEvent {
                transfer_id,
                session_id,
                direction: TransferDirection::Send,
                peer_id,
                peer_alias,
                bytes_transferred: sent,
                total_bytes: total_size,
                speed_bytes_per_sec: sent as f64 / elapsed,
                files_completed: done as usize,
                total_files,
                current_file: Some(file.name),
                status: TransferStatus::Transferring,
                error: None,
                saved_paths: Vec::new(),
                timestamp_ms: now_ms(),
            });

            Ok::<(), DropError>(())
        }
    }))
    .buffer_unordered(PARALLEL_UPLOADS)
    .collect::<Vec<_>>()
    .await;

    state.unregister_cancellation(&transfer_id).await;

    let first_err = results.into_iter().find_map(|r| r.err());
    if let Some(err) = first_err {
        let status = if matches!(err, DropError::Cancelled) {
            TransferStatus::Cancelled
        } else {
            TransferStatus::Failed
        };
        state.emit_progress(TransferProgressEvent {
            transfer_id: transfer_id.clone(),
            session_id: prep.session_id,
            direction: TransferDirection::Send,
            peer_id: peer.id,
            peer_alias: peer.alias,
            bytes_transferred: total_bytes_sent.load(Ordering::Relaxed),
            total_bytes: total_size,
            speed_bytes_per_sec: 0.0,
            files_completed: completed_count.load(Ordering::Relaxed) as usize,
            total_files,
            current_file: None,
            status,
            error: Some(err.to_string()),
            saved_paths: Vec::new(),
            timestamp_ms: now_ms(),
        });
        return Err(err);
    }

    let elapsed = started_at.elapsed().as_secs_f64().max(0.001);
    let sent = total_bytes_sent.load(Ordering::Relaxed);
    state.emit_progress(TransferProgressEvent {
        transfer_id: transfer_id.clone(),
        session_id: prep.session_id,
        direction: TransferDirection::Send,
        peer_id: peer.id,
        peer_alias: peer.alias,
        bytes_transferred: sent,
        total_bytes: total_size,
        speed_bytes_per_sec: sent as f64 / elapsed,
        files_completed: total_files,
        total_files,
        current_file: None,
        status: TransferStatus::Completed,
        error: None,
        saved_paths: Vec::new(),
        timestamp_ms: now_ms(),
    });

    Ok(transfer_id)
}

async fn send_to_ws_peer(
    state: SharedState,
    peer: PeerInfo,
    staged: Vec<crate::fs_utils::StagedFile>,
    manifest: Vec<crate::protocol::FileManifestItem>,
    total_size: u64,
    has_folders: bool,
) -> DropResult<String> {
    let ws_tx = state
        .ws_clients
        .read()
        .await
        .get(&peer.id)
        .cloned()
        .ok_or_else(|| DropError::PeerNotFound("Mobile device disconnected".into()))?;

    let offer_id = Uuid::new_v4().to_string();
    let session_id = offer_id.clone();
    let transfer_id = Uuid::new_v4().to_string();
    let token = generate_token();
    let host_ip = state.local_ip.read().await.clone();
    let host_port = *state.port.read().await;
    let sender = state.local_peer_info().await;

    let files_map: HashMap<String, _> = staged
        .into_iter()
        .map(|f| (f.id.clone(), f))
        .collect();

    let offer_record = OutgoingOffer {
        offer_id: offer_id.clone(),
        session_id: session_id.clone(),
        transfer_id: transfer_id.clone(),
        token: token.clone(),
        sender: sender.clone(),
        target_peer_id: peer.id.clone(),
        target_peer_alias: peer.alias.clone(),
        files: files_map,
        manifest: manifest.clone(),
        downloaded_files: HashSet::new(),
        bytes_sent: 0,
        total_bytes: total_size,
        has_folders,
        started_at: Instant::now(),
        is_relay: false,
        relay_dir: None,
        cached_zip_path: None,
        accepted: false,
        created_at_ms: now_ms(),
    };

    state
        .outgoing_offers
        .lock()
        .await
        .insert(offer_id.clone(), offer_record);

    let ws_offer = TransferOffer {
        offer_id,
        session_id: session_id.clone(),
        token,
        sender,
        host_ip,
        host_port,
        files: manifest.clone(),
        total_size,
        has_folders,
        is_relay: false,
    };

    ws_tx
        .send(WsServerMessage::TransferOffer { offer: ws_offer })
        .map_err(|_| DropError::Network("Failed to push offer to mobile device".into()))?;

    state.emit_progress(TransferProgressEvent {
        transfer_id: transfer_id.clone(),
        session_id,
        direction: TransferDirection::Send,
        peer_id: peer.id,
        peer_alias: peer.alias,
        bytes_transferred: 0,
        total_bytes: total_size,
        speed_bytes_per_sec: 0.0,
        files_completed: 0,
        total_files: manifest.len(),
        current_file: manifest.first().map(|f| f.name.clone()),
        status: TransferStatus::WaitingApproval,
        error: None,
        saved_paths: Vec::new(),
        timestamp_ms: now_ms(),
    });

    Ok(transfer_id)
}

#[allow(clippy::too_many_arguments)]
async fn send_via_relay_desktop(
    state: SharedState,
    peer: PeerInfo,
    relay_ip: String,
    relay_port: u16,
    staged: Vec<crate::fs_utils::StagedFile>,
    manifest: Vec<crate::protocol::FileManifestItem>,
    total_size: u64,
    has_folders: bool,
) -> DropResult<String> {
    let transfer_id = Uuid::new_v4().to_string();
    let base_url = format!("http://{relay_ip}:{relay_port}");
    let sender = state.local_peer_info().await;

    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .build()
        .map_err(|e| DropError::Network(e.to_string()))?;

    let resp = client
        .post(format!("{base_url}/api/v1/relay/prepare"))
        .json(&PrepareRequest {
            sender,
            target_peer_id: Some(peer.id.clone()),
            files: manifest.clone(),
            total_size,
            has_folders,
        })
        .send()
        .await
        .map_err(|e| DropError::Network(format!("Relay prepare failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(DropError::Network(format!(
            "Relay prepare rejected: {}",
            resp.text().await.unwrap_or_default()
        )));
    }
    let prep: PrepareResponse = resp
        .json()
        .await
        .map_err(|e| DropError::Protocol(e.to_string()))?;

    for file in staged {
        let mut src = File::open(&file.abs_path).await?;
        let mut bytes = Vec::new();
        src.read_to_end(&mut bytes).await?;
        let upload_resp = client
            .post(format!("{base_url}/api/v1/relay/upload"))
            .query(&[
                ("sessionId", prep.session_id.as_str()),
                ("fileId", file.id.as_str()),
                ("token", prep.token.as_str()),
            ])
            .header("Content-Type", file.mime_type.as_str())
            .body(bytes)
            .send()
            .await
            .map_err(|e| DropError::Network(format!("Relay upload failed: {e}")))?;
        if !upload_resp.status().is_success() {
            return Err(DropError::Network(format!(
                "Relay upload error: {}",
                upload_resp.text().await.unwrap_or_default()
            )));
        }
    }

    state.emit_progress(TransferProgressEvent {
        transfer_id: transfer_id.clone(),
        session_id: prep.session_id,
        direction: TransferDirection::Send,
        peer_id: peer.id,
        peer_alias: peer.alias,
        bytes_transferred: total_size,
        total_bytes: total_size,
        speed_bytes_per_sec: 0.0,
        files_completed: manifest.len(),
        total_files: manifest.len(),
        current_file: None,
        status: TransferStatus::Completed,
        error: None,
        saved_paths: Vec::new(),
        timestamp_ms: now_ms(),
    });

    Ok(transfer_id)
}
