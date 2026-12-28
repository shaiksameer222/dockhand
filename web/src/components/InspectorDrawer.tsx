import {
  AlignLeft,
  Cpu,
  FileJson,
  MemoryStick,
  Network,
  Pause,
  Play,
  RotateCw,
  Square,
  Terminal,
  X,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { formatBytes, formatRate } from "../lib/format";
import type { ContainerSummary } from "../lib/types";
import { Sparkline } from "./Sparkline";

interface InspectorDrawerProps {
  hostId: string;
  container: ContainerSummary | null;
  onClose: () => void;
  onAction: (id: string, action: "start" | "stop" | "restart" | "pause" | "unpause") => void;
  onOpenTerminal: (c: ContainerSummary) => void;
  onOpenInspect: (c: ContainerSummary) => void;
  onOpenLogs: (c: ContainerSummary) => void;
}

export function InspectorDrawer({
  hostId,
  container,
  onClose,
  onAction,
  onOpenTerminal,
  onOpenInspect,
  onOpenLogs,
}: InspectorDrawerProps) {
  const [logTail, setLogTail] = useState<string>("");

  useEffect(() => {
    if (!container) return;
    let cancelled = false;
    setLogTail("Loading recent logs…");
    api
      .containerLogs(hostId, container.id, 14)
      .then((res) => {
        if (!cancelled) setLogTail(res.logs.trim() || "(no log output yet)");
      })
      .catch(() => {
        if (!cancelled) setLogTail("(unable to load logs)");
      });
    return () => {
      cancelled = true;
    };
  }, [hostId, container?.id, container?.state]);

  if (!container) return null;

  const isRunning = container.state === "running";
  const isPaused = container.state === "paused";
  const memPct =
    container.mem_limit_bytes > 0
      ? Math.min(100, (container.mem_used_bytes / container.mem_limit_bytes) * 100)
      : 0;

  return (
    <aside className="w-[332px] shrink-0 bg-inspector border-l border-hairline flex flex-col overflow-y-auto">
      {/* Header */}
      <div className="px-4 pt-3.5 pb-3 border-b border-hairline flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="text-[15px] font-semibold text-ink truncate">{container.name}</h3>
          <p className="text-[11px] font-mono text-muted">{container.short_id}</p>
          <p className="text-xs mt-1">
            <span className={isRunning ? "text-ok font-medium" : "text-muted font-medium"}>
              {container.state.charAt(0).toUpperCase() + container.state.slice(1)}
            </span>
            <span className="text-muted"> • {container.status}</span>
          </p>
        </div>
        <button
          onClick={onClose}
          className="text-muted hover:text-ink p-1 rounded hover:bg-[#3a3434]"
          title="Close inspector"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Telemetry Cards */}
      <div className="p-3.5 space-y-2.5">
        <div className="bg-card border border-hairline rounded-lg p-2.5">
          <div className="flex items-center justify-between text-xs mb-1">
            <span className="flex items-center gap-1.5 text-muted">
              <Cpu className="w-3.5 h-3.5" /> CPU
            </span>
            <span className="font-mono font-medium text-ink">
              {container.cpu_percent.toFixed(1)}%
            </span>
          </div>
          <Sparkline data={container.cpu_history} color="#e95420" height={40} fillOpacity={0.28} />
        </div>

        <div className="bg-card border border-hairline rounded-lg p-2.5">
          <div className="flex items-center justify-between text-xs mb-1.5">
            <span className="flex items-center gap-1.5 text-muted">
              <MemoryStick className="w-3.5 h-3.5" /> Memory
            </span>
            <span className="font-mono text-[11px] text-ink">
              {formatBytes(container.mem_used_bytes, 0)}
              {container.mem_limit_bytes > 0
                ? ` / ${formatBytes(container.mem_limit_bytes, 0)} limit`
                : ""}
            </span>
          </div>
          <div className="h-1.5 rounded-full bg-[#3a3434] overflow-hidden">
            <div
              className="h-full bg-ubuntu transition-all duration-300"
              style={{ width: `${memPct}%` }}
            />
          </div>
        </div>

        <div className="bg-card border border-hairline rounded-lg p-2.5">
          <div className="flex items-center justify-between text-xs mb-1">
            <span className="flex items-center gap-1.5 text-muted">
              <Network className="w-3.5 h-3.5" /> Network I/O
            </span>
            <span className="font-mono text-[10px] text-muted">
              {formatRate(container.net_rx_bytes_per_sec + container.net_tx_bytes_per_sec)}
            </span>
          </div>
          <Sparkline data={container.net_history} color="#4ea1d3" height={38} fillOpacity={0.24} />
        </div>

        {/* Action Buttons */}
        <div className="grid grid-cols-3 gap-2 pt-1">
          {isRunning ? (
            <button
              onClick={() => onAction(container.id, "stop")}
              className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium"
            >
              <Square className="w-3 h-3 fill-current" /> Stop
            </button>
          ) : (
            <button
              onClick={() => onAction(container.id, "start")}
              className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-ok hover:brightness-110 text-black text-xs font-medium"
            >
              <Play className="w-3 h-3 fill-current" /> Start
            </button>
          )}
          <button
            onClick={() => onAction(container.id, "restart")}
            className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-[#363131] hover:bg-[#423b3b] border border-hairline text-ink text-xs"
          >
            <RotateCw className="w-3 h-3" /> Restart
          </button>
          <button
            onClick={() => onAction(container.id, isPaused ? "unpause" : "pause")}
            className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-[#363131] hover:bg-[#423b3b] border border-hairline text-ink text-xs"
          >
            <Pause className="w-3 h-3" /> {isPaused ? "Resume" : "Pause"}
          </button>
        </div>

        <div className="grid grid-cols-2 gap-2">
          <button
            onClick={() => onOpenTerminal(container)}
            className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-[#322d2d] hover:bg-[#3f3939] border border-hairline text-ink text-xs"
          >
            <Terminal className="w-3.5 h-3.5" /> Terminal Console
          </button>
          <button
            onClick={() => onOpenInspect(container)}
            className="flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-[#322d2d] hover:bg-[#3f3939] border border-hairline text-ink text-xs"
          >
            <FileJson className="w-3.5 h-3.5" /> Inspect JSON
          </button>
        </div>
        <button
          onClick={() => onOpenLogs(container)}
          className="w-full flex items-center justify-center gap-1.5 py-1.5 rounded-md bg-[#322d2d] hover:bg-[#3f3939] border border-hairline text-ink text-xs"
        >
          <AlignLeft className="w-3.5 h-3.5" /> View Logs
        </button>

        {/* Port Mapping */}
        <div className="pt-2">
          <h4 className="text-[11px] font-semibold text-ink mb-1">Port Mapping</h4>
          {container.ports.length === 0 ? (
            <p className="text-[11px] text-muted">No exposed ports</p>
          ) : (
            <div className="space-y-0.5 font-mono text-[11px] text-[#c8c2bf]">
              {container.ports.slice(0, 6).map((p, i) => (
                <div key={i}>
                  {p.public_port
                    ? `${p.ip ?? "0.0.0.0"}:${p.public_port} → ${p.private_port}/${p.protocol}`
                    : `${p.private_port}/${p.protocol}`}
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Volumes */}
        <div className="pt-1.5">
          <h4 className="text-[11px] font-semibold text-ink mb-1">Volumes</h4>
          {container.mounts.length === 0 ? (
            <p className="text-[11px] text-muted">No mounted volumes</p>
          ) : (
            <div className="space-y-0.5 font-mono text-[10px] text-[#c8c2bf] break-all">
              {container.mounts.slice(0, 4).map((m, i) => (
                <div key={i}>
                  {m.source} → {m.destination} ({m.rw ? "Read/Write" : "RO"})
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Live Mini Log Tail */}
        <div className="pt-1.5">
          <pre className="bg-[#1b1919] border border-hairline rounded-md p-2.5 text-[10px] font-mono text-[#d4cfcd] max-h-40 overflow-auto whitespace-pre-wrap leading-relaxed">
            {logTail}
          </pre>
        </div>
      </div>
    </aside>
  );
}
