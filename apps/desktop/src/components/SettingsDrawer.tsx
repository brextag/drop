import React, { useState } from "react";
import { Folder, MousePointerClick, Plus, Trash2, X } from "lucide-react";
import type { ContextMenuStatus, DesktopSettings } from "../lib/api";

interface SettingsDrawerProps {
  open: boolean;
  settings: DesktopSettings;
  contextMenu: ContextMenuStatus;
  onClose: () => void;
  onSaveSettings: (patch: {
    alias?: string;
    downloadDir?: string;
    autoAccept?: boolean;
    minimizeToTray?: boolean;
  }) => Promise<void>;
  onPickDownloadDir: () => Promise<void>;
  onToggleContextMenu: (install: boolean) => Promise<void>;
  onManualConnect: (ip: string, port: number) => Promise<void>;
}

export const SettingsDrawer: React.FC<SettingsDrawerProps> = ({
  open,
  settings,
  contextMenu,
  onClose,
  onSaveSettings,
  onPickDownloadDir,
  onToggleContextMenu,
  onManualConnect,
}) => {
  const [alias, setAlias] = useState(settings.alias);
  const [manualAddr, setManualAddr] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  React.useEffect(() => {
    setAlias(settings.alias);
  }, [settings.alias]);

  if (!open) return null;

  const runAction = async (fn: () => Promise<void>, successMsg?: string) => {
    setBusy(true);
    setMessage(null);
    try {
      await fn();
      if (successMsg) setMessage(successMsg);
    } catch (err) {
      setMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-slate-950/60 backdrop-blur-xs">
      <div className="flex h-full w-full max-w-sm flex-col border-l border-slate-800 bg-[#0d1424] p-5 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 pb-4">
          <h2 className="text-base font-semibold text-white">Settings</h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="mt-5 flex-1 space-y-6 overflow-y-auto pr-1">
          {/* Device Name */}
          <div>
            <label className="text-xs font-medium text-slate-400">Device Name</label>
            <div className="mt-1.5 flex gap-2">
              <input
                value={alias}
                onChange={(e) => setAlias(e.target.value)}
                className="flex-1 rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-sm text-slate-100 outline-none focus:border-sky-400"
                placeholder="My Computer"
              />
              <button
                type="button"
                disabled={busy}
                onClick={() => runAction(() => onSaveSettings({ alias }), "Device name saved")}
                className="rounded-xl bg-sky-500/20 px-3.5 py-2 text-xs font-semibold text-sky-300 hover:bg-sky-500/30 cursor-pointer"
              >
                Save
              </button>
            </div>
          </div>

          {/* Download Folder */}
          <div>
            <label className="text-xs font-medium text-slate-400">Save Received Files To</label>
            <div className="mt-1.5 flex items-center gap-2 rounded-xl border border-slate-700 bg-slate-900 px-3 py-2">
              <span className="flex-1 truncate font-mono text-xs text-slate-300">
                {settings.downloadDir}
              </span>
              <button
                type="button"
                onClick={() => runAction(onPickDownloadDir)}
                className="flex items-center gap-1 rounded-lg bg-slate-800 px-2.5 py-1 text-xs font-medium text-slate-200 hover:bg-slate-700 cursor-pointer"
              >
                <Folder className="w-3.5 h-3.5" />
                Change
              </button>
            </div>
          </div>

          {/* Toggles */}
          <div className="space-y-3">
            <label className="flex items-center justify-between rounded-xl border border-slate-800 bg-slate-900/70 px-3.5 py-3 cursor-pointer">
              <div>
                <div className="text-xs font-semibold text-slate-200">Auto-accept transfers</div>
                <div className="text-[11px] text-slate-400">Skip confirmation popup on trusted Wi-Fi</div>
              </div>
              <input
                type="checkbox"
                checked={settings.autoAccept}
                onChange={(e) => runAction(() => onSaveSettings({ autoAccept: e.target.checked }))}
                className="h-4 w-4 accent-sky-500"
              />
            </label>

            <label className="flex items-center justify-between rounded-xl border border-slate-800 bg-slate-900/70 px-3.5 py-3 cursor-pointer">
              <div>
                <div className="text-xs font-semibold text-slate-200">Keep running in tray</div>
                <div className="text-[11px] text-slate-400">Stay discoverable when window is closed</div>
              </div>
              <input
                type="checkbox"
                checked={settings.minimizeToTray}
                onChange={(e) =>
                  runAction(() => onSaveSettings({ minimizeToTray: e.target.checked }))
                }
                className="h-4 w-4 accent-sky-500"
              />
            </label>
          </div>

          {/* Right-Click Context Menu */}
          <div className="rounded-2xl border border-sky-500/25 bg-sky-500/5 p-4">
            <div className="flex items-center gap-2">
              <MousePointerClick className="w-4 h-4 text-sky-300" />
              <div className="text-xs font-semibold text-white">
                {contextMenu.osLabel} Right-Click Menu
              </div>
            </div>
            <p className="mt-1.5 text-[11px] leading-relaxed text-slate-300">
              {contextMenu.instructions}
            </p>
            <div className="mt-3 flex items-center justify-between">
              <span
                className={`text-[11px] font-medium ${
                  contextMenu.installed ? "text-emerald-300" : "text-slate-400"
                }`}
              >
                {contextMenu.installed ? "Enabled" : "Not installed"}
              </span>
              {contextMenu.installed ? (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    runAction(() => onToggleContextMenu(false), "Right-click menu removed")
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-rose-500/15 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/25 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  Remove
                </button>
              ) : (
                <button
                  type="button"
                  disabled={busy}
                  onClick={() =>
                    runAction(() => onToggleContextMenu(true), "Added 'Share with Drop'!")
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-sky-500 px-3 py-1.5 text-xs font-semibold text-white hover:bg-sky-400 cursor-pointer"
                >
                  <Plus className="w-3.5 h-3.5" />
                  Enable Menu
                </button>
              )}
            </div>
          </div>

          {/* Manual Connect Fallback */}
          <div>
            <label className="text-xs font-medium text-slate-400">Add Device by IP</label>
            <div className="mt-1.5 flex gap-2">
              <input
                value={manualAddr}
                onChange={(e) => setManualAddr(e.target.value)}
                placeholder="192.168.1.50:53317"
                className="flex-1 rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 font-mono text-xs text-slate-100 outline-none focus:border-sky-400"
              />
              <button
                type="button"
                disabled={busy || !manualAddr.trim()}
                onClick={() => {
                  const [ip, portStr] = manualAddr.trim().split(":");
                  const port = portStr ? Number(portStr) : 53317;
                  runAction(async () => {
                    await onManualConnect(ip, port);
                    setManualAddr("");
                  }, "Connected to device");
                }}
                className="rounded-xl bg-slate-800 px-3.5 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-50 cursor-pointer"
              >
                Add
              </button>
            </div>
          </div>

          {message && (
            <div className="rounded-xl border border-slate-700 bg-slate-900 px-3 py-2 text-xs text-sky-200">
              {message}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
