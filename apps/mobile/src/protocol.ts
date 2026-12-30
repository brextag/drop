export const APP_MAGIC = "drop";
export const PROTOCOL_VERSION = "1.0";
export const DEFAULT_PORT = 53317;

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
  relPath: string;
  name: string;
  size: number;
  mimeType: string;
  sha256?: string | null;
}

export interface PrepareRequest {
  sender: PeerInfo;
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

export type TransferDirection = "send" | "receive";
export type TransferStatus =
  | "waiting_approval"
  | "transferring"
  | "completed"
  | "declined"
  | "failed"
  | "cancelled";

export interface MobileTransferRecord {
  transferId: string;
  direction: TransferDirection;
  peerId: string;
  peerAlias: string;
  bytesTransferred: number;
  totalBytes: number;
  speedBytesPerSec: number;
  filesCompleted: number;
  totalFiles: number;
  currentFile?: string;
  status: TransferStatus;
  error?: string;
  savedItems: Array<{ uri: string; name: string; mimeType: string }>;
  timestampMs: number;
}

export interface StagedMobileFile {
  id: string;
  uri: string;
  name: string;
  size: number;
  mimeType: string;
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

function isValidIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => {
    if (!/^\d{1,3}$/.test(part)) return false;
    const num = Number(part);
    return num >= 0 && num <= 255;
  });
}

export function parseQrPayload(input: string): QrPayload | null {
  const trimmed = input.trim();
  if (!trimmed) return null;

  if (trimmed.toLowerCase().startsWith("drop://")) {
    try {
      const qIdx = trimmed.indexOf("?");
      const query = qIdx >= 0 ? trimmed.slice(qIdx + 1) : "";
      const params = new URLSearchParams(query);
      const ip = params.get("ip")?.trim() ?? "";
      const port = Number(params.get("port")?.trim() ?? String(DEFAULT_PORT));
      if (!isValidIpv4(ip) || !Number.isInteger(port) || port < 1 || port > 65535) {
        return null;
      }
      return {
        ip,
        port,
        alias: params.get("alias")?.trim() || undefined,
        id: params.get("id")?.trim() || undefined,
      };
    } catch {
      return null;
    }
  }

  const stripped = trimmed.replace(/^https?:\/\//i, "").replace(/\/.*$/, "");
  const [hostPart, portPart] = stripped.split(":");
  const ip = (hostPart ?? "").trim();
  const port = portPart ? Number(portPart) : DEFAULT_PORT;
  if (!isValidIpv4(ip) || !Number.isInteger(port) || port < 1 || port > 65535) {
    return null;
  }
  return { ip, port };
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, exponent);
  if (exponent === 0) return `${Math.round(value)} B`;
  return `${value >= 100 ? value.toFixed(0) : value >= 10 ? value.toFixed(1) : value.toFixed(2)} ${units[exponent]}`;
}

export function formatSpeed(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return "0 B/s";
  return `${formatBytes(bytesPerSec)}/s`;
}

export function getSubnetPrefix(ipv4: string): string | null {
  const parts = ipv4.trim().split(".");
  if (parts.length !== 4) return null;
  const nums = parts.map((p) => (/^\d{1,3}$/.test(p) ? Number(p) : NaN));
  if (nums.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return null;
  return `${nums[0]}.${nums[1]}.${nums[2]}`;
}

export function generateSubnetIps(localIp: string): string[] {
  const prefix = getSubnetPrefix(localIp);
  if (!prefix) return [];
  const ips: string[] = [];
  for (let host = 1; host <= 254; host += 1) {
    const candidate = `${prefix}.${host}`;
    if (candidate !== localIp.trim()) ips.push(candidate);
  }
  return ips;
}

export function makeId(): string {
  return "xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx".replace(/[xy]/g, (c) => {
    const r = (Math.random() * 16) | 0;
    const v = c === "x" ? r : (r & 0x3) | 0x8;
    return v.toString(16);
  });
}
