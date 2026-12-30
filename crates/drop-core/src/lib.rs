#![forbid(unsafe_code)]

pub mod client;
pub mod discovery;
pub mod fs_utils;
pub mod network;
pub mod protocol;
pub mod server;
pub mod transfer;

use std::net::SocketAddr;
use std::path::PathBuf;

use tokio::net::TcpListener;
use tokio::sync::{broadcast, watch};
use tracing::info;

use crate::network::detect_local_ipv4;
pub use crate::protocol::*;
use crate::transfer::{generate_token, EngineSettings, SharedState};

#[derive(Debug, Clone)]
pub struct DropConfig {
    pub id: String,
    pub alias: String,
    pub download_dir: PathBuf,
    pub auto_accept: bool,
    pub bind_ip: Option<String>,
    pub preferred_port: Option<u16>,
    pub enable_discovery: bool,
    pub local_ipc_token: Option<String>,
    pub relay_dir: Option<PathBuf>,
}

impl DropConfig {
    pub fn with_defaults(id: String, alias: String, download_dir: PathBuf) -> Self {
        Self {
            id,
            alias,
            download_dir,
            auto_accept: false,
            bind_ip: None,
            preferred_port: None,
            enable_discovery: true,
            local_ipc_token: None,
            relay_dir: None,
        }
    }
}

#[derive(Clone)]
pub struct DropEngine {
    state: SharedState,
    shutdown_tx: watch::Sender<bool>,
}

impl DropEngine {
    pub async fn start(config: DropConfig) -> DropResult<Self> {
        std::fs::create_dir_all(&config.download_dir)?;
        let relay_base_dir = config
            .relay_dir
            .unwrap_or_else(|| std::env::temp_dir().join("drop-relay").join(&config.id));
        std::fs::create_dir_all(&relay_base_dir)?;

        let local_ipc_token = config.local_ipc_token.unwrap_or_else(generate_token);
        let advertised_ip = config
            .bind_ip
            .clone()
            .filter(|ip| ip != "0.0.0.0")
            .unwrap_or_else(|| detect_local_ipv4().to_string());

        let state = SharedState::new(
            EngineSettings {
                id: config.id,
                alias: config.alias,
                download_dir: config.download_dir,
                auto_accept: config.auto_accept,
                local_ipc_token,
            },
            advertised_ip,
            relay_base_dir,
        );

        let listener = bind_server_listener(config.bind_ip.as_deref(), config.preferred_port).await?;
        let bound_addr = listener.local_addr()?;
        *state.port.write().await = bound_addr.port();

        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let app = server::build_router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();

        let server_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            let mut rx = server_shutdown;
            let res = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    while rx.changed().await.is_ok() {
                        if *rx.borrow() {
                            break;
                        }
                    }
                })
                .await;
            if let Err(err) = res {
                tracing::error!("Drop HTTP server exited with error: {err}");
            }
        });

        info!(
            "Drop engine started on http://{}:{} (advertising {}:{})",
            bound_addr.ip(),
            bound_addr.port(),
            state.local_ip.read().await,
            bound_addr.port()
        );

        if config.enable_discovery {
            discovery::start_discovery(state.clone(), shutdown_rx.clone());
        } else {
            // Keep receiver alive only until shutdown
            let _ = &mut shutdown_rx;
        }

        Ok(Self { state, shutdown_tx })
    }

    pub async fn local_info(&self) -> InfoResponse {
        self.state.local_info().await
    }

    pub async fn local_ipc_token(&self) -> String {
        self.state.settings.read().await.local_ipc_token.clone()
    }

    pub async fn peers(&self) -> Vec<PeerInfo> {
        self.state.list_peers().await
    }

    pub async fn add_peer_manual(&self, peer: PeerInfo) {
        self.state.upsert_peer(peer).await;
    }

    pub async fn probe_and_add_peer(&self, ip: &str, port: u16) -> DropResult<PeerInfo> {
        let url = format!("http://{ip}:{port}/api/v1/info");
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(3))
            .build()
            .map_err(|e| DropError::Network(e.to_string()))?;
        let resp = client
            .get(&url)
            .send()
            .await
            .map_err(|e| DropError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(DropError::Network(format!("Host returned {}", resp.status())));
        }
        let info: InfoResponse = resp
            .json()
            .await
            .map_err(|e| DropError::Protocol(e.to_string()))?;
        if info.app != APP_MAGIC {
            return Err(DropError::Protocol("Not a Drop device".into()));
        }
        let peer = PeerInfo {
            id: info.id,
            alias: info.alias,
            platform: info.platform,
            kind: info.kind,
            ip: ip.to_string(),
            port,
            transport: PeerTransport::DirectHttp,
            relay_host_id: None,
            relay_host_ip: None,
            relay_host_port: None,
            protocol_version: info.protocol_version,
            last_seen_ms: now_ms(),
        };
        self.state.upsert_peer(peer.clone()).await;
        Ok(peer)
    }

    pub async fn send_paths(&self, peer_id: &str, paths: &[PathBuf]) -> DropResult<String> {
        client::send_paths_to_peer(self.state.clone(), peer_id, paths).await
    }

    pub async fn respond_to_request(&self, request_id: &str, accept: bool) -> bool {
        if let Some(tx) = self.state.pending_approvals.lock().await.remove(request_id) {
            return tx.send(accept).is_ok();
        }
        false
    }

    pub async fn cancel_transfer(&self, transfer_id: &str) -> bool {
        self.state.cancel_transfer(transfer_id).await
    }

    pub async fn update_settings(
        &self,
        alias: Option<String>,
        download_dir: Option<PathBuf>,
        auto_accept: Option<bool>,
    ) -> DropResult<()> {
        let mut settings = self.state.settings.write().await;
        if let Some(a) = alias {
            let trimmed = a.trim();
            if !trimmed.is_empty() {
                settings.alias = trimmed.to_string();
            }
        }
        if let Some(dir) = download_dir {
            std::fs::create_dir_all(&dir)?;
            settings.download_dir = dir;
        }
        if let Some(aa) = auto_accept {
            settings.auto_accept = aa;
        }
        Ok(())
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<DropEvent> {
        self.state.event_tx.subscribe()
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn bind_server_listener(
    bind_ip: Option<&str>,
    preferred_port: Option<u16>,
) -> std::io::Result<TcpListener> {
    let host = bind_ip.unwrap_or("0.0.0.0");

    if let Some(port) = preferred_port {
        return TcpListener::bind(format!("{host}:{port}")).await;
    }

    let mut last_err = None;
    for port in DEFAULT_PORT..=PORT_RANGE_END {
        match TcpListener::bind(format!("{host}:{port}")).await {
            Ok(listener) => return Ok(listener),
            Err(err) => last_err = Some(err),
        }
    }

    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::AddrInUse, "No available port in range")
    }))
}
