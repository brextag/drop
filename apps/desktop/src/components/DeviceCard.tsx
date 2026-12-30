import React from "react";
import { Laptop, Monitor, Send, Smartphone, Tablet } from "lucide-react";
import type { PeerInfo } from "@drop/protocol";

interface DeviceCardProps {
  peer: PeerInfo;
  hasStagedItems: boolean;
  sending: boolean;
  onSend: (peer: PeerInfo) => void;
}

function getPlatformIcon(peer: PeerInfo) {
  switch (peer.platform) {
    case "macos":
      return <Laptop className="w-6 h-6 text-sky-300" />;
    case "windows":
      return <Monitor className="w-6 h-6 text-indigo-300" />;
    case "ios":
      return <Smartphone className="w-6 h-6 text-cyan-300" />;
    case "android":
      return <Tablet className="w-6 h-6 text-emerald-300" />;
    default:
      return peer.kind === "mobile" ? (
        <Smartphone className="w-6 h-6 text-sky-300" />
      ) : (
        <Monitor className="w-6 h-6 text-sky-300" />
      );
  }
}

function getPlatformLabel(peer: PeerInfo): string {
  switch (peer.platform) {
    case "macos":
      return "macOS";
    case "windows":
      return "Windows";
    case "linux":
      return "Linux";
    case "ios":
      return "iPhone · Expo Go";
    case "android":
      return "Android · Expo Go";
    default:
      return peer.kind === "mobile" ? "Mobile" : "Desktop";
  }
}

export const DeviceCard: React.FC<DeviceCardProps> = ({ peer, hasStagedItems, sending, onSend }) => {
  return (
    <button
      type="button"
      onClick={() => onSend(peer)}
      disabled={sending}
      className="group relative flex items-center gap-4 rounded-2xl border border-slate-700/60 bg-slate-900/70 p-4 text-left transition-all duration-200 hover:border-sky-400/60 hover:bg-slate-800/80 hover:shadow-[0_0_24px_rgba(56,189,248,0.12)] active:scale-[0.98] disabled:opacity-60 cursor-pointer"
    >
      <div className="relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-slate-800 to-slate-900 ring-1 ring-white/10">
        {getPlatformIcon(peer)}
        <span className="absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-slate-900 bg-emerald-400" />
      </div>

      <div className="min-w-0 flex-1">
        <div className="truncate text-sm font-semibold text-slate-100">{peer.alias}</div>
        <div className="mt-0.5 flex items-center gap-2 text-xs text-slate-400">
          <span>{getPlatformLabel(peer)}</span>
          <span className="text-slate-600">•</span>
          <span className="font-mono text-[11px] text-slate-400/90">
            {peer.transport === "ws_client" || peer.transport === "relay" ? "Wi-Fi Live" : peer.ip}
          </span>
        </div>
      </div>

      <div
        className={`flex shrink-0 items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-medium transition-all ${
          hasStagedItems
            ? "bg-gradient-to-r from-sky-500 to-indigo-500 text-white shadow-sm group-hover:brightness-110"
            : "bg-slate-800 text-slate-300 group-hover:bg-sky-500/20 group-hover:text-sky-200"
        }`}
      >
        <Send className="w-3.5 h-3.5" />
        <span>{hasStagedItems ? "Send" : "Pick & Send"}</span>
      </div>
    </button>
  );
};
