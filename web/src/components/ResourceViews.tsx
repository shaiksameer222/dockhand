import {
  Activity,
  Download,
  HardDrive,
  Plus,
  RefreshCw,
  Server,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { formatBytes, formatRate, wsUrl } from "../lib/format";
import type {
  AuditLogEntry,
  ComposeStackSummary,
  ContainerSummary,
  DaemonEvent,
  HostStatus,
  ImageSummary,
  NetworkSummary,
  SystemInfo,
  TelemetrySnapshot,
  VolumeSummary,
} from "../lib/types";
import { Sparkline } from "./Sparkline";

export function ImagesView({
  hostId,
  images,
  onRefresh,
  onOpenPull,
}: {
  hostId: string;
  images: ImageSummary[];
  onRefresh: () => void;
  onOpenPull: () => void;
}) {
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-lg font-semibold">Images ({images.length})</h2>
        <button
          onClick={onOpenPull}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium"
        >
          <Download className="w-3.5 h-3.5" /> Pull Image
        </button>
      </div>
      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <table className="w-full text-xs">
          <thead className="bg-[#262323] text-muted border-b border-hairline">
            <tr>
              <th className="text-left px-3 py-2 font-medium">Tag</th>
              <th className="text-left px-3 py-2 font-medium">ID</th>
              <th className="text-left px-3 py-2 font-medium">Size</th>
              <th className="text-left px-3 py-2 font-medium">Containers</th>
              <th className="text-right px-3 py-2 font-medium">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline">
            {images.map((img) => (
              <tr key={img.id} className="hover:bg-cardHover">
                <td className="px-3 py-2 font-mono text-ink">
                  {img.repo_tags.join(", ") || "<none>"}
                </td>
                <td className="px-3 py-2 font-mono text-muted">{img.short_id}</td>
                <td className="px-3 py-2 font-mono">{formatBytes(img.size_bytes)}</td>
                <td className="px-3 py-2">{img.containers}</td>
                <td className="px-3 py-2 text-right">
                  <button
                    onClick={async () => {
                      await api.removeImage(hostId, img.id, true);
                      onRefresh();
                    }}
                    className="p-1.5 rounded hover:bg-danger/20 text-muted hover:text-danger"
                    title="Remove image"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </td>
              </tr>
            ))}
            {images.length === 0 && (
              <tr>
                <td colSpan={5} className="px-4 py-8 text-center text-muted">
                  No images found on this host.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function VolumesView({
  hostId,
  volumes,
  onRefresh,
}: {
  hostId: string;
  volumes: VolumeSummary[];
  onRefresh: () => void;
}) {
  const [name, setName] = useState("");
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-3">
        <h2 className="text-lg font-semibold">Volumes ({volumes.length})</h2>
        <div className="flex items-center gap-2">
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="new-volume-name"
            className="bg-card border border-hairline rounded-md px-2.5 py-1.5 text-xs font-mono outline-none focus:border-ubuntu"
          />
          <button
            disabled={!name.trim()}
            onClick={async () => {
              await api.createVolume(hostId, name.trim());
              setName("");
              onRefresh();
            }}
            className="flex items-center gap-1 px-3 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs disabled:opacity-50"
          >
            <Plus className="w-3.5 h-3.5" /> Create
          </button>
        </div>
      </div>
      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <table className="w-full text-xs">
          <thead className="bg-[#262323] text-muted border-b border-hairline">
            <tr>
              <th className="text-left px-3 py-2 font-medium">Name</th>
              <th className="text-left px-3 py-2 font-medium">Driver</th>
              <th className="text-left px-3 py-2 font-medium">Mountpoint</th>
              <th className="text-right px-3 py-2 font-medium">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline">
            {volumes.map((v) => (
              <tr key={v.name} className="hover:bg-cardHover">
                <td className="px-3 py-2 font-medium">{v.name}</td>
                <td className="px-3 py-2 text-muted">{v.driver}</td>
                <td className="px-3 py-2 font-mono text-[11px] text-muted truncate max-w-md">
                  {v.mountpoint}
                </td>
                <td className="px-3 py-2 text-right">
                  <button
                    onClick={async () => {
                      await api.removeVolume(hostId, v.name);
                      onRefresh();
                    }}
                    className="p-1.5 rounded hover:bg-danger/20 text-muted hover:text-danger"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function NetworksView({
  hostId,
  networks,
  onRefresh,
}: {
  hostId: string;
  networks: NetworkSummary[];
  onRefresh: () => void;
}) {
  const [name, setName] = useState("");
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-3">
        <h2 className="text-lg font-semibold">Networks ({networks.length})</h2>
        <div className="flex items-center gap-2">
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="new-network"
            className="bg-card border border-hairline rounded-md px-2.5 py-1.5 text-xs font-mono outline-none focus:border-ubuntu"
          />
          <button
            disabled={!name.trim()}
            onClick={async () => {
              await api.createNetwork(hostId, name.trim());
              setName("");
              onRefresh();
            }}
            className="flex items-center gap-1 px-3 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs disabled:opacity-50"
          >
            <Plus className="w-3.5 h-3.5" /> Create
          </button>
        </div>
      </div>
      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <table className="w-full text-xs">
          <thead className="bg-[#262323] text-muted border-b border-hairline">
            <tr>
              <th className="text-left px-3 py-2 font-medium">Name</th>
              <th className="text-left px-3 py-2 font-medium">Driver</th>
              <th className="text-left px-3 py-2 font-medium">Subnet</th>
              <th className="text-left px-3 py-2 font-medium">Containers</th>
              <th className="text-right px-3 py-2 font-medium">Actions</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline">
            {networks.map((n) => (
              <tr key={n.id} className="hover:bg-cardHover">
                <td className="px-3 py-2 font-medium">{n.name}</td>
                <td className="px-3 py-2 text-muted">{n.driver}</td>
                <td className="px-3 py-2 font-mono text-muted">{n.subnet ?? "-"}</td>
                <td className="px-3 py-2">{n.container_count}</td>
                <td className="px-3 py-2 text-right">
                  {!["bridge", "host", "none"].includes(n.name) && (
                    <button
                      onClick={async () => {
                        await api.removeNetwork(hostId, n.id);
                        onRefresh();
                      }}
                      className="p-1.5 rounded hover:bg-danger/20 text-muted hover:text-danger"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function ComposeView({ stacks }: { stacks: ComposeStackSummary[] }) {
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-lg font-semibold">Docker Compose Stacks ({stacks.length})</h2>
        <span className="text-xs text-muted">
          Discovered via <code className="font-mono">com.docker.compose.project</code> labels
        </span>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
        {stacks.map((s) => (
          <div key={s.project} className="bg-card border border-hairline rounded-lg p-4 space-y-2">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold">{s.project}</h3>
              <span className="text-[11px] px-2 py-0.5 rounded-full bg-ok/15 text-ok">
                {s.running_count}/{s.service_count} running
              </span>
            </div>
            {s.working_dir && (
              <p className="text-[11px] font-mono text-muted truncate">{s.working_dir}</p>
            )}
            <div className="flex flex-wrap gap-1.5 pt-1">
              {s.containers.map((cn) => (
                <span
                  key={cn}
                  className="text-[11px] font-mono px-2 py-0.5 rounded bg-[#232020] border border-hairline"
                >
                  {cn}
                </span>
              ))}
            </div>
            <p className="text-[10px] text-muted pt-1">
              {s.editable
                ? "YAML editing will be scoped to configured allowlisted compose_roots (Phase 3)."
                : "Read-only stack discovery over SSH (agent required for remote YAML editing)."}
            </p>
          </div>
        ))}
        {stacks.length === 0 && (
          <div className="bg-card border border-hairline rounded-lg p-8 text-center text-xs text-muted col-span-2">
            No Compose stacks detected on this host.
          </div>
        )}
      </div>
    </div>
  );
}

export function LiveLogsView({
  hostId,
  containers,
  initialContainerId,
}: {
  hostId: string;
  containers: ContainerSummary[];
  initialContainerId?: string | null;
}) {
  const [selectedId, setSelectedId] = useState(
    initialContainerId ?? containers[0]?.id ?? "",
  );
  const [lines, setLines] = useState<{ stream: string; text: string }[]>([]);
  const [filter, setFilter] = useState("");
  const [streamFilter, setStreamFilter] = useState<"all" | "stdout" | "stderr">("all");
  const [paused, setPaused] = useState(false);

  useEffect(() => {
    if (initialContainerId) setSelectedId(initialContainerId);
  }, [initialContainerId]);

  useEffect(() => {
    if (!selectedId || paused) return;
    const ws = new WebSocket(
      wsUrl(
        `/api/v1/ws/logs/${encodeURIComponent(selectedId)}?host=${encodeURIComponent(hostId)}&tail=250&timestamps=true`,
      ),
    );
    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data) as { stream: string; text: string };
        setLines((prev) => [...prev.slice(-1500), msg]);
      } catch {
        setLines((prev) => [...prev.slice(-1500), { stream: "raw", text: String(ev.data) }]);
      }
    };
    return () => ws.close();
  }, [hostId, selectedId, paused]);

  const visible = lines.filter((l) => {
    if (streamFilter !== "all" && l.stream !== streamFilter) return false;
    if (filter.trim() && !l.text.toLowerCase().includes(filter.trim().toLowerCase())) {
      return false;
    }
    return true;
  });

  const downloadLogs = () => {
    const blob = new Blob([visible.map((l) => l.text).join("")], { type: "text/plain" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `dockhand-${selectedId.slice(0, 12)}.log`;
    a.click();
    URL.revokeObjectURL(a.href);
  };

  return (
    <div className="flex flex-col h-full space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="text-lg font-semibold mr-2">Live Logs</h2>
        <select
          value={selectedId}
          onChange={(e) => {
            setLines([]);
            setSelectedId(e.target.value);
          }}
          className="bg-card border border-hairline rounded px-2.5 py-1.5 text-xs font-mono"
        >
          {containers.map((c) => (
            <option key={c.id} value={c.id} className="bg-card">
              {c.name} ({c.state})
            </option>
          ))}
        </select>
        <input
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
          placeholder="Filter output…"
          className="bg-card border border-hairline rounded px-2.5 py-1.5 text-xs outline-none focus:border-ubuntu"
        />
        <div className="flex gap-1 bg-[#262323] border border-hairline rounded p-0.5 text-[11px]">
          {(["all", "stdout", "stderr"] as const).map((s) => (
            <button
              key={s}
              onClick={() => setStreamFilter(s)}
              className={`px-2 py-0.5 rounded uppercase ${
                streamFilter === s ? "bg-[#3d3636] text-ink" : "text-muted"
              }`}
            >
              {s}
            </button>
          ))}
        </div>
        <button
          onClick={() => setPaused((p) => !p)}
          className={`px-2.5 py-1.5 rounded text-xs border ${
            paused
              ? "border-ubuntu text-ubuntu bg-ubuntu/10"
              : "border-hairline bg-card text-ink"
          }`}
        >
          {paused ? "Resume" : "Pause"}
        </button>
        <button
          onClick={() => setLines([])}
          className="px-2.5 py-1.5 rounded text-xs border border-hairline bg-card hover:bg-cardHover"
        >
          Clear
        </button>
        <button
          onClick={downloadLogs}
          className="flex items-center gap-1 px-2.5 py-1.5 rounded text-xs border border-hairline bg-card hover:bg-cardHover"
        >
          <Download className="w-3.5 h-3.5" /> Export
        </button>
      </div>
      <div className="flex-1 bg-[#171515] border border-hairline rounded-lg p-3 overflow-auto font-mono text-[11px] leading-relaxed whitespace-pre-wrap">
        {visible.length ? (
          visible.map((l, i) => (
            <span key={i} className={l.stream === "stderr" ? "text-[#f59d93]" : "text-[#ded8d6]"}>
              {l.text}
            </span>
          ))
        ) : (
          <span className="text-muted">Waiting for log output…</span>
        )}
      </div>
    </div>
  );
}

export function MetricsView({ telemetry }: { telemetry: TelemetrySnapshot | null }) {
  const m = telemetry?.host_metrics;
  return (
    <div className="space-y-4">
      <h2 className="text-lg font-semibold flex items-center gap-2">
        <Activity className="w-5 h-5 text-ubuntu" /> Host & Engine Telemetry
      </h2>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <div className="bg-card border border-hairline rounded-lg p-4">
          <div className="flex justify-between text-xs mb-2">
            <span className="text-muted">CPU Usage History (60s ring buffer)</span>
            <span className="font-mono font-semibold">{(m?.cpu_percent ?? 0).toFixed(1)}%</span>
          </div>
          <Sparkline data={telemetry?.cpu_history ?? []} color="#4ea1d3" height={110} />
        </div>
        <div className="bg-card border border-hairline rounded-lg p-4">
          <div className="flex justify-between text-xs mb-2">
            <span className="text-muted">Memory Utilization (%)</span>
            <span className="font-mono font-semibold">
              {m && m.mem_total_bytes > 0
                ? `${formatBytes(m.mem_used_bytes)} / ${formatBytes(m.mem_total_bytes, 0)}`
                : "—"}
            </span>
          </div>
          <Sparkline data={telemetry?.mem_history ?? []} color="#e95420" height={110} />
        </div>
        <div className="bg-card border border-hairline rounded-lg p-4 md:col-span-2">
          <div className="flex justify-between text-xs mb-2">
            <span className="text-muted">Network I/O (RX blue / TX orange)</span>
            <span className="font-mono">
              ↑ {formatRate(m?.net_rx_bytes_per_sec ?? 0)} · ↓{" "}
              {formatRate(m?.net_tx_bytes_per_sec ?? 0)}
            </span>
          </div>
          <Sparkline
            data={telemetry?.net_rx_history ?? []}
            secondary={telemetry?.net_tx_history ?? []}
            color="#4ea1d3"
            secondaryColor="#e95420"
            height={110}
          />
        </div>
      </div>

      {m && m.disks.length > 0 && (
        <div className="bg-card border border-hairline rounded-lg p-4">
          <h3 className="text-sm font-semibold mb-2 flex items-center gap-1.5">
            <HardDrive className="w-4 h-4 text-ok" /> Physical Filesystems (Deduplicated)
          </h3>
          <div className="space-y-2 text-xs">
            {m.disks.map((d) => {
              const pct = d.total_bytes > 0 ? (d.used_bytes / d.total_bytes) * 100 : 0;
              return (
                <div key={d.device + d.mount_point} className="space-y-1">
                  <div className="flex justify-between font-mono text-[11px]">
                    <span>
                      {d.mount_point} <span className="text-muted">({d.fs_type} · {d.device})</span>
                    </span>
                    <span>
                      {formatBytes(d.used_bytes)} / {formatBytes(d.total_bytes, 0)} (
                      {pct.toFixed(0)}%)
                    </span>
                  </div>
                  <div className="h-1.5 rounded bg-[#3a3434] overflow-hidden">
                    <div className="h-full bg-ok" style={{ width: `${pct}%` }} />
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}

export function EventsView({ hostId }: { hostId: string }) {
  const [events, setEvents] = useState<DaemonEvent[]>([]);
  useEffect(() => {
    setEvents([]);
    const ws = new WebSocket(wsUrl(`/api/v1/ws/events?host=${encodeURIComponent(hostId)}`));
    ws.onmessage = (ev) => {
      try {
        const parsed = JSON.parse(ev.data) as DaemonEvent;
        setEvents((prev) => [parsed, ...prev.slice(0, 149)]);
      } catch {
        // ignore
      }
    };
    return () => ws.close();
  }, [hostId]);

  return (
    <div className="space-y-3">
      <h2 className="text-lg font-semibold">Live Daemon Events</h2>
      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <table className="w-full text-xs">
          <thead className="bg-[#262323] text-muted border-b border-hairline">
            <tr>
              <th className="text-left px-3 py-2">Time</th>
              <th className="text-left px-3 py-2">Type</th>
              <th className="text-left px-3 py-2">Action</th>
              <th className="text-left px-3 py-2">Actor</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline font-mono text-[11px]">
            {events.map((ev, i) => (
              <tr key={i} className="hover:bg-cardHover">
                <td className="px-3 py-1.5 text-muted">
                  {new Date(ev.timestamp * 1000).toLocaleTimeString()}
                </td>
                <td className="px-3 py-1.5">{ev.event_type}</td>
                <td className="px-3 py-1.5 text-ubuntu">{ev.action}</td>
                <td className="px-3 py-1.5 text-ink">
                  {ev.actor_name ?? ev.actor_id?.slice(0, 12) ?? "-"}
                </td>
              </tr>
            ))}
            {events.length === 0 && (
              <tr>
                <td colSpan={4} className="px-4 py-8 text-center font-sans text-muted">
                  Listening for real-time Docker Engine events…
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function HostsView({
  hosts,
  activeHostId,
  onSelect,
  onAddHost,
  onRefresh,
}: {
  hosts: HostStatus[];
  activeHostId: string;
  onSelect: (id: string) => void;
  onAddHost: () => void;
  onRefresh: () => void;
}) {
  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-lg font-semibold">Hosts & SSH Connections</h2>
        <button
          onClick={onAddHost}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium"
        >
          <Plus className="w-3.5 h-3.5" /> Add Host
        </button>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
        {hosts.map((h) => (
          <div
            key={h.id}
            className={`bg-card border rounded-lg p-4 space-y-2 ${
              h.id === activeHostId ? "border-ubuntu" : "border-hairline"
            }`}
          >
            <div className="flex items-start justify-between">
              <div className="flex items-center gap-2">
                <Server className="w-4 h-4 text-ubuntu" />
                <div>
                  <p className="text-sm font-semibold">{h.name}</p>
                  <p className="text-[11px] font-mono text-muted">{h.endpoint}</p>
                </div>
              </div>
              <span
                className={`text-[10px] px-2 py-0.5 rounded-full ${
                  h.connected ? "bg-ok/15 text-ok" : "bg-danger/15 text-danger"
                }`}
              >
                {h.connected ? "Connected" : "Offline"}
              </span>
            </div>
            <p className="text-[11px] text-muted">
              Type: <span className="text-ink uppercase">{h.kind}</span> · Poll:{" "}
              {h.poll_interval_ms}ms
              {h.daemon_version ? ` · Engine v${h.daemon_version}` : ""}
              {h.api_version ? ` (API ${h.api_version})` : ""}
            </p>
            {h.last_error && (
              <p className="text-[11px] text-danger bg-danger/10 border border-danger/30 rounded p-2 break-all">
                {h.last_error}
              </p>
            )}
            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                onClick={async () => {
                  await api.connectHost(h.id);
                  onRefresh();
                }}
                className="flex items-center gap-1 px-2.5 py-1 rounded bg-[#363131] hover:bg-[#443e3e] text-xs"
              >
                <RefreshCw className="w-3 h-3" /> Reconnect
              </button>
              <button
                onClick={() => onSelect(h.id)}
                className="px-2.5 py-1 rounded bg-ubuntu/20 border border-ubuntu/50 text-xs text-ink"
              >
                Switch
              </button>
              {h.id !== "local" && (
                <button
                  onClick={async () => {
                    await api.deleteHost(h.id);
                    onRefresh();
                  }}
                  className="p-1.5 rounded hover:bg-danger/20 text-muted hover:text-danger"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

export function SettingsAuditView({ systemInfo }: { systemInfo: SystemInfo | null }) {
  const [logs, setLogs] = useState<AuditLogEntry[]>([]);
  useEffect(() => {
    api.listAudit().then(setLogs).catch(() => {});
  }, []);

  return (
    <div className="space-y-4">
      <h2 className="text-lg font-semibold">System Info & Audit Log</h2>
      {systemInfo && (
        <div className="bg-card border border-hairline rounded-lg p-4 grid grid-cols-2 md:grid-cols-4 gap-3 text-xs">
          <div>
            <p className="text-muted">Engine</p>
            <p className="font-mono">{systemInfo.daemon_version}</p>
          </div>
          <div>
            <p className="text-muted">API (Negotiated)</p>
            <p className="font-mono">
              {systemInfo.api_version} ({systemInfo.negotiated_api_version ?? "—"})
            </p>
          </div>
          <div>
            <p className="text-muted">OS / Arch</p>
            <p className="font-mono">
              {systemInfo.operating_system} ({systemInfo.architecture})
            </p>
          </div>
          <div>
            <p className="text-muted">Docker Root</p>
            <p className="font-mono truncate">{systemInfo.docker_root_dir}</p>
          </div>
        </div>
      )}
      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <div className="px-3 py-2 border-b border-hairline text-xs font-semibold">
          Recent Audit Events
        </div>
        <table className="w-full text-xs">
          <thead className="bg-[#262323] text-muted border-b border-hairline">
            <tr>
              <th className="text-left px-3 py-2">Time</th>
              <th className="text-left px-3 py-2">Action</th>
              <th className="text-left px-3 py-2">Target</th>
              <th className="text-left px-3 py-2">Host</th>
              <th className="text-left px-3 py-2">Outcome</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline font-mono text-[11px]">
            {logs.map((l) => (
              <tr key={l.id}>
                <td className="px-3 py-1.5 text-muted">
                  {new Date(l.created_at * 1000).toLocaleString()}
                </td>
                <td className="px-3 py-1.5">{l.action}</td>
                <td className="px-3 py-1.5">{l.target ?? "-"}</td>
                <td className="px-3 py-1.5 text-muted">{l.host_id ?? "-"}</td>
                <td className={`px-3 py-1.5 ${l.outcome === "ok" ? "text-ok" : "text-danger"}`}>
                  {l.outcome}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
