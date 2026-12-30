use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const APP_MAGIC: &str = "drop";
pub const PROTOCOL_VERSION: &str = "1.0";
pub const DEFAULT_PORT: u16 = 53317;
pub const PORT_RANGE_END: u16 = 53327;
pub const MULTICAST_ADDR: &str = "224.0.0.167";
pub const MDNS_SERVICE_TYPE: &str = "_drop._tcp.local.";

#[derive(Debug, Error)]
pub enum DropError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Protocol error: {0}")]
    Protocol(String),
    #[error("Invalid path: {0}")]
    InvalidPath(String),
    #[error("Peer not found: {0}")]
    PeerNotFound(String),
    #[error("Transfer not found: {0}")]
    TransferNotFound(String),
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
    #[error("Transfer declined: {0}")]
    Declined(String),
    #[error("Transfer cancelled")]
    Cancelled,
    #[error("Integrity check failed: {0}")]
    IntegrityMismatch(String),
    #[error("ZIP error: {0}")]
    Zip(String),
}

pub type DropResult<T> = Result<T, DropError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DevicePlatform {
    Windows,
    Macos,
    Linux,
    Ios,
    Android,
    Unknown,
}

impl DevicePlatform {
    pub fn current() -> Self {
        #[cfg(target_os = "windows")]
        return Self::Windows;
        #[cfg(target_os = "macos")]
        return Self::Macos;
        #[cfg(target_os = "linux")]
        return Self::Linux;
        #[cfg(target_os = "ios")]
        return Self::Ios;
        #[cfg(target_os = "android")]
        return Self::Android;
        #[cfg(not(any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux",
            target_os = "ios",
            target_os = "android"
        )))]
        return Self::Unknown;
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::Ios => "ios",
            Self::Android => "android",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Desktop,
    Mobile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerTransport {
    DirectHttp,
    WsClient,
    Relay,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PeerInfo {
    pub id: String,
    pub alias: String,
    pub platform: DevicePlatform,
    pub kind: DeviceKind,
    pub ip: String,
    pub port: u16,
    pub transport: PeerTransport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_host_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_host_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay_host_port: Option<u16>,
    pub protocol_version: String,
    pub last_seen_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoResponse {
    pub app: String,
    pub protocol_version: String,
    pub id: String,
    pub alias: String,
    pub platform: DevicePlatform,
    pub kind: DeviceKind,
    pub ip: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileManifestItem {
    pub id: String,
    pub rel_path: String,
    pub name: String,
    pub size: u64,
    pub mime_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareRequest {
    pub sender: PeerInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_peer_id: Option<String>,
    pub files: Vec<FileManifestItem>,
    pub total_size: u64,
    pub has_folders: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareResponse {
    pub session_id: String,
    pub accepted: bool,
    pub token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offer_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferOffer {
    pub offer_id: String,
    pub session_id: String,
    pub token: String,
    pub sender: PeerInfo,
    pub host_ip: String,
    pub host_port: u16,
    pub files: Vec<FileManifestItem>,
    pub total_size: u64,
    pub has_folders: bool,
    #[serde(default)]
    pub is_relay: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferDirection {
    Send,
    Receive,
    Relay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    WaitingApproval,
    Transferring,
    Completed,
    Declined,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgressEvent {
    pub transfer_id: String,
    pub session_id: String,
    pub direction: TransferDirection,
    pub peer_id: string::String,
    pub peer_alias: String,
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: f64,
    pub files_completed: usize,
    pub total_files: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    pub status: TransferStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub saved_paths: Vec<String>,
    pub timestamp_ms: i64,
}

use std::string;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingRequestEvent {
    pub request_id: String,
    pub session_id: String,
    pub sender: PeerInfo,
    pub files: Vec<FileManifestItem>,
    pub total_size: u64,
    pub has_folders: bool,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsClientMessage {
    Register {
        peer: PeerInfo,
    },
    Ping,
    OfferResponse {
        #[serde(rename = "offerId")]
        offer_id: String,
        accepted: bool,
        #[serde(default)]
        reason: Option<String>,
    },
    OfferProgress {
        #[serde(rename = "offerId")]
        offer_id: String,
        #[serde(rename = "bytesTransferred")]
        bytes_transferred: u64,
        #[serde(rename = "totalBytes")]
        total_bytes: u64,
        #[serde(rename = "filesCompleted")]
        files_completed: usize,
        #[serde(rename = "totalFiles")]
        total_files: usize,
        #[serde(default, rename = "currentFile")]
        current_file: Option<String>,
    },
    OfferComplete {
        #[serde(rename = "offerId")]
        offer_id: String,
        success: bool,
        #[serde(default)]
        error: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WsServerMessage {
    Registered {
        host: InfoResponse,
        peers: Vec<PeerInfo>,
    },
    PeersUpdated {
        peers: Vec<PeerInfo>,
    },
    Pong,
    TransferOffer {
        offer: TransferOffer,
    },
    TransferCancelled {
        #[serde(rename = "offerId")]
        offer_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DropEvent {
    PeersUpdated { peers: Vec<PeerInfo> },
    IncomingRequest { request: IncomingRequestEvent },
    TransferProgress { progress: TransferProgressEvent },
    LocalShareRequested { paths: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryPacket {
    pub app: String,
    pub protocol_version: String,
    pub kind: String, // "hello" | "probe" | "bye"
    pub peer: PeerInfo,
    #[serde(default)]
    pub ws_peers: Vec<PeerInfo>,
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
