import React from "react";
import { CheckCircle2, FolderOpen, X, XCircle, ArrowDownLeft, ArrowUpRight, AlertCircle } from "lucide-react";
import { formatBytes, formatEta, formatSpeed, type TransferProgressEvent } from "@drop/protocol";

interface TransferListProps {
  transfers: TransferProgressEvent[];
  onCancel: (transferId: string) => void;
  onReveal: (path: string) => void;
  onClearFinished: () => void;
}

export const TransferList: React.FC<TransferListProps> = ({
  transfers,
  onCancel,
  onReveal,
  onClearFinished,
}) => {
  if (transfers.length === 0) return null;
  const hasFinished = transfers.some(
    (t) => t.status !== "transferring" && t.status !== "waiting_approval"
  );

  return (
    <div className="mt-6 rounded-2xl border border-slate-800/80 bg-slate-900/60 p-4 backdrop-blur-sm">
      <div className="mb-3 flex items-center justify-between">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-slate-400">
          Transfers
        </h3>
        {hasFinished && (
          <button
            type="button"
            onClick={onClearFinished}
            className="text-xs text-slate-400 hover:text-slate-200 cursor-pointer"
          >
            Clear completed
          </button>
        )}
      </div>

      <div className="space-y-2.5 max-h-56 overflow-y-auto pr-1">
        {transfers.map((t) => {
          const pct =
            t.totalBytes > 0
              ? Math.min(100, Math.round((t.bytesTransferred / t.totalBytes) * 100))
              : t.status === "completed"
                ? 100
                : 0;
          const active = t.status === "transferring" || t.status === "waiting_approval";

          return (
            <div
              key={t.transferId}
              className="rounded-xl border border-slate-800 bg-slate-950/60 px-3.5 py-3"
            >
              <div className="flex items-center justify-between gap-3">
                <div className="flex min-w-0 items-center gap-2.5">
                  <div
                    className={`flex h-8 w-8 shrink-0 items-center justify-center rounded-lg ${
                      t.direction === "receive"
                        ? "bg-emerald-500/15 text-emerald-300"
                        : "bg-sky-500/15 text-sky-300"
                    }`}
                  >
                    {t.direction === "receive" ? (
                      <ArrowDownLeft className="w-4 h-4" />
                    ) : (
                      <ArrowUpRight className="w-4 h-4" />
                    )}
                  </div>
                  <div className="min-w-0">
                    <div className="truncate text-xs font-semibold text-slate-100">
                      {t.direction === "receive" ? "From" : "To"} {t.peerAlias}
                      {t.currentFile ? (
                        <span className="font-normal text-slate-400"> — {t.currentFile}</span>
                      ) : null}
                    </div>
                    <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                      <span>
                        {t.filesCompleted}/{t.totalFiles} file{t.totalFiles === 1 ? "" : "s"}
                      </span>
                      <span>•</span>
                      <span>
                        {formatBytes(t.bytesTransferred)} / {formatBytes(t.totalBytes)}
                      </span>
                      {t.status === "transferring" && t.speedBytesPerSec > 0 && (
                        <>
                          <span>•</span>
                          <span className="text-sky-300 font-medium">
                            {formatSpeed(t.speedBytesPerSec)}
                          </span>
                          <span>•</span>
                          <span>{formatEta(t.totalBytes - t.bytesTransferred, t.speedBytesPerSec)} left</span>
                        </>
                      )}
                      {t.status === "waiting_approval" && (
                        <span className="text-amber-300">Waiting for device to accept…</span>
                      )}
                      {t.status === "failed" && (
                        <span className="text-rose-400 flex items-center gap-1">
                          <AlertCircle className="w-3 h-3" /> {t.error ?? "Failed"}
                        </span>
                      )}
                      {t.status === "declined" && <span className="text-amber-400">Declined</span>}
                      {t.status === "cancelled" && <span className="text-slate-500">Cancelled</span>}
                    </div>
                  </div>
                </div>

                <div className="flex shrink-0 items-center gap-1.5">
                  {active && (
                    <button
                      type="button"
                      onClick={() => onCancel(t.transferId)}
                      title="Cancel transfer"
                      className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-rose-300 cursor-pointer"
                    >
                      <X className="w-4 h-4" />
                    </button>
                  )}
                  {t.status === "completed" && (
                    <>
                      {t.savedPaths && t.savedPaths.length > 0 && (
                        <button
                          type="button"
                          onClick={() => onReveal(t.savedPaths![0])}
                          className="flex items-center gap-1 rounded-lg bg-slate-800 px-2.5 py-1 text-[11px] font-medium text-slate-200 hover:bg-slate-700 cursor-pointer"
                        >
                          <FolderOpen className="w-3.5 h-3.5" />
                          Show
                        </button>
                      )}
                      <CheckCircle2 className="w-4 h-4 text-emerald-400" />
                    </>
                  )}
                  {(t.status === "failed" || t.status === "declined") && (
                    <XCircle className="w-4 h-4 text-rose-400" />
                  )}
                </div>
              </div>

              {active && (
                <div className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full bg-slate-800">
                  <div
                    className={`h-full rounded-full transition-all duration-150 ${
                      t.status === "waiting_approval"
                        ? "w-1/3 animate-pulse bg-amber-400/70"
                        : "bg-gradient-to-r from-sky-400 to-indigo-500"
                    }`}
                    style={t.status === "transferring" ? { width: `${pct}%` } : undefined}
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};
