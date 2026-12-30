use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tracing::{debug, info, warn};

use crate::network::detect_local_ipv4;
use crate::protocol::{
    now_ms, APP_MAGIC, DEFAULT_PORT, MDNS_SERVICE_TYPE, MULTICAST_ADDR, PROTOCOL_VERSION,
    DeviceKind, DevicePlatform, DiscoveryPacket, PeerInfo, PeerTransport,
};
use crate::transfer::SharedState;

const PEER_TTL_MS: i64 = 15_000;
const ANNOUNCE_INTERVAL_SECS: u64 = 3;

pub fn start_discovery(state: SharedState, mut shutdown_rx: watch::Receiver<bool>) {
    // 1. UDP Multicast + Broadcast Discovery Loop
    let udp_state = state.clone();
    let mut udp_shutdown = shutdown_rx.clone();
    tokio::spawn(async move {
        if let Err(err) = run_udp_discovery(udp_state, &mut udp_shutdown).await {
            warn!("UDP discovery unavailable (continuing with HTTP/mDNS/QR): {err}");
        }
    });

    // 2. mDNS (_drop._tcp.local.) Discovery Loop
    let mdns_state = state.clone();
    let mut mdns_shutdown = shutdown_rx.clone();
    tokio::spawn(async move {
        if let Err(err) = run_mdns_discovery(mdns_state, &mut mdns_shutdown).await {
            warn!("mDNS discovery unavailable (continuing with UDP/HTTP/QR): {err}");
        }
    });

    // 3. Stale Peer & Expired Offer Pruner
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    let refreshed_ip = detect_local_ipv4().to_string();
                    {
                        let mut ip = state.local_ip.write().await;
                        if *ip != refreshed_ip && refreshed_ip != "127.0.0.1" {
                            *ip = refreshed_ip;
                        }
                    }
                    state.prune_stale_peers(PEER_TTL_MS).await;
                    state.cleanup_expired_offers(30 * 60 * 1000).await;
                }
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    });
}

fn bind_udp_discovery_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "solaris"), not(target_os = "illumos")))]
    {
        let _ = socket.set_reuse_port(true);
    }
    socket.set_broadcast(true)?;
    socket.set_nonblocking(true)?;

    let addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DEFAULT_PORT);
    socket.bind(&addr.into())?;

    let multicast_ip: Ipv4Addr = MULTICAST_ADDR
        .parse()
        .expect("MULTICAST_ADDR must be valid IPv4");
    if let Err(err) = socket.join_multicast_v4(&multicast_ip, &Ipv4Addr::UNSPECIFIED) {
        warn!("Failed to join multicast group {MULTICAST_ADDR}: {err}");
    }
    let _ = socket.set_multicast_loop_v4(false);

    let std_sock: std::net::UdpSocket = socket.into();
    UdpSocket::from_std(std_sock)
}

async fn send_packet(socket: &UdpSocket, packet: &DiscoveryPacket, target: SocketAddr) {
    if let Ok(bytes) = serde_json::to_vec(packet) {
        let _ = socket.send_to(&bytes, target).await;
    }
}

async fn broadcast_announce(socket: &UdpSocket, state: &SharedState, kind: &str) {
    let peer = state.local_peer_info().await;
    let ws_peers = state.local_ws_peers().await;
    let packet = DiscoveryPacket {
        app: APP_MAGIC.to_string(),
        protocol_version: PROTOCOL_VERSION.to_string(),
        kind: kind.to_string(),
        peer,
        ws_peers,
    };

    if let Ok(mcast_ip) = MULTICAST_ADDR.parse::<Ipv4Addr>() {
        send_packet(socket, &packet, SocketAddr::from((mcast_ip, DEFAULT_PORT))).await;
    }
    send_packet(
        socket,
        &packet,
        SocketAddr::from((Ipv4Addr::BROADCAST, DEFAULT_PORT)),
    )
    .await;
}

async fn ingest_discovery_packet(
    state: &SharedState,
    packet: DiscoveryPacket,
    src: SocketAddr,
    socket: &UdpSocket,
) {
    if packet.app != APP_MAGIC {
        return;
    }
    let my_id = state.settings.read().await.id.clone();
    if packet.peer.id == my_id {
        return;
    }

    if packet.kind == "bye" {
        state.remove_peer(&packet.peer.id).await;
        return;
    }

    let sender_ip = src.ip().to_string();
    let mut desktop_peer = packet.peer;
    if desktop_peer.ip.is_empty() || desktop_peer.ip == "0.0.0.0" {
        desktop_peer.ip = sender_ip.clone();
    }
    desktop_peer.transport = PeerTransport::DirectHttp;
    desktop_peer.relay_host_id = None;
    desktop_peer.relay_host_ip = None;
    desktop_peer.relay_host_port = None;
    desktop_peer.last_seen_ms = now_ms();

    let host_id = desktop_peer.id.clone();
    let host_ip = desktop_peer.ip.clone();
    let host_port = desktop_peer.port;

    state.upsert_peer(desktop_peer).await;

    // Ingest gossipped mobile WebSocket peers attached to that desktop peer
    for mut mobile in packet.ws_peers {
        if mobile.id == my_id {
            continue;
        }
        mobile.transport = PeerTransport::Relay;
        mobile.relay_host_id = Some(host_id.clone());
        mobile.relay_host_ip = Some(host_ip.clone());
        mobile.relay_host_port = Some(host_port);
        mobile.last_seen_ms = now_ms();
        state.upsert_peer(mobile).await;
    }

    if packet.kind == "probe" {
        let reply = DiscoveryPacket {
            app: APP_MAGIC.to_string(),
            protocol_version: PROTOCOL_VERSION.to_string(),
            kind: "hello".to_string(),
            peer: state.local_peer_info().await,
            ws_peers: state.local_ws_peers().await,
        };
        send_packet(socket, &reply, SocketAddr::from((src.ip(), DEFAULT_PORT))).await;
    }
}

async fn run_udp_discovery(
    state: SharedState,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> std::io::Result<()> {
    let socket = bind_udp_discovery_socket()?;
    info!("UDP discovery listening on 0.0.0.0:{DEFAULT_PORT} (multicast {MULTICAST_ADDR})");

    // Immediate probe on startup
    broadcast_announce(&socket, &state, "probe").await;

    let mut recv_buf = vec![0u8; 64 * 1024];
    let mut interval = tokio::time::interval(Duration::from_secs(ANNOUNCE_INTERVAL_SECS));

    loop {
        tokio::select! {
            result = socket.recv_from(&mut recv_buf) => {
                match result {
                    Ok((len, src)) => {
                        if let Ok(packet) = serde_json::from_slice::<DiscoveryPacket>(&recv_buf[..len]) {
                            ingest_discovery_packet(&state, packet, src, &socket).await;
                        }
                    }
                    Err(err) => {
                        debug!("UDP discovery recv error: {err}");
                    }
                }
            }
            _ = interval.tick() => {
                broadcast_announce(&socket, &state, "hello").await;
            }
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    broadcast_announce(&socket, &state, "bye").await;
                    break;
                }
            }
        }
    }
    Ok(())
}

async fn run_mdns_discovery(
    state: SharedState,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<(), String> {
    let mdns = ServiceDaemon::new().map_err(|e| e.to_string())?;
    let info = state.local_info().await;

    let instance_name = format!(
        "drop-{}",
        info.id.chars().take(12).collect::<String>()
    );
    let host_name = format!("{instance_name}.local.");
    let properties = [
        ("id", info.id.as_str()),
        ("alias", info.alias.as_str()),
        ("platform", info.platform.as_str()),
        ("v", PROTOCOL_VERSION),
    ];

    let service_info = ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance_name,
        &host_name,
        &info.ip,
        info.port,
        &properties[..],
    )
    .map_err(|e| e.to_string())?;

    mdns.register(service_info).map_err(|e| e.to_string())?;
    let receiver = mdns.browse(MDNS_SERVICE_TYPE).map_err(|e| e.to_string())?;
    info!("mDNS discovery registered {MDNS_SERVICE_TYPE} as {instance_name}");

    let my_id = info.id;

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = mdns.shutdown();
                    break;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(250)) => {
                while let Ok(event) = receiver.try_recv() {
                    match event {
                        ServiceEvent::ServiceResolved(resolved) => {
                            let props = resolved.get_properties();
                            let peer_id = props
                                .get_property_val_str("id")
                                .unwrap_or_default()
                                .to_string();
                            if peer_id.is_empty() || peer_id == my_id {
                                continue;
                            }
                            let alias = props
                                .get_property_val_str("alias")
                                .unwrap_or_else(|| resolved.get_hostname())
                                .to_string();
                            let platform = match props.get_property_val_str("platform") {
                                Some("windows") => DevicePlatform::Windows,
                                Some("macos") => DevicePlatform::Macos,
                                Some("linux") => DevicePlatform::Linux,
                                Some("ios") => DevicePlatform::Ios,
                                Some("android") => DevicePlatform::Android,
                                _ => DevicePlatform::Unknown,
                            };
                            let ip = resolved
                                .get_addresses_v4()
                                .into_iter()
                                .next()
                                .map(|a| a.to_string());
                            let Some(ip) = ip else {
                                continue;
                            };

                            state.upsert_peer(PeerInfo {
                                id: peer_id,
                                alias,
                                platform,
                                kind: DeviceKind::Desktop,
                                ip,
                                port: resolved.get_port(),
                                transport: PeerTransport::DirectHttp,
                                relay_host_id: None,
                                relay_host_ip: None,
                                relay_host_port: None,
                                protocol_version: PROTOCOL_VERSION.to_string(),
                                last_seen_ms: now_ms(),
                            }).await;
                        }
                        ServiceEvent::ServiceRemoved(_, fullname) => {
                            debug!("mDNS service removed: {fullname}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    Ok(())
}
