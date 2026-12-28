import {
  Activity,
  Bell,
  Box,
  Cpu,
  Database,
  Globe,
  HardDrive,
  Layers,
  LayoutDashboard,
  Network,
  Package,
  Plus,
  ScrollText,
  Server,
  Settings,
  SlidersHorizontal,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import type { HostMetrics, HostStatus, NavSection } from "../lib/types";

interface SidebarProps {
  active: NavSection;
  onSelect: (s: NavSection) => void;
  hosts: HostStatus[];
  activeHostId: string;
  onSelectHost: (id: string) => void;
  onAddHost: () => void;
  counts: {
    total: number;
    running: number;
    stopped: number;
    images: number;
    volumes: number;
    networks: number;
    stacks: number;
  };
  metrics: HostMetrics | null;
}

export function Sidebar({
  active,
  onSelect,
  hosts,
  activeHostId,
  onSelectHost,
  onAddHost,
  counts,
  metrics,
}: SidebarProps) {
  const cpuPct = Math.min(100, Math.max(0, metrics?.cpu_percent ?? 0));
  const memPct =
    metrics && metrics.mem_total_bytes > 0
      ? Math.min(100, (metrics.mem_used_bytes / metrics.mem_total_bytes) * 100)
      : 0;
  const diskPct =
    metrics && metrics.disk_total_bytes > 0
      ? Math.min(100, (metrics.disk_used_bytes / metrics.disk_total_bytes) * 100)
      : 0;

  const itemCls = (id: NavSection) =>
    `w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-md text-[13px] transition-colors ${
      active === id
        ? "bg-[#3d3636] text-ink font-medium"
        : "text-[#c8c2bf] hover:bg-[#342f2f] hover:text-ink"
    }`;

  return (
    <aside className="w-[228px] shrink-0 bg-sidebar border-r border-hairline flex flex-col select-none">
      {/* Host Switcher */}
      <div className="p-2.5 border-b border-hairline">
        <div className="flex items-center justify-between mb-1.5 px-1">
          <span className="text-[10px] uppercase tracking-wider text-muted font-medium">
            Active Host
          </span>
          <button
            onClick={onAddHost}
            title="Add SSH / Remote Host"
            className="text-muted hover:text-ubuntu transition-colors"
          >
            <Plus className="w-3.5 h-3.5" />
          </button>
        </div>
        <div className="flex items-center gap-1.5 bg-[#232020] border border-hairline rounded-md px-2 py-1.5">
          <Server className="w-3.5 h-3.5 text-ubuntu shrink-0" />
          <select
            value={activeHostId}
            onChange={(e) => onSelectHost(e.target.value)}
            className="bg-transparent text-xs text-ink w-full outline-none cursor-pointer truncate"
          >
            {hosts.map((h) => (
              <option key={h.id} value={h.id} className="bg-card text-ink">
                {h.name} ({h.kind})
              </option>
            ))}
          </select>
        </div>
      </div>

      {/* Navigation Sections */}
      <nav className="flex-1 overflow-y-auto px-2 py-2 space-y-3">
        <div>
          <p className="px-2.5 mb-1 text-[11px] font-medium text-muted">Monitoring</p>
          <div className="space-y-0.5">
            <button className={itemCls("dashboard")} onClick={() => onSelect("dashboard")}>
              <span className="flex items-center gap-2">
                <LayoutDashboard className="w-3.5 h-3.5" /> Dashboard
              </span>
            </button>
            <button className={itemCls("metrics")} onClick={() => onSelect("metrics")}>
              <span className="flex items-center gap-2">
                <Activity className="w-3.5 h-3.5" /> Metrics
              </span>
            </button>
            <button className={itemCls("logs")} onClick={() => onSelect("logs")}>
              <span className="flex items-center gap-2">
                <ScrollText className="w-3.5 h-3.5" /> Live Logs
              </span>
            </button>
          </div>
        </div>

        <div>
          <p className="px-2.5 mb-1 text-[11px] font-medium text-muted">Resources</p>
          <div className="space-y-0.5">
            <button className={itemCls("containers")} onClick={() => onSelect("containers")}>
              <span className="flex items-center gap-2">
                <Box className="w-3.5 h-3.5" />
                <span className="text-left">
                  <span className="block leading-tight">Containers</span>
                  <span className="block text-[10px] text-muted leading-tight mt-0.5">
                    {counts.running} Running · {counts.stopped} Stopped
                  </span>
                </span>
              </span>
              <span className="px-1.5 py-0.5 text-[10px] rounded bg-[#3c3636] text-ink">
                {counts.total}
              </span>
            </button>
            <button className={itemCls("images")} onClick={() => onSelect("images")}>
              <span className="flex items-center gap-2">
                <Package className="w-3.5 h-3.5" /> Images
              </span>
              <span className="px-1.5 py-0.5 text-[10px] rounded bg-[#3c3636] text-ink">
                {counts.images}
              </span>
            </button>
            <button className={itemCls("volumes")} onClick={() => onSelect("volumes")}>
              <span className="flex items-center gap-2">
                <Database className="w-3.5 h-3.5" /> Volumes
              </span>
              <span className="px-1.5 py-0.5 text-[10px] rounded bg-[#3c3636] text-ink">
                {counts.volumes}
              </span>
            </button>
            <button className={itemCls("networks")} onClick={() => onSelect("networks")}>
              <span className="flex items-center gap-2">
                <Network className="w-3.5 h-3.5" /> Networks
              </span>
              <span className="px-1.5 py-0.5 text-[10px] rounded bg-[#3c3636] text-ink">
                {counts.networks}
              </span>
            </button>
          </div>
        </div>

        <div>
          <p className="px-2.5 mb-1 text-[11px] font-medium text-muted">Deployments</p>
          <div className="space-y-0.5">
            <button className={itemCls("compose")} onClick={() => onSelect("compose")}>
              <span className="flex items-center gap-2">
                <Layers className="w-3.5 h-3.5" />
                <span className="text-left">
                  <span className="block leading-tight">Docker Compose</span>
                  <span className="block text-[10px] text-muted leading-tight mt-0.5">
                    {counts.stacks} Stacks
                  </span>
                </span>
              </span>
            </button>
            <button className={itemCls("swarm")} onClick={() => onSelect("swarm")}>
              <span className="flex items-center gap-2">
                <Globe className="w-3.5 h-3.5" /> Swarm / Clusters
              </span>
            </button>
            <button className={itemCls("registries")} onClick={() => onSelect("registries")}>
              <span className="flex items-center gap-2">
                <HardDrive className="w-3.5 h-3.5" />
                <span className="text-left">
                  <span className="block leading-tight">Registries</span>
                  <span className="block text-[10px] text-muted leading-tight mt-0.5">
                    Docker Hub, GHCR
                  </span>
                </span>
              </span>
            </button>
          </div>
        </div>

        <div>
          <p className="px-2.5 mb-1 text-[11px] font-medium text-muted">System</p>
          <div className="space-y-0.5">
            <button className={itemCls("events")} onClick={() => onSelect("events")}>
              <span className="flex items-center gap-2">
                <Bell className="w-3.5 h-3.5" /> Events
              </span>
            </button>
            <button className={itemCls("alerts")} onClick={() => onSelect("alerts")}>
              <span className="flex items-center gap-2">
                <Activity className="w-3.5 h-3.5 text-ubuntu" /> Alerts & Webhooks
              </span>
            </button>
            <button className={itemCls("hosts")} onClick={() => onSelect("hosts")}>
              <span className="flex items-center gap-2">
                <Server className="w-3.5 h-3.5" /> Hosts & SSH
              </span>
            </button>
            <button className={itemCls("daemon")} onClick={() => onSelect("daemon")}>
              <span className="flex items-center gap-2">
                <Settings className="w-3.5 h-3.5" /> Docker Daemon Config
              </span>
            </button>
            <button className={itemCls("limits")} onClick={() => onSelect("limits")}>
              <span className="flex items-center gap-2">
                <SlidersHorizontal className="w-3.5 h-3.5" /> Resource Limits
              </span>
            </button>
          </div>
        </div>
      </nav>

      {/* Footer Resource Meters */}
      <div className="border-t border-hairline px-3 py-2.5 space-y-2 text-[11px] bg-[#262323]">
        <div>
          <div className="flex justify-between text-muted mb-1">
            <span className="flex items-center gap-1">
              <Cpu className="w-3 h-3" /> CPU usage
            </span>
            <span className="text-ink font-mono">
              {metrics?.available ? `${cpuPct.toFixed(1)}%` : "SSH / Agent"}
            </span>
          </div>
          <div className="h-1 rounded-full bg-[#3a3434] overflow-hidden">
            <div
              className="h-full bg-ubuntu transition-all duration-300"
              style={{ width: `${metrics?.available ? cpuPct : 0}%` }}
            />
          </div>
        </div>

        <div>
          <div className="flex justify-between text-muted mb-1">
            <span>RAM usage</span>
            <span className="text-ink font-mono text-[10px]">
              {metrics?.available
                ? `${formatBytes(metrics.mem_used_bytes, 1)} / ${formatBytes(metrics.mem_total_bytes, 0)}`
                : "—"}
            </span>
          </div>
          <div className="h-1 rounded-full bg-[#3a3434] overflow-hidden">
            <div
              className="h-full bg-ubuntu transition-all duration-300"
              style={{ width: `${metrics?.available ? memPct : 0}%` }}
            />
          </div>
        </div>

        <div>
          <div className="flex justify-between text-muted mb-1">
            <span>Disk used</span>
            <span className="text-ink font-mono text-[10px]">
              {metrics?.available && metrics.disk_total_bytes > 0
                ? `${formatBytes(metrics.disk_used_bytes, 1)} / ${formatBytes(metrics.disk_total_bytes, 0)}`
                : "Agent req."}
            </span>
          </div>
          <div className="h-1 rounded-full bg-[#3a3434] overflow-hidden">
            <div
              className="h-full bg-ok transition-all duration-300"
              style={{ width: `${metrics?.available ? diskPct : 0}%` }}
            />
          </div>
        </div>
      </div>
    </aside>
  );
}
