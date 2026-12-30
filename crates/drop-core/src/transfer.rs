use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use rand::RngCore;
use tokio::sync::{broadcast, mpsc, oneshot, Mutex, RwLock};

use crate::fs_utils::StagedFile;
use crate::protocol::{
    now_ms, DropEvent, FileManifestItem, InfoResponse, PeerInfo, PeerTransport,
    TransferDirection, TransferProgressEvent, TransferStatus, WsServerMessage,
};

pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

#[derive(Debug, Clone)]
pub struct EngineSettings {
    pub id: String,
    pub alias: String,
    pub download_dir: PathBuf,
    pub auto_accept: bool,
    pub local_ipc_token: String,
}

#[derive(Debug)]
pub struct IncomingSession {
    pub session_id: String,
    pub transfer_id: String,
    pub token: String,
    pub sender: PeerInfo,
    pub files: HashMap<String, FileManifestItem>,
    pub completed_files: HashSet<String>,
    pub saved_paths: Vec<String>,
    pub bytes_received: u64,
    pub total_bytes: u64,
    pub started_at: Instant,
    pub cancelled: Arc<AtomicBool>,
    pub accepted: bool,
}

#[derive(Debug)]
pub struct OutgoingOffer {
    pub offer_id: String,
    pub session_id: String,
    pub transfer_id: String,
    pub token: String,
    pub sender: PeerInfo,
    pub target_peer_id: String,
    pub target_peer_alias: String,
    pub files: HashMap<String, StagedFile>,
    pub manifest: Vec<FileManifestItem>,
    pub downloaded_files: HashSet<String>,
    pub bytes_sent: u64,
    pub total_bytes: u64,
    pub has_folders: bool,
    pub started_at: Instant,
    pub is_relay: bool,
    pub relay_dir: Option<PathBuf>,
    pub cached_zip_path: Option<PathBuf>,
    pub accepted: bool,
    pub created_at_ms: i64,
}

#[derive(Clone)]
pub struct SharedState {
    pub settings: Arc<RwLock<EngineSettings>>,
    pub local_ip: Arc<RwLock<String>>,
    pub port: Arc<RwLock<u16>>,
    pub peers: Arc<RwLock<HashMap<String, PeerInfo>>>,
    pub ws_clients: Arc<RwLock<HashMap<String, mpsc::UnboundedSender<WsServerMessage>>>>,
    pub incoming_sessions: Arc<Mutex<HashMap<String, IncomingSession>>>,
    pub pending_approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub outgoing_offers: Arc<Mutex<HashMap<String, OutgoingOffer>>>,
    pub active_cancellations: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    pub event_tx: broadcast::Sender<DropEvent>,
    pub relay_base_dir: PathBuf,
}

impl SharedState {
    pub fn new(settings: EngineSettings, initial_ip: String, relay_base_dir: PathBuf) -> Self {
        let (event_tx, _) = broadcast::channel(512);
        Self {
            settings: Arc::new(RwLock::new(settings)),
            local_ip: Arc::new(RwLock::new(initial_ip)),
            port: Arc::new(RwLock::new(0)),
            peers: Arc::new(RwLock::new(HashMap::new())),
            ws_clients: Arc::new(RwLock::new(HashMap::new())),
            incoming_sessions: Arc::new(Mutex::new(HashMap::new())),
            pending_approvals: Arc::new(Mutex::new(HashMap::new())),
            outgoing_offers: Arc::new(Mutex::new(HashMap::new())),
            active_cancellations: Arc::new(Mutex::new(HashMap::new())),
            event_tx,
            relay_base_dir,
        }
    }

    pub async fn local_info(&self) -> InfoResponse {
        let s = self.settings.read().await;
        let ip = self.local_ip.read().await.clone();
        let port = *self.port.read().await;
        InfoResponse {
            app: crate::protocol::APP_MAGIC.to_string(),
            protocol_version: crate::protocol::PROTOCOL_VERSION.to_string(),
            id: s.id.clone(),
            alias: s.alias.clone(),
            platform: crate::protocol::DevicePlatform::current(),
            kind: crate::protocol::DeviceKind::Desktop,
            ip,
            port,
        }
    }

    pub async fn local_peer_info(&self) -> PeerInfo {
        let info = self.local_info().await;
        PeerInfo {
            id: info.id,
            alias: info.alias,
            platform: info.platform,
            kind: info.kind,
            ip: info.ip,
            port: info.port,
            transport: PeerTransport::DirectHttp,
            relay_host_id: None,
            relay_host_ip: None,
            relay_host_port: None,
            protocol_version: info.protocol_version,
            last_seen_ms: now_ms(),
        }
    }

    pub async fn list_peers(&self) -> Vec<PeerInfo> {
        let mut peers: Vec<PeerInfo> = self.peers.read().await.values().cloned().collect();
        peers.sort_by(|a, b| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()));
        peers
    }

    pub async fn local_ws_peers(&self) -> Vec<PeerInfo> {
        self.peers
            .read()
            .await
            .values()
            .filter(|p| p.transport == PeerTransport::WsClient)
            .cloned()
            .collect()
    }

    pub async fn upsert_peer(&self, mut peer: PeerInfo) {
        let my_id = self.settings.read().await.id.clone();
        if peer.id == my_id {
            return;
        }
        peer.last_seen_ms = now_ms();

        let should_broadcast = {
            let mut peers = self.peers.write().await;
            let changed = match peers.get(&peer.id) {
                None => true,
                Some(existing) => {
                    // Never downgrade a directly-connected WS client to a gossipped relay peer
                    if existing.transport == PeerTransport::WsClient
                        && peer.transport == PeerTransport::Relay
                    {
                        return;
                    }
                    existing.alias != peer.alias
                        || existing.ip != peer.ip
                        || existing.port != peer.port
                        || existing.transport != peer.transport
                }
            };
            peers.insert(peer.id.clone(), peer);
            changed
        };

        if should_broadcast {
            self.broadcast_peers().await;
        }
    }

    pub async fn remove_peer(&self, peer_id: &str) {
        let removed = self.peers.write().await.remove(peer_id).is_some();
        if removed {
            self.broadcast_peers().await;
        }
    }

    pub async fn prune_stale_peers(&self, ttl_ms: i64) {
        let cutoff = now_ms() - ttl_ms;
        let removed_any = {
            let mut peers = self.peers.write().await;
            let before = peers.len();
            peers.retain(|_, p| p.transport == PeerTransport::WsClient || p.last_seen_ms >= cutoff);
            peers.len() != before
        };
        if removed_any {
            self.broadcast_peers().await;
        }
    }

    pub async fn broadcast_peers(&self) {
        let list = self.list_peers().await;
        let _ = self
            .event_tx
            .send(DropEvent::PeersUpdated { peers: list.clone() });

        let ws_map = self.ws_clients.read().await;
        for (client_id, tx) in ws_map.iter() {
            // Filter out the recipient itself from its own peer view
            let filtered: Vec<PeerInfo> = list
                .iter()
                .filter(|p| p.id != *client_id)
                .cloned()
                .collect();
            let _ = tx.send(WsServerMessage::PeersUpdated { peers: filtered });
        }
    }

    pub fn emit_progress(&self, progress: TransferProgressEvent) {
        let _ = self
            .event_tx
            .send(DropEvent::TransferProgress { progress });
    }

    pub async fn register_cancellation(&self, transfer_id: String, flag: Arc<AtomicBool>) {
        self.active_cancellations
            .lock()
            .await
            .insert(transfer_id, flag);
    }

    pub async fn unregister_cancellation(&self, transfer_id: &str) {
        self.active_cancellations.lock().await.remove(transfer_id);
    }

    pub async fn cancel_transfer(&self, transfer_id: &str) -> bool {
        let mut found = false;
        if let Some(flag) = self.active_cancellations.lock().await.get(transfer_id) {
            flag.store(true, Ordering::SeqCst);
            found = true;
        }

        // Also cancel any matching incoming session
        {
            let sessions = self.incoming_sessions.lock().await;
            for s in sessions.values() {
                if s.transfer_id == transfer_id || s.session_id == transfer_id {
                    s.cancelled.store(true, Ordering::SeqCst);
                    found = true;
                }
            }
        }

        // Also notify any matching outgoing offer recipient over WebSocket
        let cancelled_offer = {
            let mut offers = self.outgoing_offers.lock().await;
            let key = offers
                .iter()
                .find(|(_, o)| o.transfer_id == transfer_id || o.offer_id == transfer_id)
                .map(|(k, _)| k.clone());
            key.and_then(|k| offers.remove(&k))
        };

        if let Some(offer) = cancelled_offer {
            found = true;
            if let Some(tx) = self.ws_clients.read().await.get(&offer.target_peer_id) {
                let _ = tx.send(WsServerMessage::TransferCancelled {
                    offer_id: offer.offer_id.clone(),
                    reason: Some("Cancelled by sender".into()),
                });
            }
            cleanup_offer_artifacts(&offer);
            self.emit_progress(TransferProgressEvent {
                transfer_id: offer.transfer_id,
                session_id: offer.session_id,
                direction: if offer.is_relay {
                    TransferDirection::Relay
                } else {
                    TransferDirection::Send
                },
                peer_id: offer.target_peer_id,
                peer_alias: offer.target_peer_alias,
                bytes_transferred: offer.bytes_sent,
                total_bytes: offer.total_bytes,
                speed_bytes_per_sec: 0.0,
                files_completed: offer.downloaded_files.len(),
                total_files: offer.manifest.len(),
                current_file: None,
                status: TransferStatus::Cancelled,
                error: Some("Cancelled".into()),
                saved_paths: Vec::new(),
                timestamp_ms: now_ms(),
            });
        }

        found
    }

    pub async fn cleanup_expired_offers(&self, max_age_ms: i64) {
        let cutoff = now_ms() - max_age_ms;
        let expired: Vec<OutgoingOffer> = {
            let mut offers = self.outgoing_offers.lock().await;
            let keys: Vec<String> = offers
                .iter()
                .filter(|(_, o)| o.created_at_ms < cutoff)
                .map(|(k, _)| k.clone())
                .collect();
            keys.into_iter().filter_map(|k| offers.remove(&k)).collect()
        };
        for offer in expired {
            cleanup_offer_artifacts(&offer);
        }
    }
}

pub fn cleanup_offer_artifacts(offer: &OutgoingOffer) {
    if let Some(zip_path) = &offer.cached_zip_path {
        let _ = std::fs::remove_file(zip_path);
    }
    if let Some(relay_dir) = &offer.relay_dir {
        let _ = std::fs::remove_dir_all(relay_dir);
    }
}
