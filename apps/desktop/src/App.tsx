import React, { useCallback, useEffect, useState } from "react";
import {
  Droplet,
  File as FileIcon,
  Folder,
  FolderPlus,
  QrCode,
  RefreshCw,
  Settings,
  Upload,
  Wifi,
  X,
} from "lucide-react";
import {
  formatBytes,
  type PeerInfo,
  type TransferProgressEvent,
} from "@drop/protocol";
import {
  cancelTransfer,
  clearStagedPaths,
  connectManualPeer,
  getAppState,
  getPeers,
  getQrPayload,
  installContextMenu,
  pickDownloadDirectory,
  pickFilesOrFolders,
  removeStagedPath,
  respondIncoming,
  revealInFolder,
  sendToPeer,
  stagePaths,
  subscribeDropEvents,
  uninstallContextMenu,
  updateSettings,
  type AppStateSnapshot,
  type IncomingRequestEvent,
  type StagedItemPreview,
} from "./lib/api";
import { DeviceCard } from "./components/DeviceCard";
import { IncomingModal } from "./components/IncomingModal";
import { QrPairModal } from "./components/QrPairModal";
import { SettingsDrawer } from "./components/SettingsDrawer";
import { TransferList } from "./components/TransferList";

export function App() {
  const [snapshot, setSnapshot] = useState<AppStateSnapshot | null>(null);
  const [peers, setPeers] = useState<PeerInfo[]>([]);
  const [stagedItems, setStagedItems] = useState<StagedItemPreview[]>([]);
  const [transfers, setTransfers] = useState<TransferProgressEvent[]>([]);
  const [incomingQueue, setIncomingQueue] = useState<IncomingRequestEvent[]>([]);
  const [dragHovering, setDragHovering] = useState(false);
  const [qrOpen, setQrOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [sendingTo, setSendingTo] = useState<string | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3200);
  }, []);

  useEffect(() => {
    let cleanup: (() => void) | undefined;

    (async () => {
      const initial = await getAppState();
      setSnapshot(initial);
      setPeers(initial.peers);
      setStagedItems(initial.stagedItems);

      cleanup = await subscribeDropEvents({
        onPeers: (nextPeers) => setPeers(nextPeers),
        onIncoming: (request) => setIncomingQueue((prev) => [...prev, request]),
        onProgress: (progress) => {
          setTransfers((prev) => {
            const idx = prev.findIndex((t) => t.transferId === progress.transferId);
            if (idx === -1) return [progress, ...prev];
            const copy = [...prev];
            copy[idx] = progress;
            return copy;
          });
        },
        onStagePaths: (items) => {
          setStagedItems(items);
          if (items.length > 0) {
            showToast(`Ready to share ${items.length} item${items.length === 1 ? "" : "s"}`);
          }
        },
        onDragDrop: async (paths, hovering) => {
          setDragHovering(hovering);
          if (paths.length > 0) {
            const next = await stagePaths(paths);
            setStagedItems(next);
          }
        },
      });
    })();

    return () => {
      cleanup?.();
    };
  }, [showToast]);

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      const next = await getPeers();
      setPeers(next);
    } finally {
      setTimeout(() => setRefreshing(false), 350);
    }
  };

  const handlePick = async (directory: boolean) => {
    const selected = await pickFilesOrFolders(directory);
    if (selected.length > 0) {
      const next = await stagePaths(selected);
      setStagedItems(next);
    }
  };

  const handleSendToPeer = async (peer: PeerInfo) => {
    let pathsToSend = stagedItems.map((s) => s.path);
    if (pathsToSend.length === 0) {
      const picked = await pickFilesOrFolders(false);
      if (picked.length === 0) return;
      pathsToSend = picked;
    }

    setSendingTo(peer.id);
    try {
      await sendToPeer(peer.id, pathsToSend);
      showToast(`Sending to ${peer.alias}…`);
      if (stagedItems.length > 0) {
        await clearStagedPaths();
        setStagedItems([]);
      }
    } catch (err) {
      showToast(err instanceof Error ? err.message : String(err));
    } finally {
      setSendingTo(null);
    }
  };

  const handleRespondIncoming = async (requestId: string, accept: boolean) => {
    setIncomingQueue((prev) => prev.filter((r) => r.requestId !== requestId));
    await respondIncoming(requestId, accept);
  };

  const handleClearFinished = () => {
    setTransfers((prev) =>
      prev.filter((t) => t.status === "transferring" || t.status === "waiting_approval")
    );
  };

  const totalStagedBytes = stagedItems.reduce((sum, i) => sum + i.totalSize, 0);
  const totalStagedFiles = stagedItems.reduce((sum, i) => sum + i.fileCount, 0);

  return (
    <div className="relative flex h-full flex-col overflow-hidden text-slate-100">
      {/* Drag-over overlay */}
      {dragHovering && (
        <div className="pointer-events-none fixed inset-0 z-40 flex items-center justify-center bg-sky-500/15 backdrop-blur-xs">
          <div className="rounded-3xl border-2 border-dashed border-sky-400 bg-slate-950/85 px-12 py-10 text-center shadow-2xl">
            <Upload className="mx-auto h-10 w-10 text-sky-300" />
            <div className="mt-3 text-lg font-semibold text-white">Drop files or folders here</div>
            <div className="mt-1 text-sm text-sky-200/80">Then click any nearby device to send</div>
          </div>
        </div>
      )}

      {/* Top Header */}
      <header className="flex items-center justify-between border-b border-slate-800/70 bg-slate-950/40 px-6 py-4 backdrop-blur-md">
        <div className="flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-2xl bg-gradient-to-br from-sky-400 to-indigo-500 shadow-lg shadow-sky-500/20">
            <Droplet className="h-5 w-5 text-white fill-white/25" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-base font-bold tracking-tight text-white">Drop</h1>
              <span className="inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
                <Wifi className="h-3 w-3" />
                {snapshot ? `${snapshot.info.ip}:${snapshot.info.port}` : "Starting…"}
              </span>
            </div>
            <p className="text-xs text-slate-400">
              {snapshot?.settings.alias ?? "Local Wi-Fi"} · Same-network instant transfer
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setQrOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700/80 bg-slate-900/80 px-3 py-2 text-xs font-medium text-slate-200 hover:border-sky-400/50 hover:text-white cursor-pointer"
          >
            <QrCode className="h-4 w-4 text-sky-300" />
            Pair Phone
          </button>
          <button
            type="button"
            onClick={handleRefresh}
            title="Refresh nearby devices"
            className="rounded-xl border border-slate-700/80 bg-slate-900/80 p-2 text-slate-300 hover:border-sky-400/50 hover:text-white cursor-pointer"
          >
            <RefreshCw className={`h-4 w-4 ${refreshing ? "animate-spin text-sky-300" : ""}`} />
          </button>
          <button
            type="button"
            onClick={() => setSettingsOpen(true)}
            title="Settings & Right-Click Menu"
            className="rounded-xl border border-slate-700/80 bg-slate-900/80 p-2 text-slate-300 hover:border-sky-400/50 hover:text-white cursor-pointer"
          >
            <Settings className="h-4 w-4" />
          </button>
        </div>
      </header>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto px-6 py-6">
        <div className="mx-auto max-w-4xl">
          {/* Staged Files / Drop Zone */}
          {stagedItems.length > 0 ? (
            <section className="mb-6 rounded-2xl border border-sky-400/40 bg-sky-500/8 p-4 shadow-[0_0_30px_rgba(56,189,248,0.08)]">
              <div className="flex items-center justify-between">
                <div>
                  <h2 className="text-sm font-semibold text-white">
                    Ready to send ({totalStagedFiles} file{totalStagedFiles === 1 ? "" : "s"} ·{" "}
                    {formatBytes(totalStagedBytes)})
                  </h2>
                  <p className="text-xs text-sky-200/80">
                    Click any device below to transfer immediately over Wi-Fi
                  </p>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => handlePick(false)}
                    className="rounded-xl bg-slate-900/80 px-3 py-1.5 text-xs font-medium text-slate-200 hover:bg-slate-800 cursor-pointer"
                  >
                    + Files
                  </button>
                  <button
                    type="button"
                    onClick={async () => {
                      await clearStagedPaths();
                      setStagedItems([]);
                    }}
                    className="rounded-xl px-2.5 py-1.5 text-xs text-slate-400 hover:bg-slate-800 hover:text-white cursor-pointer"
                  >
                    Clear
                  </button>
                </div>
              </div>

              <div className="mt-3 flex flex-wrap gap-2">
                {stagedItems.map((item) => (
                  <div
                    key={item.path}
                    className="flex items-center gap-2 rounded-xl border border-slate-700/80 bg-slate-900/90 px-3 py-1.5 text-xs"
                  >
                    {item.isDir ? (
                      <Folder className="h-3.5 w-3.5 text-amber-300" />
                    ) : (
                      <FileIcon className="h-3.5 w-3.5 text-sky-300" />
                    )}
                    <span className="max-w-[200px] truncate font-medium text-slate-100">
                      {item.name}
                    </span>
                    <span className="text-slate-400">{formatBytes(item.totalSize)}</span>
                    <button
                      type="button"
                      onClick={async () => {
                        const updated = await removeStagedPath(item.path);
                        setStagedItems(updated);
                      }}
                      className="text-slate-500 hover:text-rose-300 cursor-pointer"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ))}
              </div>
            </section>
          ) : (
            <section className="mb-6 flex flex-col items-center justify-between gap-4 rounded-2xl border border-dashed border-slate-700/80 bg-slate-900/40 px-6 py-5 sm:flex-row">
              <div className="flex items-center gap-3.5">
                <div className="flex h-11 w-11 items-center justify-center rounded-2xl bg-slate-800/90 text-sky-300">
                  <Upload className="h-5 w-5" />
                </div>
                <div>
                  <h2 className="text-sm font-semibold text-slate-100">
                    Drag files or folders here — or right-click in{" "}
                    {snapshot?.contextMenu.osLabel ?? "File Explorer"}
                  </h2>
                  <p className="text-xs text-slate-400">
                    Transfers go directly over local Wi-Fi at full LAN speed. No cloud, no limits.
                  </p>
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <button
                  type="button"
                  onClick={() => handlePick(false)}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-gradient-to-r from-sky-500 to-indigo-500 px-3.5 py-2 text-xs font-semibold text-white shadow-md shadow-sky-500/20 hover:brightness-110 cursor-pointer"
                >
                  <FileIcon className="h-3.5 w-3.5" />
                  Select Files
                </button>
                <button
                  type="button"
                  onClick={() => handlePick(true)}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800/90 px-3.5 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700 cursor-pointer"
                >
                  <FolderPlus className="h-3.5 w-3.5" />
                  Folder
                </button>
              </div>
            </section>
          )}

          {/* Nearby Devices */}
          <section>
            <div className="mb-3 flex items-center justify-between">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
                Nearby Devices ({peers.length})
              </h2>
              {snapshot && !snapshot.contextMenu.installed && (
                <button
                  type="button"
                  onClick={() => setSettingsOpen(true)}
                  className="text-xs font-medium text-sky-400 hover:text-sky-300 cursor-pointer"
                >
                  Enable right-click menu →
                </button>
              )}
            </div>

            {peers.length === 0 ? (
              <div className="relative flex flex-col items-center justify-center overflow-hidden rounded-3xl border border-slate-800/80 bg-slate-900/40 px-6 py-16 text-center">
                <div className="relative flex h-24 w-24 items-center justify-center">
                  <span className="animate-radar absolute inset-0 rounded-full border border-sky-400/40" />
                  <span className="animate-radar-delay absolute inset-0 rounded-full border border-indigo-400/40" />
                  <div className="relative flex h-14 w-14 items-center justify-center rounded-2xl bg-gradient-to-br from-sky-500/20 to-indigo-500/20 ring-1 ring-sky-400/30">
                    <Wifi className="h-6 w-6 text-sky-300" />
                  </div>
                </div>
                <h3 className="mt-5 text-sm font-semibold text-slate-100">
                  Scanning your Wi-Fi for Drop devices…
                </h3>
                <p className="mt-1.5 max-w-sm text-xs leading-relaxed text-slate-400">
                  Open Drop on another Windows/Mac computer or open the Drop app in Expo Go on your
                  iPhone or Android phone connected to the same Wi-Fi.
                </p>
                <button
                  type="button"
                  onClick={() => setQrOpen(true)}
                  className="mt-5 inline-flex items-center gap-2 rounded-xl border border-sky-500/40 bg-sky-500/10 px-4 py-2 text-xs font-semibold text-sky-300 hover:bg-sky-500/20 cursor-pointer"
                >
                  <QrCode className="h-4 w-4" />
                  Connect phone with QR code
                </button>
              </div>
            ) : (
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                {peers.map((peer) => (
                  <DeviceCard
                    key={peer.id}
                    peer={peer}
                    hasStagedItems={stagedItems.length > 0}
                    sending={sendingTo === peer.id}
                    onSend={handleSendToPeer}
                  />
                ))}
              </div>
            )}
          </section>

          {/* Transfers */}
          <TransferList
            transfers={transfers}
            onCancel={(id) => void cancelTransfer(id)}
            onReveal={(p) => void revealInFolder(p)}
            onClearFinished={handleClearFinished}
          />
        </div>
      </main>

      {/* Modals & Drawers */}
      <IncomingModal request={incomingQueue[0] ?? null} onRespond={handleRespondIncoming} />

      <QrPairModal
        open={qrOpen}
        qrUri={snapshot?.qrUri ?? ""}
        ip={snapshot?.info.ip ?? ""}
        port={snapshot?.info.port ?? 53317}
        onClose={() => setQrOpen(false)}
      />

      {snapshot && (
        <SettingsDrawer
          open={settingsOpen}
          settings={snapshot.settings}
          contextMenu={snapshot.contextMenu}
          onClose={() => setSettingsOpen(false)}
          onSaveSettings={async (patch) => {
            const updated = await updateSettings(patch);
            const qrUri = patch.alias !== undefined ? await getQrPayload() : undefined;
            setSnapshot((prev) =>
              prev
                ? {
                    ...prev,
                    settings: updated,
                    info: { ...prev.info, alias: updated.alias },
                    qrUri: qrUri ?? prev.qrUri,
                  }
                : prev
            );
          }}
          onPickDownloadDir={async () => {
            const dir = await pickDownloadDirectory(snapshot.settings.downloadDir);
            if (dir) {
              const updated = await updateSettings({ downloadDir: dir });
              setSnapshot((prev) => (prev ? { ...prev, settings: updated } : prev));
            }
          }}
          onToggleContextMenu={async (install) => {
            const status = install ? await installContextMenu() : await uninstallContextMenu();
            setSnapshot((prev) => (prev ? { ...prev, contextMenu: status } : prev));
          }}
          onManualConnect={async (ip, port) => {
            await connectManualPeer(ip, port);
            const next = await getPeers();
            setPeers(next);
          }}
        />
      )}

      {/* Subtle Toast */}
      {toast && (
        <div className="fixed bottom-5 left-1/2 z-50 -translate-x-1/2 rounded-full border border-slate-700 bg-slate-900/95 px-4 py-2 text-xs font-medium text-sky-200 shadow-xl">
          {toast}
        </div>
      )}
    </div>
  );
}

export default App;
