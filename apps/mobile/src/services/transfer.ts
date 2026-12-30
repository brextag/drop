import { Directory, File, Paths, UploadType } from "expo-file-system";
import * as MediaLibrary from "expo-media-library";
import * as Sharing from "expo-sharing";
import {
  makeId,
  type FileManifestItem,
  type MobileTransferRecord,
  type PeerInfo,
  type PrepareRequest,
  type PrepareResponse,
  type StagedMobileFile,
  type TransferOffer,
} from "../protocol";
import type { DropDiscoveryManager } from "./discovery";
import { buildLocalPeerInfo, type MobileSettings } from "./identity";

function sanitizeFileName(raw: string): string {
  const leaf = raw.split(/[\\/]/).pop() ?? "file";
  const cleaned = leaf.replace(/[<>:"/\\|?*\u0000-\u001F]/g, "_").trim();
  return cleaned || "file";
}

function ensureReceivedDir(): Directory {
  const dir = new Directory(Paths.document, "drop-received");
  if (!dir.exists) {
    dir.create({ intermediates: true, idempotent: true });
  }
  return dir;
}

function buildUniqueDestination(dir: Directory, rawName: string): File {
  const safe = sanitizeFileName(rawName);
  const first = new File(dir, safe);
  if (!first.exists) return first;

  const dotIdx = safe.lastIndexOf(".");
  const stem = dotIdx > 0 ? safe.slice(0, dotIdx) : safe;
  const ext = dotIdx > 0 ? safe.slice(dotIdx) : "";
  for (let i = 1; i < 1000; i += 1) {
    const candidate = new File(dir, `${stem} (${i})${ext}`);
    if (!candidate.exists) return candidate;
  }
  return new File(dir, `${Date.now()}-${safe}`);
}

export async function sendFilesToPeer(options: {
  peer: PeerInfo;
  files: StagedMobileFile[];
  settings: MobileSettings;
  discovery: DropDiscoveryManager;
  onUpdate: (record: MobileTransferRecord) => void;
}): Promise<void> {
  const { peer, files, settings, discovery, onUpdate } = options;
  const transferId = makeId();
  const isRelay = peer.transport !== "direct_http";

  const targetHostIp = isRelay
    ? peer.relayHostIp ?? discovery.getPrimaryDesktopHost()?.ip
    : peer.ip;
  const targetHostPort = isRelay
    ? peer.relayHostPort ?? discovery.getPrimaryDesktopHost()?.port
    : peer.port;

  if (!targetHostIp || !targetHostPort) {
    onUpdate({
      transferId,
      direction: "send",
      peerId: peer.id,
      peerAlias: peer.alias,
      bytesTransferred: 0,
      totalBytes: files.reduce((s, f) => s + f.size, 0),
      speedBytesPerSec: 0,
      filesCompleted: 0,
      totalFiles: files.length,
      status: "failed",
      error: "No Drop desktop hub available on Wi-Fi to relay to this phone.",
      savedItems: [],
      timestampMs: Date.now(),
    });
    return;
  }

  const resolvedFiles: StagedMobileFile[] = files.map((f) => {
    try {
      const actualSize = new File(f.uri).size;
      if (typeof actualSize === "number" && actualSize > 0) {
        return { ...f, size: actualSize };
      }
    } catch {
      // Fall back to picker-reported size if unreadable
    }
    return f;
  });

  const manifest: FileManifestItem[] = resolvedFiles.map((f) => ({
    id: f.id,
    relPath: sanitizeFileName(f.name),
    name: f.name,
    size: f.size,
    mimeType: f.mimeType || "application/octet-stream",
  }));
  const totalBytes = manifest.reduce((s, f) => s + f.size, 0);

  onUpdate({
    transferId,
    direction: "send",
    peerId: peer.id,
    peerAlias: peer.alias,
    bytesTransferred: 0,
    totalBytes,
    speedBytesPerSec: 0,
    filesCompleted: 0,
    totalFiles: resolvedFiles.length,
    currentFile: resolvedFiles[0]?.name,
    status: "waiting_approval",
    savedItems: [],
    timestampMs: Date.now(),
  });

  const baseUrl = `http://${targetHostIp}:${targetHostPort}`;
  const prepareUrl = isRelay ? `${baseUrl}/api/v1/relay/prepare` : `${baseUrl}/api/v1/prepare`;
  const uploadPath = isRelay ? "/api/v1/relay/upload" : "/api/v1/upload";

  const prepareReq: PrepareRequest = {
    sender: buildLocalPeerInfo(settings, discovery.getLocalIp()),
    targetPeerId: isRelay ? peer.id : null,
    files: manifest,
    totalSize: totalBytes,
    hasFolders: false,
  };

  let prep: PrepareResponse;
  try {
    const resp = await fetch(prepareUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(prepareReq),
    });

    if (resp.status === 403) {
      onUpdate({
        transferId,
        direction: "send",
        peerId: peer.id,
        peerAlias: peer.alias,
        bytesTransferred: 0,
        totalBytes,
        speedBytesPerSec: 0,
        filesCompleted: 0,
        totalFiles: files.length,
        status: "declined",
        error: "Declined by recipient",
        savedItems: [],
        timestampMs: Date.now(),
      });
      return;
    }

    if (!resp.ok) {
      const text = await resp.text().catch(() => "");
      throw new Error(text || `Server returned ${resp.status}`);
    }
    prep = (await resp.json()) as PrepareResponse;
    if (!prep.accepted) {
      onUpdate({
        transferId,
        direction: "send",
        peerId: peer.id,
        peerAlias: peer.alias,
        bytesTransferred: 0,
        totalBytes,
        speedBytesPerSec: 0,
        filesCompleted: 0,
        totalFiles: files.length,
        status: "declined",
        error: prep.reason ?? "Declined",
        savedItems: [],
        timestampMs: Date.now(),
      });
      return;
    }
  } catch (err) {
    onUpdate({
      transferId,
      direction: "send",
      peerId: peer.id,
      peerAlias: peer.alias,
      bytesTransferred: 0,
      totalBytes,
      speedBytesPerSec: 0,
      filesCompleted: 0,
      totalFiles: files.length,
      status: "failed",
      error: err instanceof Error ? err.message : "Could not reach device",
      savedItems: [],
      timestampMs: Date.now(),
    });
    return;
  }

  const startedAt = Date.now();
  let completedBytes = 0;
  let filesCompleted = 0;

  try {
    for (const fileItem of resolvedFiles) {
      const uploadUrl =
        `${baseUrl}${uploadPath}?sessionId=${encodeURIComponent(prep.sessionId)}` +
        `&fileId=${encodeURIComponent(fileItem.id)}` +
        `&token=${encodeURIComponent(prep.token)}`;

      const localFile = new File(fileItem.uri);
      const task = localFile.createUploadTask(uploadUrl, {
        httpMethod: "POST",
        uploadType: UploadType.BINARY_CONTENT,
        mimeType: fileItem.mimeType || "application/octet-stream",
        headers: {
          "Content-Type": fileItem.mimeType || "application/octet-stream",
        },
        sessionType: "foreground",
        onProgress: ({ bytesSent }) => {
          const aggregate = completedBytes + bytesSent;
          const elapsedSec = Math.max((Date.now() - startedAt) / 1000, 0.05);
          onUpdate({
            transferId,
            direction: "send",
            peerId: peer.id,
            peerAlias: peer.alias,
            bytesTransferred: aggregate,
            totalBytes: Math.max(totalBytes, aggregate),
            speedBytesPerSec: aggregate / elapsedSec,
            filesCompleted,
            totalFiles: files.length,
            currentFile: fileItem.name,
            status: "transferring",
            savedItems: [],
            timestampMs: startedAt,
          });
        },
      });

      const result = await task.uploadAsync();
      if (!result || result.status < 200 || result.status >= 300) {
        throw new Error(
          result?.body || `Upload failed for ${fileItem.name} (${result?.status ?? "cancelled"})`
        );
      }

      completedBytes += fileItem.size;
      filesCompleted += 1;
    }

    const elapsedSec = Math.max((Date.now() - startedAt) / 1000, 0.05);
    onUpdate({
      transferId,
      direction: "send",
      peerId: peer.id,
      peerAlias: peer.alias,
      bytesTransferred: Math.max(completedBytes, totalBytes),
      totalBytes,
      speedBytesPerSec: Math.max(completedBytes, totalBytes) / elapsedSec,
      filesCompleted,
      totalFiles: files.length,
      status: "completed",
      savedItems: [],
      timestampMs: Date.now(),
    });
  } catch (err) {
    onUpdate({
      transferId,
      direction: "send",
      peerId: peer.id,
      peerAlias: peer.alias,
      bytesTransferred: completedBytes,
      totalBytes,
      speedBytesPerSec: 0,
      filesCompleted,
      totalFiles: files.length,
      status: "failed",
      error: err instanceof Error ? err.message : "Transfer failed",
      savedItems: [],
      timestampMs: Date.now(),
    });
  }
}

export async function downloadOfferFromHost(options: {
  offer: TransferOffer;
  asZip: boolean;
  autoSaveMedia: boolean;
  discovery: DropDiscoveryManager;
  onUpdate: (record: MobileTransferRecord) => void;
}): Promise<void> {
  const { offer, asZip, autoSaveMedia, discovery, onUpdate } = options;
  const transferId = makeId();
  const baseUrl = `http://${offer.hostIp}:${offer.hostPort}`;
  const receivedDir = ensureReceivedDir();
  const startedAt = Date.now();

  discovery.sendWsMessage(offer.hostIp, offer.hostPort, {
    type: "offer_response",
    offerId: offer.offerId,
    accepted: true,
  });

  const savedItems: Array<{ uri: string; name: string; mimeType: string }> = [];
  let completedBytes = 0;
  let filesCompleted = 0;
  const totalItems = asZip ? 1 : offer.files.length;

  try {
    if (asZip) {
      const zipName = `drop-${offer.sender.alias.replace(/[^a-zA-Z0-9_-]/g, "_") || "files"}.zip`;
      const dest = buildUniqueDestination(receivedDir, zipName);
      const url = `${baseUrl}/api/v1/offers/${encodeURIComponent(offer.offerId)}/zip?token=${encodeURIComponent(offer.token)}`;

      const task = File.createDownloadTask(url, dest, {
        sessionType: "foreground",
        onProgress: ({ bytesWritten, totalBytes }) => {
          const elapsedSec = Math.max((Date.now() - startedAt) / 1000, 0.05);
          const expected = totalBytes > 0 ? totalBytes : offer.totalSize;
          onUpdate({
            transferId,
            direction: "receive",
            peerId: offer.sender.id,
            peerAlias: offer.sender.alias,
            bytesTransferred: bytesWritten,
            totalBytes: expected,
            speedBytesPerSec: bytesWritten / elapsedSec,
            filesCompleted: 0,
            totalFiles: 1,
            currentFile: zipName,
            status: "transferring",
            savedItems: [],
            timestampMs: startedAt,
          });
          discovery.sendWsMessage(offer.hostIp, offer.hostPort, {
            type: "offer_progress",
            offerId: offer.offerId,
            bytesTransferred: bytesWritten,
            totalBytes: expected,
            filesCompleted: 0,
            totalFiles: 1,
            currentFile: zipName,
          });
        },
      });

      const file = await task.downloadAsync();
      if (!file) throw new Error("ZIP download cancelled");
      savedItems.push({ uri: file.uri, name: dest.name, mimeType: "application/zip" });
      completedBytes = offer.totalSize;
      filesCompleted = 1;
    } else {
      for (const item of offer.files) {
        const dest = buildUniqueDestination(receivedDir, item.name);
        const url =
          `${baseUrl}/api/v1/offers/${encodeURIComponent(offer.offerId)}` +
          `/files/${encodeURIComponent(item.id)}?token=${encodeURIComponent(offer.token)}`;

        const task = File.createDownloadTask(url, dest, {
          sessionType: "foreground",
          onProgress: ({ bytesWritten }) => {
            const agg = completedBytes + bytesWritten;
            const elapsedSec = Math.max((Date.now() - startedAt) / 1000, 0.05);
            onUpdate({
              transferId,
              direction: "receive",
              peerId: offer.sender.id,
              peerAlias: offer.sender.alias,
              bytesTransferred: agg,
              totalBytes: Math.max(offer.totalSize, agg),
              speedBytesPerSec: agg / elapsedSec,
              filesCompleted,
              totalFiles: totalItems,
              currentFile: item.name,
              status: "transferring",
              savedItems: [],
              timestampMs: startedAt,
            });
          },
        });

        const file = await task.downloadAsync();
        if (!file) throw new Error(`Download cancelled for ${item.name}`);

        savedItems.push({
          uri: file.uri,
          name: dest.name,
          mimeType: item.mimeType || "application/octet-stream",
        });

        if (
          autoSaveMedia &&
          (item.mimeType.startsWith("image/") || item.mimeType.startsWith("video/"))
        ) {
          try {
            await saveUriToPhotos(file.uri);
          } catch {
            // Leave file saved in Drop folder even if Photos permission denied
          }
        }

        completedBytes += item.size;
        filesCompleted += 1;
      }
    }

    discovery.sendWsMessage(offer.hostIp, offer.hostPort, {
      type: "offer_complete",
      offerId: offer.offerId,
      success: true,
    });

    const elapsedSec = Math.max((Date.now() - startedAt) / 1000, 0.05);
    onUpdate({
      transferId,
      direction: "receive",
      peerId: offer.sender.id,
      peerAlias: offer.sender.alias,
      bytesTransferred: Math.max(completedBytes, offer.totalSize),
      totalBytes: offer.totalSize,
      speedBytesPerSec: Math.max(completedBytes, offer.totalSize) / elapsedSec,
      filesCompleted,
      totalFiles: totalItems,
      status: "completed",
      savedItems,
      timestampMs: Date.now(),
    });
  } catch (err) {
    const msg = err instanceof Error ? err.message : "Download failed";
    discovery.sendWsMessage(offer.hostIp, offer.hostPort, {
      type: "offer_complete",
      offerId: offer.offerId,
      success: false,
      error: msg,
    });
    onUpdate({
      transferId,
      direction: "receive",
      peerId: offer.sender.id,
      peerAlias: offer.sender.alias,
      bytesTransferred: completedBytes,
      totalBytes: offer.totalSize,
      speedBytesPerSec: 0,
      filesCompleted,
      totalFiles: totalItems,
      status: "failed",
      error: msg,
      savedItems,
      timestampMs: Date.now(),
    });
  }
}

export async function shareSavedFile(uri: string, mimeType?: string): Promise<void> {
  const available = await Sharing.isAvailableAsync();
  if (!available) return;
  await Sharing.shareAsync(uri, mimeType ? { mimeType } : undefined);
}

export async function saveUriToPhotos(uri: string): Promise<boolean> {
  const { granted } = await MediaLibrary.requestPermissionsAsync();
  if (!granted) return false;
  await MediaLibrary.saveToLibraryAsync(uri);
  return true;
}
