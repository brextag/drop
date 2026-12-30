import type {
  FileManifestItem,
  InfoResponse,
  PeerInfo,
  TransferProgressEvent,
} from "@drop/protocol";

export interface DesktopSettings {
  deviceId: string;
  alias: string;
  downloadDir: string;
  autoAccept: boolean;
  minimizeToTray: boolean;
}

export interface ContextMenuStatus {
  supported: boolean;
  installed: boolean;
  osLabel: string;
  menuLabel: string;
  instructions: string;
}

export interface StagedItemPreview {
  path: string;
  name: string;
  isDir: boolean;
  fileCount: number;
  totalSize: number;
}

export interface IncomingRequestEvent {
  requestId: string;
  sessionId: string;
  sender: PeerInfo;
  files: FileManifestItem[];
  totalSize: number;
  hasFolders: boolean;
  timestampMs: number;
}

export interface AppStateSnapshot {
  info: InfoResponse;
  settings: DesktopSettings;
  peers: PeerInfo[];
  contextMenu: ContextMenuStatus;
  qrUri: string;
  stagedItems: StagedItemPreview[];
}

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function getAppState(): Promise<AppStateSnapshot> {
  if (!isTauri()) {
    return {
      info: {
        app: "drop",
        protocolVersion: "1.0",
        id: "preview-id",
        alias: "Drop Preview",
        platform: "macos",
        kind: "desktop",
        ip: "192.168.1.42",
        port: 53317,
      },
      settings: {
        deviceId: "preview-id",
        alias: "Drop Preview",
        downloadDir: "~/Downloads/Drop",
        autoAccept: false,
        minimizeToTray: true,
      },
      peers: [],
      contextMenu: {
        supported: true,
        installed: false,
        osLabel: "Desktop Preview",
        menuLabel: "Share with Drop",
        instructions: "Run via `npm run dev:desktop` to enable live OS integration.",
      },
      qrUri: "drop://connect?ip=192.168.1.42&port=53317&alias=Drop+Preview&id=preview-id",
      stagedItems: [],
    };
  }
  return tauriInvoke<AppStateSnapshot>("get_app_state");
}

export async function getPeers(): Promise<PeerInfo[]> {
  if (!isTauri()) return [];
  return tauriInvoke<PeerInfo[]>("get_peers");
}

export async function stagePaths(paths: string[]): Promise<StagedItemPreview[]> {
  if (!isTauri()) return [];
  return tauriInvoke<StagedItemPreview[]>("stage_paths", { paths });
}

export async function removeStagedPath(path: string): Promise<StagedItemPreview[]> {
  if (!isTauri()) return [];
  return tauriInvoke<StagedItemPreview[]>("remove_staged_path", { path });
}

export async function clearStagedPaths(): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke("clear_staged_paths");
}

export async function sendToPeer(peerId: string, paths: string[]): Promise<string> {
  return tauriInvoke<string>("send_to_peer", { peerId, paths });
}

export async function respondIncoming(requestId: string, accept: boolean): Promise<boolean> {
  if (!isTauri()) return false;
  return tauriInvoke<boolean>("respond_incoming", { requestId, accept });
}

export async function cancelTransfer(transferId: string): Promise<boolean> {
  if (!isTauri()) return false;
  return tauriInvoke<boolean>("cancel_transfer", { transferId });
}

export async function connectManualPeer(ip: string, port: number): Promise<PeerInfo> {
  return tauriInvoke<PeerInfo>("connect_manual_peer", { ip, port });
}

export async function updateSettings(patch: {
  alias?: string;
  downloadDir?: string;
  autoAccept?: boolean;
  minimizeToTray?: boolean;
}): Promise<DesktopSettings> {
  return tauriInvoke<DesktopSettings>("update_settings", patch);
}

export async function installContextMenu(): Promise<ContextMenuStatus> {
  return tauriInvoke<ContextMenuStatus>("install_context_menu_cmd");
}

export async function uninstallContextMenu(): Promise<ContextMenuStatus> {
  return tauriInvoke<ContextMenuStatus>("uninstall_context_menu_cmd");
}

export async function revealInFolder(path: string): Promise<void> {
  if (!isTauri()) return;
  await tauriInvoke("reveal_in_folder", { path });
}

export async function getQrPayload(): Promise<string> {
  if (!isTauri()) {
    return "drop://connect?ip=192.168.1.42&port=53317&alias=Drop+Preview&id=preview-id";
  }
  return tauriInvoke<string>("get_qr_payload");
}

export async function pickFilesOrFolders(directory: boolean): Promise<string[]> {
  if (!isTauri()) return [];
  const { open } = await import("@tauri-apps/plugin-dialog");
  const selected = await open({
    multiple: true,
    directory,
    title: directory ? "Select folders to send with Drop" : "Select files to send with Drop",
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickDownloadDirectory(defaultPath?: string): Promise<string | null> {
  if (!isTauri()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const selected = await open({
    multiple: false,
    directory: true,
    defaultPath,
    title: "Choose Drop download folder",
  });
  return typeof selected === "string" ? selected : null;
}

export async function subscribeDropEvents(handlers: {
  onPeers: (peers: PeerInfo[]) => void;
  onIncoming: (request: IncomingRequestEvent) => void;
  onProgress: (progress: TransferProgressEvent) => void;
  onStagePaths: (items: StagedItemPreview[]) => void;
  onDragDrop?: (paths: string[], hovering: boolean) => void;
}): Promise<() => void> {
  if (!isTauri()) {
    return () => {};
  }

  const { listen } = await import("@tauri-apps/api/event");
  const { getCurrentWebview } = await import("@tauri-apps/api/webview");

  const unlisteners: Array<() => void> = [];
  unlisteners.push(await listen<PeerInfo[]>("drop:peers", (e) => handlers.onPeers(e.payload)));
  unlisteners.push(
    await listen<IncomingRequestEvent>("drop:incoming", (e) => handlers.onIncoming(e.payload))
  );
  unlisteners.push(
    await listen<TransferProgressEvent>("drop:progress", (e) => handlers.onProgress(e.payload))
  );
  unlisteners.push(
    await listen<StagedItemPreview[]>("drop:stage-paths", (e) => handlers.onStagePaths(e.payload))
  );

  if (handlers.onDragDrop) {
    const webview = getCurrentWebview();
    unlisteners.push(
      await webview.onDragDropEvent((event) => {
        if (event.payload.type === "over" || event.payload.type === "enter") {
          handlers.onDragDrop?.([], true);
        } else if (event.payload.type === "drop") {
          handlers.onDragDrop?.(event.payload.paths, false);
        } else {
          handlers.onDragDrop?.([], false);
        }
      })
    );
  }

  return () => {
    unlisteners.forEach((fn) => fn());
  };
}
