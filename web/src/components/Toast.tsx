import { CheckCircle2, Info, X, XCircle } from "lucide-react";

export interface ToastItem {
  id: number;
  kind: "ok" | "error" | "info";
  text: string;
}

export function ToastStack({
  toasts,
  onDismiss,
}: {
  toasts: ToastItem[];
  onDismiss: (id: number) => void;
}) {
  if (toasts.length === 0) return null;
  return (
    <div className="fixed bottom-10 right-4 z-50 flex flex-col gap-2 max-w-sm">
      {toasts.map((t) => (
        <div
          key={t.id}
          className={`flex items-start gap-2 px-3 py-2 rounded-lg border shadow-xl text-xs bg-[#2c2828] ${
            t.kind === "ok"
              ? "border-ok/50 text-ink"
              : t.kind === "error"
                ? "border-danger/60 text-[#f5b4ad]"
                : "border-hairline text-ink"
          }`}
        >
          {t.kind === "ok" && <CheckCircle2 className="w-4 h-4 text-ok shrink-0 mt-0.5" />}
          {t.kind === "error" && <XCircle className="w-4 h-4 text-danger shrink-0 mt-0.5" />}
          {t.kind === "info" && <Info className="w-4 h-4 text-cyanLine shrink-0 mt-0.5" />}
          <span className="flex-1 break-words">{t.text}</span>
          <button
            onClick={() => onDismiss(t.id)}
            className="text-muted hover:text-ink shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      ))}
    </div>
  );
}
