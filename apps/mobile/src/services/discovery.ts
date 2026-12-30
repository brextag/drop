import * as Network from "expo-network";
import {
  APP_MAGIC,
  DEFAULT_PORT,
  generateSubnetIps,
  type InfoResponse,
  type PeerInfo,
  type TransferOffer,
  type WsClientMessage,
  type WsServerMessage,
} from "../protocol";
import {
  buildLocalPeerInfo,
  loadSavedHosts,
  upsertSavedHost,
  type MobileSettings,
  type SavedHost,
} from "./identity";

interface DiscoveryCallbacks {
  onPeersChanged: (peers: PeerInfo[]) => void;
  onConnectedHostsChanged: (hosts: SavedHost[]) => void;
  onOfferReceived: (offer: TransferOffer) => void;
  onOfferCancelled: (offerId: string) => void;
  onNetworkChanged: (state: { connected: boolean; ip: string; type: string }) => void;
}

interface ManagedConnection {
  key: string;
  ip: string;
  port: number;
  alias: string;
  hostId: string;
  ws: WebSocket | null;
  pingTimer: ReturnType<typeof setInterval> | null;
  reconnectTimer: ReturnType<typeof setTimeout> | null;
  peersFromHost: PeerInfo[];
  closed: boolean;
}

const PROBE_TIMEOUT_MS = 480;
const SCAN_BATCH_SIZE = 38;

export async function probeDropHost(
  ip: string,
  port: number,
  timeoutMs = PROBE_TIMEOUT_MS
): Promise<InfoResponse | null> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const resp = await fetch(`http://${ip}:${port}/api/v1/info`, {
      signal: controller.signal,
    });
    if (!resp.ok) return null;
    const data = (await resp.json()) as Partial<InfoResponse>;
    if (data && data.app === APP_MAGIC && typeof data.id === "string") {
      return {
        ...(data as InfoResponse),
        ip,
        port,
      };
    }
    return null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export class DropDiscoveryManager {
  private settings: MobileSettings;
  private localIp = "0.0.0.0";
  private callbacks: DiscoveryCallbacks;
  private connections = new Map<string, ManagedConnection>();
  private desktopPeers = new Map<string, PeerInfo>();
  private scanning = false;
  private disposed = false;

  constructor(settings: MobileSettings, callbacks: DiscoveryCallbacks) {
    this.settings = settings;
    this.callbacks = callbacks;
  }

  public updateSettings(next: MobileSettings) {
    this.settings = next;
    // Re-register active WebSockets with updated alias
    for (const conn of this.connections.values()) {
      if (conn.ws && conn.ws.readyState === WebSocket.OPEN) {
        this.sendToWs(conn.ws, {
          type: "register",
          peer: buildLocalPeerInfo(this.settings, this.localIp),
        });
      }
    }
  }

  public getLocalIp(): string {
    return this.localIp;
  }

  public getPrimaryDesktopHost(): SavedHost | null {
    for (const conn of this.connections.values()) {
      if (conn.ws && conn.ws.readyState === WebSocket.OPEN) {
        return { ip: conn.ip, port: conn.port, alias: conn.alias };
      }
    }
    return null;
  }

  public sendWsMessage(hostIp: string, hostPort: number, msg: WsClientMessage): boolean {
    const key = `${hostIp}:${hostPort}`;
    const conn = this.connections.get(key);
    if (conn?.ws && conn.ws.readyState === WebSocket.OPEN) {
      this.sendToWs(conn.ws, msg);
      return true;
    }
    // Fallback: try any open connection
    for (const anyConn of this.connections.values()) {
      if (anyConn.ws && anyConn.ws.readyState === WebSocket.OPEN) {
        this.sendToWs(anyConn.ws, msg);
        return true;
      }
    }
    return false;
  }

  private sendToWs(ws: WebSocket, msg: WsClientMessage) {
    try {
      ws.send(JSON.stringify(msg));
    } catch {
      // Ignore send errors on closing socket
    }
  }

  public async refreshNetwork(): Promise<{ connected: boolean; ip: string; type: string }> {
    try {
      const [netState, ip] = await Promise.all([
        Network.getNetworkStateAsync(),
        Network.getIpAddressAsync(),
      ]);
      const validIp = ip && ip !== "0.0.0.0" ? ip : "0.0.0.0";
      this.localIp = validIp;
      const result = {
        connected: Boolean(netState.isConnected),
        ip: validIp,
        type: String(netState.type ?? "UNKNOWN"),
      };
      this.callbacks.onNetworkChanged(result);
      return result;
    } catch {
      const fallback = { connected: false, ip: "0.0.0.0", type: "UNKNOWN" };
      this.callbacks.onNetworkChanged(fallback);
      return fallback;
    }
  }

  public async scanNow(): Promise<void> {
    if (this.scanning || this.disposed) return;
    this.scanning = true;

    try {
      const net = await this.refreshNetwork();

      // Phase 1: Probe saved Desktop hosts immediately (<50ms)
      const saved = await loadSavedHosts();
      await Promise.all(
        saved.map(async (host) => {
          const info = await probeDropHost(host.ip, host.port, 900);
          if (info) {
            await this.registerDesktop(info);
          }
        })
      );

      // Phase 2: Fast batched /24 LAN HTTP probe on default port
      if (net.ip && net.ip !== "0.0.0.0") {
        const candidates = generateSubnetIps(net.ip);
        for (let i = 0; i < candidates.length; i += SCAN_BATCH_SIZE) {
          if (this.disposed) break;
          const batch = candidates.slice(i, i + SCAN_BATCH_SIZE);
          const hits = await Promise.all(batch.map((ip) => probeDropHost(ip, DEFAULT_PORT)));
          for (const hit of hits) {
            if (hit) {
              await this.registerDesktop(hit);
            }
          }
        }
      }
    } finally {
      this.scanning = false;
    }
  }

  public async connectManual(ip: string, port: number): Promise<InfoResponse | null> {
    const info = await probeDropHost(ip.trim(), port, 2500);
    if (!info) return null;
    await this.registerDesktop(info);
    return info;
  }

  public disconnectHost(ip: string, port: number) {
    const key = `${ip}:${port}`;
    const conn = this.connections.get(key);
    if (conn) {
      conn.closed = true;
      if (conn.pingTimer) clearInterval(conn.pingTimer);
      if (conn.reconnectTimer) clearTimeout(conn.reconnectTimer);
      conn.ws?.close();
      this.desktopPeers.delete(conn.hostId);
      this.connections.delete(key);
      this.emitMergedPeers();
      this.emitConnectedHosts();
    }
  }

  private async registerDesktop(info: InfoResponse) {
    if (this.disposed || info.id === this.settings.deviceId) return;

    const peer: PeerInfo = {
      id: info.id,
      alias: info.alias,
      platform: info.platform,
      kind: info.kind,
      ip: info.ip,
      port: info.port,
      transport: "direct_http",
      protocolVersion: info.protocolVersion,
      lastSeenMs: Date.now(),
    };
    this.desktopPeers.set(peer.id, peer);
    await upsertSavedHost({ ip: info.ip, port: info.port, alias: info.alias });
    this.emitMergedPeers();

    const key = `${info.ip}:${info.port}`;
    if (!this.connections.has(key)) {
      const conn: ManagedConnection = {
        key,
        ip: info.ip,
        port: info.port,
        alias: info.alias,
        hostId: info.id,
        ws: null,
        pingTimer: null,
        reconnectTimer: null,
        peersFromHost: [],
        closed: false,
      };
      this.connections.set(key, conn);
      this.openWebSocket(conn);
    }
  }

  private openWebSocket(conn: ManagedConnection) {
    if (conn.closed || this.disposed) return;

    const wsUrl = `ws://${conn.ip}:${conn.port}/api/v1/ws`;
    let ws: WebSocket;
    try {
      ws = new WebSocket(wsUrl);
    } catch {
      this.scheduleReconnect(conn);
      return;
    }

    conn.ws = ws;

    ws.onopen = () => {
      this.sendToWs(ws, {
        type: "register",
        peer: buildLocalPeerInfo(this.settings, this.localIp),
      });
      if (conn.pingTimer) clearInterval(conn.pingTimer);
      conn.pingTimer = setInterval(() => {
        if (ws.readyState === WebSocket.OPEN) {
          this.sendToWs(ws, { type: "ping" });
        }
      }, 10_000);
      this.emitConnectedHosts();
    };

    ws.onmessage = (event) => {
      try {
        const msg = JSON.parse(String(event.data)) as WsServerMessage;
        if (msg.type === "registered") {
          conn.peersFromHost = msg.peers;
          this.emitMergedPeers();
        } else if (msg.type === "peers_updated") {
          conn.peersFromHost = msg.peers;
          this.emitMergedPeers();
        } else if (msg.type === "transfer_offer") {
          this.callbacks.onOfferReceived(msg.offer);
        } else if (msg.type === "transfer_cancelled") {
          this.callbacks.onOfferCancelled(msg.offerId);
        }
      } catch {
        // Ignore malformed messages
      }
    };

    ws.onerror = () => {
      // onclose handles reconnect
    };

    ws.onclose = () => {
      if (conn.pingTimer) {
        clearInterval(conn.pingTimer);
        conn.pingTimer = null;
      }
      conn.ws = null;
      this.emitConnectedHosts();
      if (!conn.closed && !this.disposed) {
        this.scheduleReconnect(conn);
      }
    };
  }

  private scheduleReconnect(conn: ManagedConnection) {
    if (conn.reconnectTimer) clearTimeout(conn.reconnectTimer);
    conn.reconnectTimer = setTimeout(() => {
      if (!conn.closed && !this.disposed) {
        this.openWebSocket(conn);
      }
    }, 3000);
  }

  private emitConnectedHosts() {
    const connected: SavedHost[] = [];
    for (const conn of this.connections.values()) {
      if (conn.ws && conn.ws.readyState === WebSocket.OPEN) {
        connected.push({ ip: conn.ip, port: conn.port, alias: conn.alias });
      }
    }
    this.callbacks.onConnectedHostsChanged(connected);
  }

  private emitMergedPeers() {
    const merged = new Map<string, PeerInfo>();
    for (const [id, peer] of this.desktopPeers.entries()) {
      merged.set(id, peer);
    }
    for (const conn of this.connections.values()) {
      for (const peer of conn.peersFromHost) {
        if (peer.id === this.settings.deviceId) continue;
        // Prefer direct desktop peer entries when already known
        if (!merged.has(peer.id)) {
          merged.set(peer.id, {
            ...peer,
            relayHostIp: peer.relayHostIp ?? conn.ip,
            relayHostPort: peer.relayHostPort ?? conn.port,
          });
        }
      }
    }
    const list = Array.from(merged.values()).sort((a, b) =>
      a.alias.toLowerCase().localeCompare(b.alias.toLowerCase())
    );
    this.callbacks.onPeersChanged(list);
  }

  public dispose() {
    this.disposed = true;
    for (const conn of this.connections.values()) {
      conn.closed = true;
      if (conn.pingTimer) clearInterval(conn.pingTimer);
      if (conn.reconnectTimer) clearTimeout(conn.reconnectTimer);
      conn.ws?.close();
    }
    this.connections.clear();
  }
}
