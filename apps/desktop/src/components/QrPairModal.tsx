import React, { useEffect, useState } from "react";
import QRCode from "qrcode";
import { Copy, Check, Smartphone, X } from "lucide-react";

interface QrPairModalProps {
  open: boolean;
  qrUri: string;
  ip: string;
  port: number;
  onClose: () => void;
}

export const QrPairModal: React.FC<QrPairModalProps> = ({ open, qrUri, ip, port, onClose }) => {
  const [svgHtml, setSvgHtml] = useState("");
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    if (!open || !qrUri) return;
    QRCode.toString(qrUri, {
      type: "svg",
      width: 220,
      margin: 2,
      color: { dark: "#0f172a", light: "#f8fafc" },
    })
      .then(setSvgHtml)
      .catch(() => setSvgHtml(""));
  }, [open, qrUri]);

  if (!open) return null;

  const address = `${ip}:${port}`;
  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(address);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      // Ignore clipboard failures in restricted environments
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/75 p-4 backdrop-blur-sm">
      <div className="relative w-full max-w-sm rounded-3xl border border-slate-700/80 bg-[#0f172a] p-6 text-center shadow-2xl">
        <button
          type="button"
          onClick={onClose}
          className="absolute right-4 top-4 rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-white cursor-pointer"
        >
          <X className="w-4 h-4" />
        </button>

        <div className="mx-auto flex h-11 w-11 items-center justify-center rounded-2xl bg-sky-500/15 text-sky-300 ring-1 ring-sky-400/30">
          <Smartphone className="w-5 h-5" />
        </div>
        <h2 className="mt-3 text-base font-semibold text-white">Pair Phone via Expo Go</h2>
        <p className="mt-1 text-xs leading-relaxed text-slate-400">
          Open the Drop app in Expo Go on the same Wi-Fi and scan this QR code for an instant
          connection.
        </p>

        <div className="mx-auto mt-5 flex h-[228px] w-[228px] items-center justify-center overflow-hidden rounded-2xl bg-slate-50 p-2 shadow-inner">
          {svgHtml ? (
            <div dangerouslySetInnerHTML={{ __html: svgHtml }} />
          ) : (
            <span className="text-xs text-slate-500">Generating QR…</span>
          )}
        </div>

        <button
          type="button"
          onClick={handleCopy}
          className="mt-4 inline-flex items-center gap-2 rounded-xl border border-slate-700 bg-slate-800/80 px-3.5 py-2 font-mono text-xs text-slate-200 hover:bg-slate-700 cursor-pointer"
        >
          <span>{address}</span>
          {copied ? (
            <Check className="w-3.5 h-3.5 text-emerald-400" />
          ) : (
            <Copy className="w-3.5 h-3.5 text-slate-400" />
          )}
        </button>
      </div>
    </div>
  );
};
