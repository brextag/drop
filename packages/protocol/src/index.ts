export const APP_MAGIC = "drop";
export const PROTOCOL_VERSION = "1.0";
export const DEFAULT_PORT = 53317;
export const PORT_RANGE_END = 53327;
export const PORT_RANGE: readonly [number, number] = [DEFAULT_PORT, PORT_RANGE_END];
export const MULTICAST_ADDR = "224.0.0.167";
export const MDNS_SERVICE_TYPE = "_drop._tcp.local.";

export type DevicePlatform = "windows" | "macos" | "linux" | "ios" | "android" | "unknown";

export type DeviceKind = "desktop" | "mobile";

export type PeerTransport = "direct_http" | "ws_client" | "relay";

export interface PeerInfo {
  id: string;
  alias: string;
  platform: DevicePlatform;
  kind: DeviceKind;
  ip: string;
  port: number;
  transport: PeerTransport;
  /** Desktop host ID that relays this WebSocket peer when discovered via gossip */
  relayHostId?: string | null;
  relayHostIp?: string | null;
  relayHostPort?: number | null;
  protocolVersion: string;
  lastSeenMs: number;
}

export interface InfoResponse {
  app: string;
  protocolVersion: string;
  id: string;
  alias: string;
  platform: DevicePlatform;
  kind: DeviceKind;
  ip: string;
  port: number;
}

export interface FileManifestItem {
  id: string;
  /** Normalized POSIX-style relative path preserving folder structure (e.g. "Photos/trip/a.jpg") */
  relPath: string;
  name: string;
  size: number;
  mimeType: string;
  sha256?: string | null;
}

export interface PrepareRequest {
  sender: PeerInfo;
  /** Present when using /api/v1/relay/prepare for Mobile -> Mobile relay via a Desktop host */
  targetPeerId?: string | null;
  files: FileManifestItem[];
  totalSize: number;
  hasFolders: boolean;
}

export interface PrepareResponse {
  sessionId: string;
  accepted: boolean;
  token: string;
  reason?: string | null;
  /** Present when relay prepare created a reverse-pull offer for targetPeerId */
  offerId?: string | null;
}

export interface TransferOffer {
  offerId: string;
  sessionId: string;
  token: string;
  sender: PeerInfo;
  hostIp: string;
  hostPort: number;
  files: FileManifestItem[];
  totalSize: number;
  hasFolders: boolean;
  isRelay?: boolean;
}

export type TransferDirection = "send" | "receive" | "relay";

export type TransferStatus =
  | "waiting_approval"
  | "transferring"
  | "completed"
  | "declined"
  | "failed"
  | "cancelled";

export interface TransferProgressEvent {
  transferId: string;
  sessionId: string;
  direction: TransferDirection;
  peerId: string;
  peerAlias: string;
  bytesTransferred: number;
  totalBytes: number;
  speedBytesPerSec: number;
  filesCompleted: number;
  totalFiles: number;
  currentFile?: string | null;
  status: TransferStatus;
  error?: string | null;
  savedPaths?: string[];
  timestampMs: number;
}

export type WsClientMessage =
  | { type: "register"; peer: PeerInfo }
  | { type: "ping" }
  | { type: "offer_response"; offerId: string; accepted: boolean; reason?: string }
  | {
      type: "offer_progress";
      offerId: string;
      bytesTransferred: number;
      totalBytes: number;
      filesCompleted: number;
      totalFiles: number;
      currentFile?: string;
    }
  | { type: "offer_complete"; offerId: string; success: boolean; error?: string };

export type WsServerMessage =
  | { type: "registered"; host: InfoResponse; peers: PeerInfo[] }
  | { type: "peers_updated"; peers: PeerInfo[] }
  | { type: "pong" }
  | { type: "transfer_offer"; offer: TransferOffer }
  | { type: "transfer_cancelled"; offerId: string; reason?: string };

export interface QrPayload {
  ip: string;
  port: number;
  alias?: string;
  id?: string;
}

/**
 * Build a compact URI encoded into the Desktop pairing QR code:
 * drop://connect?ip=192.168.1.42&port=53317&alias=MyMac&id=<uuid>
 */
export function buildQrPayload(payload: QrPayload): string {
  const params = new URLSearchParams();
  params.set("ip", payload.ip);
  params.set("port", String(payload.port));
  if (payload.alias) {
    params.set("alias", payload.alias);
  }
  if (payload.id) {
    params.set("id", payload.id);
  }
  return `drop://connect?${params.toString()}`;
}

function isValidIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => {
    if (!/^\d{1,3}$/.test(part)) return false;
    const num = Number(part);
    return num >= 0 && num <= 255;
  });
}

/**
 * Parse a QR payload URI or plain "ip[:port]" / "http://ip:port" string.
 * Returns null if the input cannot be parsed into a valid LAN host and port.
 */
export function parseQrPayload(input: string): QrPayload | null {
  const trimmed = input.trim();
  if (!trimmed) return null;

  // Handle drop://connect?... URI
  if (trimmed.toLowerCase().startsWith("drop://")) {
    try {
      const url = new URL(trimmed);
      if (url.hostname.toLowerCase() !== "connect") return null;
      const ip = url.searchParams.get("ip")?.trim() ?? "";
      const portStr = url.searchParams.get("port")?.trim() ?? String(DEFAULT_PORT);
      const port = Number(portStr);
      if (!isValidIpv4(ip) || !Number.isInteger(port) || port < 1 || port > 65535) {
        return null;
      }
      const alias = url.searchParams.get("alias")?.trim() || undefined;
      const id = url.searchParams.get("id")?.trim() || undefined;
      return { ip, port, alias, id };
    } catch {
      return null;
    }
  }

  // Handle http(s)://ip:port or raw ip[:port]
  const normalized = /^https?:\/\//i.test(trimmed) ? trimmed : `http://${trimmed}`;
  try {
    const url = new URL(normalized);
    const ip = url.hostname.trim();
    const port = url.port ? Number(url.port) : DEFAULT_PORT;
    if (!isValidIpv4(ip) || !Number.isInteger(port) || port < 1 || port > 65535) {
      return null;
    }
    return { ip, port };
  } catch {
    return null;
  }
}

export * from "./format.js";
