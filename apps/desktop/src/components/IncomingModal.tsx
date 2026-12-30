import React from "react";
import { File, Folder, Check, X } from "lucide-react";
import { formatBytes } from "@drop/protocol";
import type { IncomingRequestEvent } from "../lib/api";

interface IncomingModalProps {
  request: IncomingRequestEvent | null;
  onRespond: (requestId: string, accept: boolean) => void;
}

export const IncomingModal: React.FC<IncomingModalProps> = ({ request, onRespond }) => {
  if (!request) return null;

  const previewFiles = request.files.slice(0, 5);
  const remaining = request.files.length - previewFiles.length;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-4 backdrop-blur-sm">
      <div className="w-full max-w-md rounded-3xl border border-slate-700/80 bg-[#0f172a] p-6 shadow-2xl">
        <div className="flex items-start gap-3">
          <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl bg-sky-500/15 text-sky-300 ring-1 ring-sky-400/30">
            {request.hasFolders ? <Folder className="w-5 h-5" /> : <File className="w-5 h-5" />}
          </div>
          <div>
            <h2 className="text-base font-semibold text-white">Incoming Drop</h2>
            <p className="mt-0.5 text-sm text-slate-300">
              <span className="font-semibold text-sky-300">{request.sender.alias}</span> wants to
              send {request.files.length} file{request.files.length === 1 ? "" : "s"} (
              {formatBytes(request.totalSize)})
            </p>
          </div>
        </div>

        <div className="mt-4 max-h-44 space-y-1.5 overflow-y-auto rounded-2xl border border-slate-800 bg-slate-950/60 p-3">
          {previewFiles.map((f) => (
            <div key={f.id} className="flex items-center justify-between gap-2 text-xs">
              <span className="truncate font-medium text-slate-200">{f.relPath}</span>
              <span className="shrink-0 text-slate-500">{formatBytes(f.size)}</span>
            </div>
          ))}
          {remaining > 0 && (
            <div className="pt-1 text-xs text-slate-500">+ {remaining} more item(s)…</div>
          )}
        </div>

        <div className="mt-5 flex items-center gap-3">
          <button
            type="button"
            onClick={() => onRespond(request.requestId, false)}
            className="flex flex-1 items-center justify-center gap-2 rounded-xl border border-slate-700 bg-slate-800/80 px-4 py-2.5 text-sm font-medium text-slate-200 hover:bg-slate-700 cursor-pointer"
          >
            <X className="w-4 h-4" />
            Decline
          </button>
          <button
            type="button"
            onClick={() => onRespond(request.requestId, true)}
            className="flex flex-1 items-center justify-center gap-2 rounded-xl bg-gradient-to-r from-sky-500 to-indigo-500 px-4 py-2.5 text-sm font-semibold text-white shadow-lg shadow-sky-500/20 hover:brightness-110 cursor-pointer"
          >
            <Check className="w-4 h-4" />
            Accept
          </button>
        </div>
      </div>
    </div>
  );
};
