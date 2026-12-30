use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tower_http::cors::CorsLayer;
use tracing::{info, warn};
use uuid::Uuid;

use crate::fs_utils::{build_zip_archive, deduplicate_path, resolve_inside_dir, StagedFile};
use crate::network::is_loopback_ip;
use crate::protocol::{
    now_ms, DropEvent, IncomingRequestEvent, InfoResponse, PeerInfo, PeerTransport,
    PrepareRequest, PrepareResponse, TransferDirection, TransferOffer, TransferProgressEvent,
    TransferStatus, WsClientMessage, WsServerMessage,
};
use crate::transfer::{cleanup_offer_artifacts, generate_token, IncomingSession, OutgoingOffer, SharedState};

const APPROVAL_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadQuery {
    pub session_id: String,
    pub file_id: String,
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct TokenQuery {
    pub token: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelRequest {
    pub session_id: String,
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct LocalShareRequest {
    pub paths: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct OkResponse {
    pub ok: bool,
}

pub fn build_router(state: SharedState) -> Router {
    let upload_routes = Router::new()
        .route("/api/v1/upload", post(handle_upload))
        .route("/api/v1/relay/upload", post(handle_relay_upload))
        .layer(DefaultBodyLimit::disable());

    Router::new()
        .route("/api/v1/info", get(handle_info))
        .route("/api/v1/peers", get(handle_peers))
        .route("/api/v1/ws", get(handle_ws))
        .route("/api/v1/prepare", post(handle_prepare))
        .route("/api/v1/relay/prepare", post(handle_relay_prepare))
        .route("/api/v1/cancel", post(handle_cancel))
        .route(
            "/api/v1/offers/{offer_id}/files/{file_id}",
            get(handle_download_offer_file),
        )
        .route("/api/v1/offers/{offer_id}/zip", get(handle_download_offer_zip))
        .route("/api/v1/local/share", post(handle_local_share))
        .merge(upload_routes)
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn handle_info(State(state): State<SharedState>) -> Json<InfoResponse> {
    Json(state.local_info().await)
}

async fn handle_peers(State(state): State<SharedState>) -> Json<Vec<PeerInfo>> {
    Json(state.list_peers().await)
}

async fn handle_ws(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<SharedState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| run_ws_session(socket, addr, state))
}

async fn run_ws_session(socket: WebSocket, remote_addr: SocketAddr, state: SharedState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<WsServerMessage>();

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if let Ok(text) = serde_json::to_string(&msg) {
                if ws_tx.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    let mut registered_peer_id: Option<String> = None;

    while let Some(Ok(frame)) = ws_rx.next().await {
        let Message::Text(text) = frame else {
            if matches!(frame, Message::Close(_)) {
                break;
            }
            continue;
        };

        let Ok(msg) = serde_json::from_str::<WsClientMessage>(&text) else {
            continue;
        };

        match msg {
            WsClientMessage::Register { mut peer } => {
                // Record actual socket IP so LAN routing is always accurate
                if peer.ip.is_empty() || peer.ip == "0.0.0.0" {
                    peer.ip = remote_addr.ip().to_string();
                }
                let host = state.local_info().await;
                peer.transport = PeerTransport::WsClient;
                peer.relay_host_id = Some(host.id.clone());
                peer.relay_host_ip = Some(host.ip.clone());
                peer.relay_host_port = Some(host.port);
                peer.last_seen_ms = now_ms();

                let peer_id = peer.id.clone();
                registered_peer_id = Some(peer_id.clone());

                let peers: Vec<PeerInfo> = state
                    .list_peers()
                    .await
                    .into_iter()
                    .filter(|p| p.id != peer_id)
                    .collect();
                let _ = out_tx.send(WsServerMessage::Registered { host, peers });

                state
                    .ws_clients
                    .write()
                    .await
                    .insert(peer_id.clone(), out_tx.clone());
                state.upsert_peer(peer).await;
                info!("WebSocket mobile peer registered: {peer_id} ({})", remote_addr.ip());
            }
            WsClientMessage::Ping => {
                if let Some(pid) = &registered_peer_id {
                    if let Some(p) = state.peers.write().await.get_mut(pid) {
                        p.last_seen_ms = now_ms();
                    }
                }
                let _ = out_tx.send(WsServerMessage::Pong);
            }
            WsClientMessage::OfferResponse {
                offer_id,
                accepted,
                reason,
            } => {
                let event = {
                    let mut offers = state.outgoing_offers.lock().await;
                    if accepted {
                        offers.get_mut(&offer_id).map(|o| {
                            o.accepted = true;
                            TransferProgressEvent {
                                transfer_id: o.transfer_id.clone(),
                                session_id: o.session_id.clone(),
                                direction: if o.is_relay {
                                    TransferDirection::Relay
                                } else {
                                    TransferDirection::Send
                                },
                                peer_id: o.target_peer_id.clone(),
                                peer_alias: o.target_peer_alias.clone(),
                                bytes_transferred: o.bytes_sent,
                                total_bytes: o.total_bytes,
                                speed_bytes_per_sec: 0.0,
                                files_completed: o.downloaded_files.len(),
                                total_files: o.manifest.len(),
                                current_file: o.manifest.first().map(|f| f.name.clone()),
                                status: TransferStatus::Transferring,
                                error: None,
                                saved_paths: Vec::new(),
                                timestamp_ms: now_ms(),
                            }
                        })
                    } else {
                        offers.remove(&offer_id).map(|o| {
                            cleanup_offer_artifacts(&o);
                            TransferProgressEvent {
                                transfer_id: o.transfer_id,
                                session_id: o.session_id,
                                direction: if o.is_relay {
                                    TransferDirection::Relay
                                } else {
                                    TransferDirection::Send
                                },
                                peer_id: o.target_peer_id,
                                peer_alias: o.target_peer_alias,
                                bytes_transferred: 0,
                                total_bytes: o.total_bytes,
                                speed_bytes_per_sec: 0.0,
                                files_completed: 0,
                                total_files: o.manifest.len(),
                                current_file: None,
                                status: TransferStatus::Declined,
                                error: reason.clone(),
                                saved_paths: Vec::new(),
                                timestamp_ms: now_ms(),
                            }
                        })
                    }
                };
                if let Some(ev) = event {
                    state.emit_progress(ev);
                }
            }
            WsClientMessage::OfferProgress {
                offer_id,
                bytes_transferred,
                total_bytes,
                files_completed,
                total_files,
                current_file,
            } => {
                let event = {
                    let offers = state.outgoing_offers.lock().await;
                    offers.get(&offer_id).map(|o| {
                        let elapsed = o.started_at.elapsed().as_secs_f64().max(0.001);
                        let effective_bytes = bytes_transferred.max(o.bytes_sent);
                        TransferProgressEvent {
                            transfer_id: o.transfer_id.clone(),
                            session_id: o.session_id.clone(),
                            direction: if o.is_relay {
                                TransferDirection::Relay
                            } else {
                                TransferDirection::Send
                            },
                            peer_id: o.target_peer_id.clone(),
                            peer_alias: o.target_peer_alias.clone(),
                            bytes_transferred: effective_bytes,
                            total_bytes: total_bytes.max(o.total_bytes),
                            speed_bytes_per_sec: effective_bytes as f64 / elapsed,
                            files_completed,
                            total_files,
                            current_file,
                            status: TransferStatus::Transferring,
                            error: None,
                            saved_paths: Vec::new(),
                            timestamp_ms: now_ms(),
                        }
                    })
                };
                if let Some(ev) = event {
                    state.emit_progress(ev);
                }
            }
            WsClientMessage::OfferComplete {
                offer_id,
                success,
                error,
            } => {
                let removed = state.outgoing_offers.lock().await.remove(&offer_id);
                if let Some(offer) = removed {
                    cleanup_offer_artifacts(&offer);
                    let elapsed = offer.started_at.elapsed().as_secs_f64().max(0.001);
                    state.emit_progress(TransferProgressEvent {
                        transfer_id: offer.transfer_id,
                        session_id: offer.session_id,
                        direction: if offer.is_relay {
                            TransferDirection::Relay
                        } else {
                            TransferDirection::Send
                        },
                        peer_id: offer.target_peer_id,
                        peer_alias: offer.target_peer_alias,
                        bytes_transferred: if success {
                            offer.total_bytes
                        } else {
                            offer.bytes_sent
                        },
                        total_bytes: offer.total_bytes,
                        speed_bytes_per_sec: if success {
                            offer.total_bytes as f64 / elapsed
                        } else {
                            0.0
                        },
                        files_completed: if success {
                            offer.manifest.len()
                        } else {
                            offer.downloaded_files.len()
                        },
                        total_files: offer.manifest.len(),
                        current_file: None,
                        status: if success {
                            TransferStatus::Completed
                        } else {
                            TransferStatus::Failed
                        },
                        error,
                        saved_paths: Vec::new(),
                        timestamp_ms: now_ms(),
                    });
                }
            }
        }
    }

    if let Some(pid) = registered_peer_id {
        state.ws_clients.write().await.remove(&pid);
        state.remove_peer(&pid).await;
        info!("WebSocket mobile peer disconnected: {pid}");
    }
    writer.abort();
}

async fn handle_prepare(
    State(state): State<SharedState>,
    Json(req): Json<PrepareRequest>,
) -> Response {
    if req.files.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "File manifest cannot be empty" })),
        )
            .into_response();
    }

    let auto_accept = state.settings.read().await.auto_accept;
    let session_id = Uuid::new_v4().to_string();
    let transfer_id = Uuid::new_v4().to_string();
    let request_id = session_id.clone();

    let accepted = if auto_accept {
        true
    } else {
        let (tx, rx) = oneshot::channel();
        state
            .pending_approvals
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let _ = state.event_tx.send(DropEvent::IncomingRequest {
            request: IncomingRequestEvent {
                request_id: request_id.clone(),
                session_id: session_id.clone(),
                sender: req.sender.clone(),
                files: req.files.clone(),
                total_size: req.total_size,
                has_folders: req.has_folders,
                timestamp_ms: now_ms(),
            },
        });

        match tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), rx).await {
            Ok(Ok(decision)) => decision,
            _ => {
                state.pending_approvals.lock().await.remove(&request_id);
                false
            }
        }
    };

    if !accepted {
        state.emit_progress(TransferProgressEvent {
            transfer_id,
            session_id: session_id.clone(),
            direction: TransferDirection::Receive,
            peer_id: req.sender.id,
            peer_alias: req.sender.alias,
            bytes_transferred: 0,
            total_bytes: req.total_size,
            speed_bytes_per_sec: 0.0,
            files_completed: 0,
            total_files: req.files.len(),
            current_file: None,
            status: TransferStatus::Declined,
            error: Some("Declined by recipient".into()),
            saved_paths: Vec::new(),
            timestamp_ms: now_ms(),
        });
        return (
            StatusCode::FORBIDDEN,
            Json(PrepareResponse {
                session_id,
                accepted: false,
                token: String::new(),
                reason: Some("Declined by recipient".into()),
                offer_id: None,
            }),
        )
            .into_response();
    }

    let token = generate_token();
    let files_map: HashMap<String, _> = req
        .files
        .iter()
        .cloned()
        .map(|f| (f.id.clone(), f))
        .collect();
    let total_bytes: u64 = if req.total_size > 0 {
        req.total_size
    } else {
        req.files.iter().map(|f| f.size).sum()
    };

    let session = IncomingSession {
        session_id: session_id.clone(),
        transfer_id: transfer_id.clone(),
        token: token.clone(),
        sender: req.sender.clone(),
        files: files_map,
        completed_files: HashSet::new(),
        saved_paths: Vec::new(),
        bytes_received: 0,
        total_bytes,
        started_at: Instant::now(),
        cancelled: Arc::new(AtomicBool::new(false)),
        accepted: true,
    };

    state
        .incoming_sessions
        .lock()
        .await
        .insert(session_id.clone(), session);

    state.emit_progress(TransferProgressEvent {
        transfer_id,
        session_id: session_id.clone(),
        direction: TransferDirection::Receive,
        peer_id: req.sender.id,
        peer_alias: req.sender.alias,
        bytes_transferred: 0,
        total_bytes,
        speed_bytes_per_sec: 0.0,
        files_completed: 0,
        total_files: req.files.len(),
        current_file: req.files.first().map(|f| f.name.clone()),
        status: TransferStatus::Transferring,
        error: None,
        saved_paths: Vec::new(),
        timestamp_ms: now_ms(),
    });

    (
        StatusCode::OK,
        Json(PrepareResponse {
            session_id,
            accepted: true,
            token,
            reason: None,
            offer_id: None,
        }),
    )
        .into_response()
}

async fn handle_upload(
    State(state): State<SharedState>,
    Query(query): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let (file_item, cancel_flag, transfer_id, peer_id, peer_alias, total_files) = {
        let sessions = state.incoming_sessions.lock().await;
        let Some(session) = sessions.get(&query.session_id) else {
            return (StatusCode::NOT_FOUND, "Unknown session").into_response();
        };
        if !session.accepted || session.token != query.token {
            return (StatusCode::UNAUTHORIZED, "Invalid upload token").into_response();
        }
        let Some(item) = session.files.get(&query.file_id).cloned() else {
            return (StatusCode::NOT_FOUND, "Unknown fileId").into_response();
        };
        (
            item,
            session.cancelled.clone(),
            session.transfer_id.clone(),
            session.sender.id.clone(),
            session.sender.alias.clone(),
            session.files.len(),
        )
    };

    let download_dir = state.settings.read().await.download_dir.clone();
    if let Err(err) = fs::create_dir_all(&download_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot create download dir: {err}"),
        )
            .into_response();
    }

    let safe_dest = match resolve_inside_dir(&download_dir, &file_item.rel_path) {
        Ok(p) => p,
        Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };

    if let Some(parent) = safe_dest.parent() {
        if let Err(err) = fs::create_dir_all(parent).await {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Cannot create subfolder: {err}"),
            )
                .into_response();
        }
    }

    let part_path = PathBuf::from(format!("{}.{}.drop.part", safe_dest.display(), Uuid::new_v4()));
    let mut out_file = match File::create(&part_path).await {
        Ok(f) => f,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Cannot create file: {err}"),
            )
                .into_response();
        }
    };

    let expected_sha = headers
        .get("x-drop-sha256")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase())
        .or_else(|| file_item.sha256.as_ref().map(|s| s.to_ascii_lowercase()));

    let mut hasher = Sha256::new();
    let mut stream = body.into_data_stream();
    let mut written: u64 = 0;
    let mut last_emit = Instant::now();

    while let Some(chunk_res) = stream.next().await {
        if cancel_flag.load(Ordering::SeqCst) {
            let _ = out_file.shutdown().await;
            let _ = fs::remove_file(&part_path).await;
            return (StatusCode::CONFLICT, "Transfer cancelled").into_response();
        }
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(err) => {
                let _ = out_file.shutdown().await;
                let _ = fs::remove_file(&part_path).await;
                return (
                    StatusCode::BAD_REQUEST,
                    format!("Stream read error: {err}"),
                )
                    .into_response();
            }
        };

        hasher.update(&chunk);
        if let Err(err) = out_file.write_all(&chunk).await {
            let _ = out_file.shutdown().await;
            let _ = fs::remove_file(&part_path).await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Disk write error: {err}"),
            )
                .into_response();
        }

        written += chunk.len() as u64;

        {
            let mut sessions = state.incoming_sessions.lock().await;
            if let Some(session) = sessions.get_mut(&query.session_id) {
                session.bytes_received = session.bytes_received.saturating_add(chunk.len() as u64);
                if last_emit.elapsed() >= Duration::from_millis(100) {
                    let elapsed = session.started_at.elapsed().as_secs_f64().max(0.001);
                    state.emit_progress(TransferProgressEvent {
                        transfer_id: transfer_id.clone(),
                        session_id: query.session_id.clone(),
                        direction: TransferDirection::Receive,
                        peer_id: peer_id.clone(),
                        peer_alias: peer_alias.clone(),
                        bytes_transferred: session.bytes_received,
                        total_bytes: session.total_bytes,
                        speed_bytes_per_sec: session.bytes_received as f64 / elapsed,
                        files_completed: session.completed_files.len(),
                        total_files,
                        current_file: Some(file_item.name.clone()),
                        status: TransferStatus::Transferring,
                        error: None,
                        saved_paths: Vec::new(),
                        timestamp_ms: now_ms(),
                    });
                    last_emit = Instant::now();
                }
            }
        }
    }

    if let Err(err) = out_file.flush().await {
        let _ = fs::remove_file(&part_path).await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Disk flush error: {err}"),
        )
            .into_response();
    }
    drop(out_file);

    // Verify file size if specified
    if file_item.size > 0 && written != file_item.size {
        let _ = fs::remove_file(&part_path).await;
        return (
            StatusCode::BAD_REQUEST,
            format!("Size mismatch: expected {}, got {written}", file_item.size),
        )
            .into_response();
    }

    // Verify SHA-256 digest when supplied
    let actual_sha = hex::encode(hasher.finalize());
    if let Some(expected) = expected_sha {
        if !expected.is_empty() && actual_sha != expected {
            let _ = fs::remove_file(&part_path).await;
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                "SHA-256 checksum mismatch",
            )
                .into_response();
        }
    }

    let final_dest = deduplicate_path(&safe_dest);
    if let Err(err) = fs::rename(&part_path, &final_dest).await {
        let _ = fs::remove_file(&part_path).await;
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot finalize file: {err}"),
        )
            .into_response();
    }

    let saved_path_str = final_dest.to_string_lossy().to_string();
    let final_event = {
        let mut sessions = state.incoming_sessions.lock().await;
        if let Some(session) = sessions.get_mut(&query.session_id) {
            session.completed_files.insert(query.file_id.clone());
            session.saved_paths.push(saved_path_str.clone());
            let all_done = session.completed_files.len() >= session.files.len();
            let elapsed = session.started_at.elapsed().as_secs_f64().max(0.001);
            let ev = TransferProgressEvent {
                transfer_id: session.transfer_id.clone(),
                session_id: session.session_id.clone(),
                direction: TransferDirection::Receive,
                peer_id: session.sender.id.clone(),
                peer_alias: session.sender.alias.clone(),
                bytes_transferred: session.bytes_received,
                total_bytes: session.total_bytes,
                speed_bytes_per_sec: session.bytes_received as f64 / elapsed,
                files_completed: session.completed_files.len(),
                total_files: session.files.len(),
                current_file: if all_done {
                    None
                } else {
                    Some(file_item.name.clone())
                },
                status: if all_done {
                    TransferStatus::Completed
                } else {
                    TransferStatus::Transferring
                },
                error: None,
                saved_paths: session.saved_paths.clone(),
                timestamp_ms: now_ms(),
            };
            if all_done {
                sessions.remove(&query.session_id);
            }
            Some(ev)
        } else {
            None
        }
    };

    if let Some(ev) = final_event {
        state.emit_progress(ev);
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "sha256": actual_sha,
            "savedPath": saved_path_str,
            "bytes": written
        })),
    )
        .into_response()
}

async fn handle_relay_prepare(
    State(state): State<SharedState>,
    Json(req): Json<PrepareRequest>,
) -> Response {
    let Some(target_id) = req.target_peer_id.clone() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "targetPeerId is required for relay" })),
        )
            .into_response();
    };
    if req.files.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "File manifest cannot be empty" })),
        )
            .into_response();
    }

    let target_peer = state.peers.read().await.get(&target_id).cloned();
    let Some(target_peer) = target_peer else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Target mobile peer not connected" })),
        )
            .into_response();
    };

    if !state.ws_clients.read().await.contains_key(&target_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Target peer is not connected via WebSocket" })),
        )
            .into_response();
    }

    let offer_id = Uuid::new_v4().to_string();
    let session_id = Uuid::new_v4().to_string();
    let transfer_id = Uuid::new_v4().to_string();
    let token = generate_token();
    let relay_dir = state.relay_base_dir.join(&offer_id);
    if let Err(err) = fs::create_dir_all(&relay_dir).await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Cannot create relay staging dir: {err}"),
        )
            .into_response();
    }

    let total_bytes: u64 = if req.total_size > 0 {
        req.total_size
    } else {
        req.files.iter().map(|f| f.size).sum()
    };

    let offer = OutgoingOffer {
        offer_id: offer_id.clone(),
        session_id: session_id.clone(),
        transfer_id,
        token: token.clone(),
        sender: req.sender,
        target_peer_id: target_peer.id,
        target_peer_alias: target_peer.alias,
        files: HashMap::new(),
        manifest: req.files,
        downloaded_files: HashSet::new(),
        bytes_sent: 0,
        total_bytes,
        has_folders: req.has_folders,
        started_at: Instant::now(),
        is_relay: true,
        relay_dir: Some(relay_dir),
        cached_zip_path: None,
        accepted: false,
        created_at_ms: now_ms(),
    };

    state
        .outgoing_offers
        .lock()
        .await
        .insert(offer_id.clone(), offer);

    (
        StatusCode::OK,
        Json(PrepareResponse {
            session_id: offer_id.clone(),
            accepted: true,
            token,
            reason: None,
            offer_id: Some(offer_id),
        }),
    )
        .into_response()
}

async fn handle_relay_upload(
    State(state): State<SharedState>,
    Query(query): Query<UploadQuery>,
    body: Body,
) -> Response {
    let (file_item, relay_dir, expected_files_count) = {
        let offers = state.outgoing_offers.lock().await;
        let Some(offer) = offers.get(&query.session_id) else {
            return (StatusCode::NOT_FOUND, "Unknown relay session").into_response();
        };
        if !offer.is_relay || offer.token != query.token {
            return (StatusCode::UNAUTHORIZED, "Invalid relay token").into_response();
        }
        let Some(item) = offer.manifest.iter().find(|f| f.id == query.file_id).cloned() else {
            return (StatusCode::NOT_FOUND, "Unknown fileId").into_response();
        };
        let Some(dir) = offer.relay_dir.clone() else {
            return (StatusCode::INTERNAL_SERVER_ERROR, "Missing relay dir").into_response();
        };
        (item, dir, offer.manifest.len())
    };

    let dest = match resolve_inside_dir(&relay_dir, &file_item.rel_path) {
        Ok(p) => p,
        Err(err) => return (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
    };
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent).await;
    }

    let mut out_file = match File::create(&dest).await {
        Ok(f) => f,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Cannot stage relay file: {err}"),
            )
                .into_response();
        }
    };

    let mut stream = body.into_data_stream();
    let mut written: u64 = 0;
    while let Some(chunk_res) = stream.next().await {
        let chunk = match chunk_res {
            Ok(c) => c,
            Err(err) => {
                let _ = fs::remove_file(&dest).await;
                return (StatusCode::BAD_REQUEST, format!("Stream error: {err}")).into_response();
            }
        };
        if let Err(err) = out_file.write_all(&chunk).await {
            let _ = fs::remove_file(&dest).await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Write error: {err}"),
            )
                .into_response();
        }
        written += chunk.len() as u64;
    }
    let _ = out_file.flush().await;
    drop(out_file);

    let host_ip = state.local_ip.read().await.clone();
    let host_port = *state.port.read().await;

    let offer_to_push = {
        let mut offers = state.outgoing_offers.lock().await;
        if let Some(offer) = offers.get_mut(&query.session_id) {
            offer.files.insert(
                file_item.id.clone(),
                StagedFile {
                    id: file_item.id.clone(),
                    rel_path: file_item.rel_path.clone(),
                    abs_path: dest,
                    name: file_item.name.clone(),
                    size: written,
                    mime_type: file_item.mime_type.clone(),
                },
            );
            if offer.files.len() >= expected_files_count {
                Some((
                    offer.target_peer_id.clone(),
                    TransferOffer {
                        offer_id: offer.offer_id.clone(),
                        session_id: offer.session_id.clone(),
                        token: offer.token.clone(),
                        sender: offer.sender.clone(),
                        host_ip,
                        host_port,
                        files: offer.manifest.clone(),
                        total_size: offer.total_bytes,
                        has_folders: offer.has_folders,
                        is_relay: true,
                    },
                ))
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some((target_id, ws_offer)) = offer_to_push {
        if let Some(tx) = state.ws_clients.read().await.get(&target_id) {
            let _ = tx.send(WsServerMessage::TransferOffer { offer: ws_offer });
        } else {
            warn!("Relay target {target_id} disconnected before offer push");
            if let Some(removed) = state.outgoing_offers.lock().await.remove(&query.session_id) {
                cleanup_offer_artifacts(&removed);
            }
            return (StatusCode::GONE, "Target peer disconnected").into_response();
        }
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({ "ok": true, "bytes": written })),
    )
        .into_response()
}

async fn handle_cancel(
    State(state): State<SharedState>,
    Json(req): Json<CancelRequest>,
) -> Response {
    let valid = {
        let sessions = state.incoming_sessions.lock().await;
        sessions
            .get(&req.session_id)
            .is_some_and(|s| s.token == req.token)
    };
    if !valid {
        return (StatusCode::UNAUTHORIZED, "Invalid session or token").into_response();
    }
    state.cancel_transfer(&req.session_id).await;
    Json(OkResponse { ok: true }).into_response()
}

fn stream_file_with_progress(
    path: PathBuf,
    total_file_size: u64,
    offer_id: String,
    file_id: String,
    state: SharedState,
) -> Body {
    let (tx, rx) = mpsc::channel::<Result<bytes_alias::Bytes, std::io::Error>>(16);

    tokio::spawn(async move {
        let Ok(mut file) = File::open(&path).await else {
            let _ = tx
                .send(Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "File not found",
                )))
                .await;
            return;
        };

        let mut buf = vec![0u8; 64 * 1024];
        let mut last_emit = Instant::now();
        let mut sent_this_file: u64 = 0;

        loop {
            match file.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    sent_this_file += n as u64;
                    if tx
                        .send(Ok(bytes_alias::Bytes::copy_from_slice(&buf[..n])))
                        .await
                        .is_err()
                    {
                        break;
                    }

                    let mut offers = state.outgoing_offers.lock().await;
                    if let Some(offer) = offers.get_mut(&offer_id) {
                        offer.bytes_sent = offer.bytes_sent.saturating_add(n as u64);
                        if last_emit.elapsed() >= Duration::from_millis(120) {
                            let elapsed = offer.started_at.elapsed().as_secs_f64().max(0.001);
                            state.emit_progress(TransferProgressEvent {
                                transfer_id: offer.transfer_id.clone(),
                                session_id: offer.session_id.clone(),
                                direction: if offer.is_relay {
                                    TransferDirection::Relay
                                } else {
                                    TransferDirection::Send
                                },
                                peer_id: offer.target_peer_id.clone(),
                                peer_alias: offer.target_peer_alias.clone(),
                                bytes_transferred: offer.bytes_sent,
                                total_bytes: offer.total_bytes.max(total_file_size),
                                speed_bytes_per_sec: offer.bytes_sent as f64 / elapsed,
                                files_completed: offer.downloaded_files.len(),
                                total_files: offer.manifest.len(),
                                current_file: offer
                                    .files
                                    .get(&file_id)
                                    .map(|f| f.name.clone()),
                                status: TransferStatus::Transferring,
                                error: None,
                                saved_paths: Vec::new(),
                                timestamp_ms: now_ms(),
                            });
                            last_emit = Instant::now();
                        }
                    }
                }
                Err(err) => {
                    let _ = tx.send(Err(err)).await;
                    return;
                }
            }
        }

        if sent_this_file >= total_file_size && file_id != "__zip__" {
            let mut offers = state.outgoing_offers.lock().await;
            if let Some(offer) = offers.get_mut(&offer_id) {
                offer.downloaded_files.insert(file_id);
                let elapsed = offer.started_at.elapsed().as_secs_f64().max(0.001);
                let all_done = offer.downloaded_files.len() >= offer.manifest.len();
                state.emit_progress(TransferProgressEvent {
                    transfer_id: offer.transfer_id.clone(),
                    session_id: offer.session_id.clone(),
                    direction: if offer.is_relay {
                        TransferDirection::Relay
                    } else {
                        TransferDirection::Send
                    },
                    peer_id: offer.target_peer_id.clone(),
                    peer_alias: offer.target_peer_alias.clone(),
                    bytes_transferred: offer.bytes_sent,
                    total_bytes: offer.total_bytes.max(offer.bytes_sent),
                    speed_bytes_per_sec: offer.bytes_sent as f64 / elapsed,
                    files_completed: offer.downloaded_files.len(),
                    total_files: offer.manifest.len(),
                    current_file: None,
                    status: if all_done {
                        TransferStatus::Completed
                    } else {
                        TransferStatus::Transferring
                    },
                    error: None,
                    saved_paths: Vec::new(),
                    timestamp_ms: now_ms(),
                });
            }
        }
    });

    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    Body::from_stream(stream)
}

use axum::body as bytes_alias;

async fn handle_download_offer_file(
    State(state): State<SharedState>,
    AxumPath((offer_id, file_id)): AxumPath<(String, String)>,
    Query(query): Query<TokenQuery>,
) -> Response {
    let staged = {
        let offers = state.outgoing_offers.lock().await;
        let Some(offer) = offers.get(&offer_id) else {
            return (StatusCode::NOT_FOUND, "Offer not found").into_response();
        };
        if offer.token != query.token {
            return (StatusCode::UNAUTHORIZED, "Invalid offer token").into_response();
        }
        offer.files.get(&file_id).cloned()
    };

    let Some(file) = staged else {
        return (StatusCode::NOT_FOUND, "File not found in offer").into_response();
    };

    let body = stream_file_with_progress(
        file.abs_path.clone(),
        file.size,
        offer_id,
        file_id,
        state,
    );

    let disposition = format!("attachment; filename=\"{}\"", file.name.replace('"', "_"));
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, file.mime_type),
            (header::CONTENT_LENGTH, file.size.to_string()),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        body,
    )
        .into_response()
}

async fn handle_download_offer_zip(
    State(state): State<SharedState>,
    AxumPath(offer_id): AxumPath<String>,
    Query(query): Query<TokenQuery>,
) -> Response {
    let (files, existing_zip) = {
        let offers = state.outgoing_offers.lock().await;
        let Some(offer) = offers.get(&offer_id) else {
            return (StatusCode::NOT_FOUND, "Offer not found").into_response();
        };
        if offer.token != query.token {
            return (StatusCode::UNAUTHORIZED, "Invalid offer token").into_response();
        }
        let mut list: Vec<StagedFile> = offer.files.values().cloned().collect();
        list.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        (list, offer.cached_zip_path.clone())
    };

    let zip_path = if let Some(path) = existing_zip.filter(|p| p.exists()) {
        path
    } else {
        let dest = state.relay_base_dir.join(format!("offer-{offer_id}.zip"));
        let dest_clone = dest.clone();
        let build_res =
            tokio::task::spawn_blocking(move || build_zip_archive(&files, &dest_clone)).await;
        match build_res {
            Ok(Ok(_)) => {
                let mut offers = state.outgoing_offers.lock().await;
                if let Some(offer) = offers.get_mut(&offer_id) {
                    offer.cached_zip_path = Some(dest.clone());
                }
                dest
            }
            Ok(Err(err)) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Failed to build ZIP: {err}"),
                )
                    .into_response();
            }
            Err(err) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("ZIP task failed: {err}"),
                )
                    .into_response();
            }
        }
    };

    let zip_size = match fs::metadata(&zip_path).await {
        Ok(m) => m.len(),
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("ZIP metadata error: {err}"),
            )
                .into_response();
        }
    };

    let body = stream_file_with_progress(
        zip_path,
        zip_size,
        offer_id,
        "__zip__".to_string(),
        state,
    );

    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip".to_string()),
            (header::CONTENT_LENGTH, zip_size.to_string()),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"drop-files.zip\"".to_string(),
            ),
        ],
        body,
    )
        .into_response()
}

async fn handle_local_share(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<SharedState>,
    headers: HeaderMap,
    Json(req): Json<LocalShareRequest>,
) -> Response {
    if !is_loopback_ip(addr.ip()) {
        return (StatusCode::FORBIDDEN, "Loopback only").into_response();
    }

    let expected_token = state.settings.read().await.local_ipc_token.clone();
    let provided = headers
        .get("x-drop-local-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();

    if expected_token.is_empty() || provided != expected_token {
        return (StatusCode::UNAUTHORIZED, "Invalid local IPC token").into_response();
    }

    if !req.paths.is_empty() {
        let _ = state
            .event_tx
            .send(DropEvent::LocalShareRequested { paths: req.paths });
    }
    Json(OkResponse { ok: true }).into_response()
}
