import {
  ChevronRight,
  Download,
  FileText,
  Layers,
  LogOut,
  Menu,
  MoreVertical,
  Play,
  Plus,
  RotateCw,
  Search,
  Settings,
  Square,
  Star,
  Terminal,
  Trash2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { InspectorDrawer } from "./components/InspectorDrawer";
import {
  AddHostModal,
  AuthScreen,
  CommandPalette,
  InspectModal,
  PruneConfirmModal,
} from "./components/Modals";
import { CreateContainerModal, PullImageModal } from "./components/ContainerImageModals";
import {
  AlertsView,
  ManagedComposeView,
  SecuritySettingsView,
} from "./components/ProductionViews";
import {
  EventsView,
  HostsView,
  ImagesView,
  LiveLogsView,
  MetricsView,
  NetworksView,
  VolumesView,
} from "./components/ResourceViews";
import { Sidebar } from "./components/Sidebar";
import { DonutChart, Sparkline } from "./components/Sparkline";
import { TerminalModal } from "./components/TerminalModal";
import { ToastStack, type ToastItem } from "./components/Toast";
import { api } from "./lib/api";
import { filterContainers, formatBytes, formatPorts, formatRate, wsUrl } from "./lib/format";
import type {
  ComposeStackSummary,
  ContainerSummary,
  HostStatus,
  ImageSummary,
  NavSection,
  NetworkSummary,
  SystemInfo,
  TelemetrySnapshot,
  UserInfo,
  VolumeSummary,
} from "./lib/types";

export default function App() {
  const [authState, setAuthState] = useState<{
    loading: boolean;
    needsSetup: boolean;
    bootstrapRequired: boolean;
    statusError: string | null;
    user: UserInfo | null;
  }>({ loading: true, needsSetup: false, bootstrapRequired: false, statusError: null, user: null });

  const [wsState, setWsState] = useState<"live" | "reconnecting" | "offline">("offline");
  const [mobileMenu, setMobileMenu] = useState(false);
  const [selectedBulk, setSelectedBulk] = useState<Set<string>>(new Set());
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const toastSeq = useRef(1);

  const notify = useCallback((kind: "ok" | "error" | "info", text: string) => {
    const id = toastSeq.current++;
    setToasts((prev) => [...prev.slice(-3), { id, kind, text }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 4500);
  }, []);

  const [section, setSection] = useState<NavSection>("dashboard");
  const [hosts, setHosts] = useState<HostStatus[]>([]);
  const [activeHostId, setActiveHostId] = useState("local");
  const [systemInfo, setSystemInfo] = useState<SystemInfo | null>(null);
  const [containers, setContainers] = useState<ContainerSummary[]>([]);
  const [images, setImages] = useState<ImageSummary[]>([]);
  const [volumes, setVolumes] = useState<VolumeSummary[]>([]);
  const [networks, setNetworks] = useState<NetworkSummary[]>([]);
  const [stacks, setStacks] = useState<ComposeStackSummary[]>([]);
  const [telemetry, setTelemetry] = useState<TelemetrySnapshot | null>(null);
  const [daemonError, setDaemonError] = useState<string | null>(null);

  const [tab, setTab] = useState<"all" | "running" | "stopped" | "compose">("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [logTargetId, setLogTargetId] = useState<string | null>(null);

  const [showAddHost, setShowAddHost] = useState(false);
  const [showNewContainer, setShowNewContainer] = useState(false);
  const [newContainerImage, setNewContainerImage] = useState<string | undefined>(undefined);
  const [showPullImage, setShowPullImage] = useState(false);
  const [showPrune, setShowPrune] = useState(false);
  const [showPalette, setShowPalette] = useState(false);
  const [terminalTarget, setTerminalTarget] = useState<ContainerSummary | null>(null);
  const [inspectTarget, setInspectTarget] = useState<ContainerSummary | null>(null);
  const [menuOpenId, setMenuOpenId] = useState<string | null>(null);

  const checkAuthStatus = useCallback(() => {
    setAuthState((prev) => ({ ...prev, loading: true, statusError: null }));
    api
      .authStatus()
      .then((res) =>
        setAuthState({
          loading: false,
          needsSetup: res.needs_setup,
          bootstrapRequired: Boolean(res.bootstrap_required),
          statusError: null,
          user: res.user,
        }),
      )
      .catch((err) =>
        setAuthState({
          loading: false,
          needsSetup: false,
          bootstrapRequired: false,
          statusError: err instanceof Error ? err.message : "Could not reach Dockhand server",
          user: null,
        }),
      );
  }, []);

  useEffect(() => {
    checkAuthStatus();
  }, [checkAuthStatus]);

  // Global Ctrl+K search palette
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setShowPalette((v) => !v);
      } else if (e.key === "Escape") {
        setShowPalette(false);
        setMenuOpenId(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const refreshHosts = useCallback(async () => {
    if (!authState.user) return;
    try {
      const list = await api.listHosts();
      setHosts(list);
      if (list.length > 0 && !list.some((h) => h.id === activeHostId)) {
        setActiveHostId(list[0].id);
      }
    } catch {
      // ignore
    }
  }, [authState.user, activeHostId]);

  const refreshResources = useCallback(async () => {
    if (!authState.user) return;
    setDaemonError(null);
    try {
      const [info, conts, imgs, vols, nets, stks] = await Promise.all([
        api.systemInfo(activeHostId),
        api.listContainers(activeHostId),
        api.listImages(activeHostId),
        api.listVolumes(activeHostId),
        api.listNetworks(activeHostId),
        api.listCompose(activeHostId),
      ]);
      setSystemInfo(info);
      setContainers(conts);
      setImages(imgs);
      setVolumes(vols);
      setNetworks(nets);
      setStacks(stks);
      if (!selectedId && conts.length > 0) {
        setSelectedId(conts[0].id);
      }
    } catch (err) {
      setSystemInfo(null);
      setDaemonError(err instanceof Error ? err.message : "Docker daemon unavailable");
    }
  }, [authState.user, activeHostId, selectedId]);

  useEffect(() => {
    if (!authState.user) return;
    refreshHosts();
    refreshResources();
    const timer = window.setInterval(refreshResources, 5000);
    return () => window.clearInterval(timer);
  }, [authState.user, activeHostId, refreshHosts, refreshResources]);

  // Live telemetry WebSocket with exponential backoff reconnect & Page Visibility awareness
  useEffect(() => {
    if (!authState.user) return;
    let ws: WebSocket | null = null;
    let retryTimer: number | null = null;
    let attempts = 0;
    let closed = false;

    const connect = () => {
      if (closed || document.hidden) return;
      ws = new WebSocket(wsUrl(`/api/v1/ws/telemetry?host=${encodeURIComponent(activeHostId)}`));
      ws.onopen = () => {
        attempts = 0;
        setWsState("live");
      };
      ws.onmessage = (ev) => {
        try {
          const snap = JSON.parse(ev.data) as TelemetrySnapshot;
          setTelemetry(snap);
          setContainers((prev) =>
            prev.map((c) => {
              const pt = snap.container_stats.find((s) => s.id === c.id);
              if (!pt) return c;
              return {
                ...c,
                cpu_percent: pt.cpu_percent,
                mem_used_bytes: pt.mem_used_bytes,
                mem_limit_bytes: pt.mem_limit_bytes,
                net_rx_bytes_per_sec: pt.net_rx_bytes_per_sec,
                net_tx_bytes_per_sec: pt.net_tx_bytes_per_sec,
                block_read_bytes_per_sec: pt.block_read_bytes_per_sec,
                block_write_bytes_per_sec: pt.block_write_bytes_per_sec,
                cpu_history: [...c.cpu_history.slice(-29), pt.cpu_percent],
                net_history: [
                  ...c.net_history.slice(-29),
                  pt.net_rx_bytes_per_sec + pt.net_tx_bytes_per_sec,
                ],
              };
            }),
          );
        } catch {
          // ignore bad frame
        }
      };
      ws.onclose = () => {
        if (closed) return;
        setWsState("reconnecting");
        const delay = Math.min(15000, 1000 * Math.pow(2, attempts++));
        retryTimer = window.setTimeout(connect, delay);
      };
      ws.onerror = () => {
        ws?.close();
      };
    };

    const onVisibility = () => {
      if (document.hidden) {
        ws?.close();
        setWsState("offline");
      } else {
        connect();
      }
    };

    connect();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      closed = true;
      document.removeEventListener("visibilitychange", onVisibility);
      if (retryTimer) window.clearTimeout(retryTimer);
      ws?.close();
    };
  }, [authState.user, activeHostId]);

  const activeHost = hosts.find((h) => h.id === activeHostId);
  const runningCount = containers.filter((c) => c.state === "running").length;
  const stoppedCount = containers.length - runningCount;
  const composeCount = stacks.length;

  const filteredContainers = useMemo(
    () => filterContainers(containers, tab, searchQuery),
    [containers, tab, searchQuery],
  );
  const selectedContainer = containers.find((c) => c.id === selectedId) ?? null;

  const handleContainerAction = async (
    id: string,
    action: "start" | "stop" | "restart" | "pause" | "unpause",
  ) => {
    try {
      await api.containerAction(activeHostId, id, action);
      await refreshResources();
    } catch (err) {
      setDaemonError(err instanceof Error ? err.message : "Action failed");
    }
  };

  if (authState.loading) {
    return (
      <div className="h-screen bg-canvas flex items-center justify-center text-sm text-muted">
        Loading Dockhand…
      </div>
    );
  }

  if (!authState.user) {
    return (
      <AuthScreen
        needsSetup={authState.needsSetup}
        bootstrapRequired={authState.bootstrapRequired}
        statusError={authState.statusError}
        onRetryStatus={checkAuthStatus}
        onAuthenticated={(user) =>
          setAuthState({
            loading: false,
            needsSetup: false,
            bootstrapRequired: false,
            statusError: null,
            user,
          })
        }
      />
    );
  }

  const m = telemetry?.host_metrics ?? null;
  const memPct =
    m && m.mem_total_bytes > 0 ? Math.min(100, (m.mem_used_bytes / m.mem_total_bytes) * 100) : 0;

  return (
    <div className="h-screen flex flex-col bg-canvas text-ink overflow-hidden">
      {/* Top Window Chrome */}
      <header className="h-9 bg-chrome border-b border-hairline flex items-center justify-between px-4 shrink-0 select-none">
        <div className="flex items-center gap-2 text-xs text-muted">
          <button
            onClick={() => setMobileMenu((v) => !v)}
            className="md:hidden p-1 rounded hover:bg-[#3a3434] text-ink"
            aria-label="Toggle sidebar"
          >
            <Menu className="w-4 h-4" />
          </button>
          <span className="w-2.5 h-2.5 rounded-full bg-ubuntu" />
          <span className="font-semibold text-ink">Docker Control Center</span>
          <span className="text-[11px] text-muted hidden sm:inline">· Dockhand</span>
          <span
            className={`ml-2 text-[10px] px-1.5 py-0.5 rounded-full border ${
              wsState === "live"
                ? "border-ok/40 text-ok bg-ok/10"
                : wsState === "reconnecting"
                  ? "border-ubuntu/40 text-ubuntu bg-ubuntu/10"
                  : "border-hairline text-muted"
            }`}
          >
            {wsState === "live" ? "Live" : wsState === "reconnecting" ? "Reconnecting…" : "Paused"}
          </span>
        </div>
        <div className="flex items-center gap-3 text-xs text-muted">
          <span>
            {authState.user.username}{" "}
            <span className="text-[10px] uppercase text-ubuntu">({authState.user.role})</span>
          </span>
          <button
            onClick={async () => {
              await api.logout();
              setAuthState({
                loading: false,
                needsSetup: false,
                bootstrapRequired: false,
                statusError: null,
                user: null,
              });
            }}
            className="flex items-center gap-1 hover:text-ink"
            title="Sign out"
          >
            <LogOut className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      {/* Main Workspace */}
      <div className="flex-1 flex min-h-0 relative">
        <div
          className={`${
            mobileMenu ? "fixed inset-y-9 left-0 z-40 flex shadow-2xl" : "hidden"
          } md:flex`}
        >
          <Sidebar
            active={section}
            onSelect={(s) => {
              setSection(s);
              setMobileMenu(false);
            }}
            hosts={hosts}
            activeHostId={activeHostId}
            onSelectHost={(id) => {
              setActiveHostId(id);
              setSelectedId(null);
              setSelectedBulk(new Set());
            }}
            onAddHost={() => setShowAddHost(true)}
            counts={{
              total: containers.length,
              running: runningCount,
              stopped: stoppedCount,
              images: images.length,
              volumes: volumes.length,
              networks: networks.length,
              stacks: composeCount,
            }}
            metrics={m}
          />
        </div>

        {/* Center Canvas */}
        <main className="flex-1 flex flex-col min-w-0">
          {/* Action Header Bar */}
          <div className="px-5 py-3 border-b border-hairline bg-[#262323]/80 flex flex-wrap items-center justify-between gap-3 shrink-0">
            <div>
              <div className="flex items-center gap-1 text-base font-semibold leading-tight">
                <span className="text-muted">Containers</span>
                <ChevronRight className="w-4 h-4 text-muted" />
                <span>
                  {section === "dashboard" || section === "containers"
                    ? tab === "all"
                      ? "All"
                      : tab.charAt(0).toUpperCase() + tab.slice(1)
                    : section.charAt(0).toUpperCase() + section.slice(1)}
                </span>
              </div>
              <div className="mt-1 inline-flex items-center gap-1.5 text-[11px] px-2 py-0.5 rounded-full bg-ok/10 border border-ok/25 text-ok">
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    systemInfo?.daemon_running ? "bg-ok" : "bg-danger"
                  }`}
                />
                {systemInfo?.daemon_running
                  ? `Docker Daemon: Running (v${systemInfo.daemon_version}) • ${activeHost?.name ?? "Local Engine"}`
                  : `Docker Daemon: Offline • ${activeHost?.name ?? "Local Engine"}`}
                {systemInfo?.api_mismatch && (
                  <span className="ml-1 text-ubuntu">
                    (API {systemInfo.negotiated_api_version}/{systemInfo.api_version})
                  </span>
                )}
              </div>
            </div>

            {/* Global Search */}
            <button
              onClick={() => setShowPalette(true)}
              className="flex-1 max-w-sm flex items-center gap-2 bg-[#1f1c1c] border border-hairline hover:border-[#5b5353] rounded-md px-3 py-1.5 text-xs text-muted text-left"
            >
              <Search className="w-3.5 h-3.5" />
              <span className="truncate">
                Search containers, images, volumes, logs... (Ctrl + K)
              </span>
            </button>

            {/* Primary Actions */}
            <div className="flex items-center gap-1.5">
              <button
                onClick={() => {
                  setNewContainerImage(undefined);
                  setShowNewContainer(true);
                }}
                className="flex items-center gap-1 px-3 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium"
              >
                <Plus className="w-3.5 h-3.5" /> New Container
              </button>
              <button
                onClick={() => setShowPullImage(true)}
                className="flex items-center gap-1 px-2.5 py-1.5 rounded-md bg-[#342f2f] hover:bg-[#413b3b] border border-hairline text-xs"
              >
                <Download className="w-3.5 h-3.5" /> Pull Image
              </button>
              <button
                onClick={() => setSection("compose")}
                className="flex items-center gap-1 px-2.5 py-1.5 rounded-md bg-[#342f2f] hover:bg-[#413b3b] border border-hairline text-xs"
              >
                <Layers className="w-3.5 h-3.5" /> Compose Up
              </button>
              <button
                onClick={() => setShowPrune(true)}
                className="flex items-center gap-1 px-2.5 py-1.5 rounded-md bg-[#342f2f] hover:bg-[#413b3b] border border-hairline text-xs"
              >
                <Trash2 className="w-3.5 h-3.5" /> Prune System
              </button>
              <button
                onClick={() => setSection("settings")}
                className="p-1.5 rounded-md bg-[#342f2f] hover:bg-[#413b3b] border border-hairline text-muted hover:text-ink"
                title="Settings & Audit Log"
              >
                <Settings className="w-4 h-4" />
              </button>
            </div>
          </div>

          {/* Content Scroll Area */}
          <div className="flex-1 overflow-y-auto p-5 space-y-4">
            {daemonError && (
              <div className="bg-danger/10 border border-danger/40 text-[#f5b4ad] rounded-lg px-4 py-2.5 text-xs flex items-center justify-between gap-3">
                <span>
                  <strong className="font-semibold">Engine connection notice:</strong> {daemonError}
                </span>
                <button
                  onClick={() => setSection("hosts")}
                  className="px-2.5 py-1 rounded bg-danger/20 hover:bg-danger/30 text-white shrink-0"
                >
                  Configure Hosts / SSH
                </button>
              </div>
            )}

            {(section === "dashboard" || section === "containers") && (
              <>
                {/* KPI Summary Row */}
                <section className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-3">
                  <div className="bg-card border border-hairline rounded-lg p-3.5 flex items-center justify-between">
                    <div>
                      <p className="text-xs text-muted mb-1">Containers</p>
                      <p className="text-2xl font-bold leading-none">
                        {containers.length}{" "}
                        <span className="text-xs font-normal text-muted">Total</span>
                      </p>
                      <div className="mt-2.5 space-y-1 text-xs">
                        <p className="flex items-center gap-1.5 text-ink">
                          <span className="w-2 h-2 rounded-full bg-ok" /> {runningCount} Running
                        </p>
                        <p className="flex items-center gap-1.5 text-muted">
                          <span className="w-2 h-2 rounded-full bg-danger" /> {stoppedCount}{" "}
                          Stopped
                        </p>
                      </div>
                    </div>
                    <DonutChart running={runningCount} stopped={stoppedCount} size={62} />
                  </div>

                  <div className="bg-card border border-hairline rounded-lg p-3.5 flex flex-col justify-between">
                    <div>
                      <p className="text-xs text-muted">Live CPU</p>
                      <p className="text-2xl font-bold mt-1">
                        {(m?.cpu_percent ?? 0).toFixed(1)}%
                      </p>
                    </div>
                    <Sparkline
                      data={telemetry?.cpu_history ?? []}
                      color="#4ea1d3"
                      height={40}
                    />
                  </div>

                  <div className="bg-card border border-hairline rounded-lg p-3.5 flex flex-col justify-between">
                    <div>
                      <p className="text-xs text-muted">Live RAM</p>
                      <p className="text-2xl font-bold mt-1">
                        {formatBytes(m?.mem_used_bytes ?? 0, 1)}
                      </p>
                      <p className="text-[11px] text-muted">
                        / {m?.mem_total_bytes ? formatBytes(m.mem_total_bytes, 0) : "—"}
                      </p>
                    </div>
                    <div className="mt-2">
                      <div className="h-2 rounded-full bg-[#3a3434] overflow-hidden">
                        <div
                          className="h-full bg-ubuntu transition-all duration-300"
                          style={{ width: `${memPct}%` }}
                        />
                      </div>
                      <p className="text-[11px] text-ubuntu font-mono mt-1">
                        {memPct.toFixed(0)}%
                      </p>
                    </div>
                  </div>

                  <div className="flex flex-col gap-2.5">
                    <div className="flex-1 bg-card border border-hairline rounded-lg px-3.5 py-2.5 flex flex-col justify-center">
                      <p className="text-xs text-muted">Network I/O</p>
                      <p className="text-xs font-mono mt-1 flex items-center gap-3">
                        <span className="text-danger">
                          ↑ {formatRate(m?.net_rx_bytes_per_sec ?? 0)}
                        </span>
                        <span className="text-ok">
                          ↓ {formatRate(m?.net_tx_bytes_per_sec ?? 0)}
                        </span>
                      </p>
                    </div>
                    <div className="flex-1 bg-card border border-hairline rounded-lg px-3.5 py-2.5 flex flex-col justify-center">
                      <p className="text-xs text-muted">Disk I/O</p>
                      <p className="text-xs font-mono mt-1 text-ink">
                        {formatRate(m?.disk_read_bytes_per_sec ?? 0)} Read ·{" "}
                        {formatRate(m?.disk_write_bytes_per_sec ?? 0)} Write
                      </p>
                    </div>
                  </div>
                </section>

                {/* Containers Section & Filter Tabs */}
                <section className="space-y-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <h2 className="text-lg font-semibold">Containers</h2>
                    <input
                      value={searchQuery}
                      onChange={(e) => setSearchQuery(e.target.value)}
                      placeholder="Filter containers…"
                      className="bg-card border border-hairline rounded-md px-2.5 py-1 text-xs outline-none focus:border-ubuntu w-48"
                    />
                  </div>
                  <div className="flex items-center gap-1 bg-[#262323] border border-hairline rounded-md p-0.5 w-fit text-xs">
                    {(
                      [
                        ["all", `All (${containers.length})`],
                        ["running", `Running (${runningCount})`],
                        ["stopped", `Stopped (${stoppedCount})`],
                        ["compose", `Compose Stacks (${composeCount})`],
                      ] as const
                    ).map(([id, label]) => (
                      <button
                        key={id}
                        onClick={() => setTab(id)}
                        className={`px-3 py-1 rounded transition-colors ${
                          tab === id
                            ? "bg-[#3c3636] text-ink font-medium"
                            : "text-muted hover:text-ink"
                        }`}
                      >
                        {label}
                      </button>
                    ))}
                  </div>

                  {/* Bulk Action Bar */}
                  {selectedBulk.size > 0 && (
                    <div className="flex items-center justify-between bg-ubuntu/15 border border-ubuntu/40 rounded-md px-3 py-1.5 text-xs">
                      <span>{selectedBulk.size} container(s) selected</span>
                      <div className="flex items-center gap-1.5">
                        {(["start", "stop", "restart", "remove"] as const).map((act) => (
                          <button
                            key={act}
                            onClick={async () => {
                              try {
                                const res = await api.bulkContainerAction(
                                  activeHostId,
                                  Array.from(selectedBulk),
                                  act,
                                );
                                notify(
                                  res.errors.length ? "error" : "ok",
                                  `Bulk ${act}: ${res.ok} ok${res.errors.length ? `, ${res.errors.length} err` : ""}`,
                                );
                                setSelectedBulk(new Set());
                                refreshResources();
                              } catch (e) {
                                notify("error", e instanceof Error ? e.message : "Bulk failed");
                              }
                            }}
                            className={`px-2 py-0.5 rounded capitalize ${
                              act === "remove"
                                ? "bg-danger/30 text-white"
                                : "bg-[#363131] hover:bg-[#463f3f]"
                            }`}
                          >
                            {act}
                          </button>
                        ))}
                        <button
                          onClick={() => setSelectedBulk(new Set())}
                          className="text-muted hover:text-ink ml-2"
                        >
                          Clear
                        </button>
                      </div>
                    </div>
                  )}

                  {/* Containers Table */}
                  <div className="bg-card border border-hairline rounded-lg overflow-x-auto">
                    <table className="w-full text-xs min-w-[720px]">
                      <thead className="bg-[#262323] text-muted border-b border-hairline">
                        <tr>
                          <th className="w-8 px-3 py-2.5">
                            <input
                              type="checkbox"
                              checked={
                                filteredContainers.length > 0 &&
                                selectedBulk.size === filteredContainers.length
                              }
                              onChange={(e) => {
                                setSelectedBulk(
                                  e.target.checked
                                    ? new Set(filteredContainers.map((c) => c.id))
                                    : new Set(),
                                );
                              }}
                            />
                          </th>
                          <th className="text-left px-3.5 py-2.5 font-medium">Status</th>
                          <th className="text-left px-3.5 py-2.5 font-medium">Container Name</th>
                          <th className="text-left px-3.5 py-2.5 font-medium">Ports</th>
                          <th className="text-left px-3.5 py-2.5 font-medium">CPU</th>
                          <th className="text-left px-3.5 py-2.5 font-medium">RAM</th>
                          <th className="text-left px-3.5 py-2.5 font-medium">Network I/O</th>
                          <th className="text-right px-3.5 py-2.5 font-medium">Actions</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-hairline">
                        {filteredContainers.map((c) => {
                          const isRunning = c.state === "running";
                          const isSelected = c.id === selectedId;
                          const sparkColor = isSelected
                            ? "#e95420"
                            : c.cpu_percent > 3
                              ? "#4ea1d3"
                              : "#3fb950";
                          return (
                            <tr
                              key={c.id}
                              onClick={() => setSelectedId(c.id)}
                              className={`cursor-pointer transition-colors ${
                                isSelected ? "row-selected" : "hover:bg-cardHover"
                              }`}
                            >
                              <td
                                className="px-3 py-2.5"
                                onClick={(e) => e.stopPropagation()}
                              >
                                <input
                                  type="checkbox"
                                  checked={selectedBulk.has(c.id)}
                                  onChange={(e) => {
                                    const next = new Set(selectedBulk);
                                    if (e.target.checked) next.add(c.id);
                                    else next.delete(c.id);
                                    setSelectedBulk(next);
                                  }}
                                />
                              </td>
                              <td className="px-3.5 py-2.5">
                                <span
                                  className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium ${
                                    isRunning
                                      ? "bg-ok/15 text-ok border border-ok/30"
                                      : "bg-[#3a3535] text-muted border border-hairline"
                                  }`}
                                >
                                  <span
                                    className={`w-1.5 h-1.5 rounded-full ${
                                      isRunning ? "bg-ok" : "bg-muted"
                                    }`}
                                  />
                                  {c.state.charAt(0).toUpperCase() + c.state.slice(1)}
                                </span>
                              </td>
                              <td className="px-3.5 py-2.5">
                                <div className="flex items-center gap-1.5">
                                  <span className="font-semibold text-ink">{c.name}</span>
                                  <button
                                    onClick={async (e) => {
                                      e.stopPropagation();
                                      await api.togglePin(activeHostId, c.id);
                                      refreshResources();
                                    }}
                                    title={c.pinned ? "Unpin container" : "Pin container"}
                                    className={
                                      c.pinned
                                        ? "text-[#f1c40f]"
                                        : "text-transparent hover:text-muted group-hover:text-muted"
                                    }
                                  >
                                    <Star
                                      className={`w-3.5 h-3.5 ${c.pinned ? "fill-[#f1c40f]" : ""}`}
                                    />
                                  </button>
                                </div>
                                <p className="text-[11px] font-mono text-muted">{c.image}</p>
                              </td>
                              <td className="px-3.5 py-2.5 font-mono text-ink">
                                {formatPorts(c.ports)}
                              </td>
                              <td className="px-3.5 py-2.5">
                                <div className="w-24">
                                  <span className="text-[11px] font-mono block leading-none mb-0.5">
                                    {c.cpu_percent.toFixed(1)}%
                                  </span>
                                  <Sparkline
                                    data={c.cpu_history}
                                    color={sparkColor}
                                    height={18}
                                    fillOpacity={0.16}
                                  />
                                </div>
                              </td>
                              <td className="px-3.5 py-2.5 font-mono">
                                {formatBytes(c.mem_used_bytes, 0)}
                              </td>
                              <td className="px-3.5 py-2.5 font-mono text-muted">
                                {isRunning
                                  ? formatRate(c.net_rx_bytes_per_sec + c.net_tx_bytes_per_sec)
                                  : "-"}
                              </td>
                              <td
                                className="px-3.5 py-2.5 text-right relative"
                                onClick={(e) => e.stopPropagation()}
                              >
                                <div className="inline-flex items-center gap-1">
                                  {isRunning ? (
                                    <button
                                      onClick={() => handleContainerAction(c.id, "stop")}
                                      title="Stop"
                                      className="p-1.5 rounded bg-[#363131] hover:bg-danger/25 border border-hairline text-danger"
                                    >
                                      <Square className="w-3 h-3 fill-current" />
                                    </button>
                                  ) : (
                                    <button
                                      onClick={() => handleContainerAction(c.id, "start")}
                                      title="Start"
                                      className="p-1.5 rounded bg-[#363131] hover:bg-ok/25 border border-hairline text-ok"
                                    >
                                      <Play className="w-3 h-3 fill-current" />
                                    </button>
                                  )}
                                  <button
                                    onClick={() => handleContainerAction(c.id, "restart")}
                                    title="Restart"
                                    className="p-1.5 rounded bg-[#363131] hover:bg-[#463f3f] border border-hairline text-ink"
                                  >
                                    <RotateCw className="w-3 h-3" />
                                  </button>
                                  <button
                                    onClick={() => setTerminalTarget(c)}
                                    title="Terminal Exec"
                                    className="p-1.5 rounded bg-[#363131] hover:bg-[#463f3f] border border-hairline text-ink"
                                  >
                                    <Terminal className="w-3 h-3" />
                                  </button>
                                  <button
                                    onClick={() => {
                                      setLogTargetId(c.id);
                                      setSection("logs");
                                    }}
                                    title="View Logs"
                                    className="p-1.5 rounded bg-[#363131] hover:bg-[#463f3f] border border-hairline text-ink"
                                  >
                                    <FileText className="w-3 h-3" />
                                  </button>
                                  <button
                                    onClick={() =>
                                      setMenuOpenId(menuOpenId === c.id ? null : c.id)
                                    }
                                    className="p-1.5 rounded hover:bg-[#3f3939] text-muted hover:text-ink"
                                  >
                                    <MoreVertical className="w-3.5 h-3.5" />
                                  </button>
                                </div>
                                {menuOpenId === c.id && (
                                  <div className="absolute right-3 top-11 z-30 w-36 bg-[#2e2a2a] border border-hairline rounded-md shadow-xl py-1 text-left text-xs">
                                    <button
                                      className="w-full px-3 py-1.5 hover:bg-[#3e3838]"
                                      onClick={() => {
                                        setInspectTarget(c);
                                        setMenuOpenId(null);
                                      }}
                                    >
                                      Inspect JSON
                                    </button>
                                    <button
                                      className="w-full px-3 py-1.5 hover:bg-[#3e3838]"
                                      onClick={async () => {
                                        await api.togglePin(activeHostId, c.id);
                                        setMenuOpenId(null);
                                        refreshResources();
                                      }}
                                    >
                                      {c.pinned ? "Unpin Star" : "Pin Star"}
                                    </button>
                                    <button
                                      className="w-full px-3 py-1.5 text-danger hover:bg-danger/15"
                                      onClick={async () => {
                                        await api.removeContainer(activeHostId, c.id, true);
                                        setMenuOpenId(null);
                                        if (selectedId === c.id) setSelectedId(null);
                                        refreshResources();
                                      }}
                                    >
                                      Remove Container
                                    </button>
                                  </div>
                                )}
                              </td>
                            </tr>
                          );
                        })}
                        {filteredContainers.length === 0 && (
                          <tr>
                            <td colSpan={7} className="px-4 py-10 text-center text-muted">
                              {daemonError
                                ? "Connect a local or SSH Docker host to view containers."
                                : "No containers match the current filter."}
                            </td>
                          </tr>
                        )}
                      </tbody>
                    </table>
                  </div>
                </section>
              </>
            )}

            {section === "metrics" && <MetricsView telemetry={telemetry} />}
            {section === "logs" && (
              <LiveLogsView
                hostId={activeHostId}
                containers={containers}
                initialContainerId={logTargetId}
              />
            )}
            {section === "images" && (
              <ImagesView
                hostId={activeHostId}
                images={images}
                onRefresh={refreshResources}
                onOpenPull={() => setShowPullImage(true)}
              />
            )}
            {section === "volumes" && (
              <VolumesView
                hostId={activeHostId}
                volumes={volumes}
                onRefresh={refreshResources}
              />
            )}
            {section === "networks" && (
              <NetworksView
                hostId={activeHostId}
                networks={networks}
                onRefresh={refreshResources}
              />
            )}
            {section === "compose" && (
              <ErrorBoundary fallbackTitle="Compose Studio error">
                <ManagedComposeView
                  hostId={activeHostId}
                  stacks={stacks}
                  onNotify={notify}
                />
              </ErrorBoundary>
            )}
            {section === "events" && <EventsView hostId={activeHostId} />}
            {section === "alerts" && (
              <ErrorBoundary fallbackTitle="Alerts panel error">
                <AlertsView hostId={activeHostId} onNotify={notify} />
              </ErrorBoundary>
            )}
            {section === "hosts" && (
              <HostsView
                hosts={hosts}
                activeHostId={activeHostId}
                onSelect={(id) => {
                  setActiveHostId(id);
                  setSection("dashboard");
                }}
                onAddHost={() => setShowAddHost(true)}
                onRefresh={refreshHosts}
              />
            )}
            {(section === "daemon" || section === "settings") && (
              <ErrorBoundary fallbackTitle="Security panel error">
                <SecuritySettingsView
                  currentUser={authState.user}
                  systemInfo={systemInfo}
                  onNotify={notify}
                />
              </ErrorBoundary>
            )}
            {(section === "swarm" || section === "registries" || section === "limits") && (
              <div className="bg-card border border-hairline rounded-lg p-6 space-y-2">
                <h2 className="text-base font-semibold capitalize">{section}</h2>
                <p className="text-xs text-muted">
                  {section === "swarm"
                    ? systemInfo?.swarm_active
                      ? `Swarm active (Node ID: ${systemInfo.swarm_node_id})`
                      : "Docker Swarm is currently inactive on this host."
                    : section === "registries"
                      ? "Encrypted registry credentials (Docker Hub, GHCR) are scheduled for Phase 4. Use Pull Image for public images."
                      : "Per-container memory/CPU quotas are displayed in the Inspector Drawer and Metrics view."}
                </p>
              </div>
            )}
          </div>
        </main>

        {/* Right Inspector Drawer */}
        {(section === "dashboard" || section === "containers") && selectedContainer && (
          <InspectorDrawer
            hostId={activeHostId}
            container={selectedContainer}
            onClose={() => setSelectedId(null)}
            onAction={handleContainerAction}
            onOpenTerminal={(c) => setTerminalTarget(c)}
            onOpenInspect={(c) => setInspectTarget(c)}
            onOpenLogs={(c) => {
              setLogTargetId(c.id);
              setSection("logs");
            }}
          />
        )}
      </div>

      {/* Bottom Status Bar */}
      <footer className="h-7 bg-chrome border-t border-hairline px-4 flex items-center justify-between text-[11px] text-muted shrink-0 select-none">
        <div className="flex items-center gap-2 truncate">
          <span>
            Daemon:{" "}
            <span className={systemInfo?.daemon_running ? "text-ok" : "text-danger"}>
              {systemInfo?.daemon_running ? "Running" : "Offline"}
            </span>
          </span>
          <span>•</span>
          <span>
            Docker Compose {systemInfo?.compose_version ? `v${systemInfo.compose_version}` : "—"}
          </span>
          <span>•</span>
          <span>
            {runningCount}/{containers.length} containers active
          </span>
          <span>•</span>
          <span>
            Telemetry update: {Math.round((activeHost?.poll_interval_ms ?? 1000) / 1000)}s
          </span>
          <span>•</span>
          <button
            onClick={() => setSection("hosts")}
            className="hover:text-ink underline-offset-2 hover:underline"
          >
            Sync: {activeHost?.kind === "ssh" ? `SSH (${activeHost.name})` : activeHost?.name ?? "Local"}
          </button>
        </div>
        <span className="hidden md:inline font-mono text-[10px]">
          {activeHost?.transport_mode ?? "offline"}
        </span>
      </footer>

      {/* Modals */}
      {showAddHost && (
        <AddHostModal
          onClose={() => setShowAddHost(false)}
          onAdded={() => {
            refreshHosts();
            refreshResources();
          }}
        />
      )}
      {showNewContainer && (
        <CreateContainerModal
          hostId={activeHostId}
          initialImage={newContainerImage}
          localImages={images}
          volumesList={volumes}
          networksList={networks}
          onClose={() => {
            setShowNewContainer(false);
            setNewContainerImage(undefined);
          }}
          onCreated={() => {
            notify("ok", "Container deployed successfully");
            refreshResources();
          }}
        />
      )}
      {showPullImage && (
        <PullImageModal
          hostId={activeHostId}
          onClose={() => setShowPullImage(false)}
          onPulled={() => {
            notify("ok", "Image pulled");
            refreshResources();
          }}
          onRunImage={(img) => {
            setNewContainerImage(img);
            setShowNewContainer(true);
          }}
        />
      )}
      {showPrune && (
        <PruneConfirmModal
          onClose={() => setShowPrune(false)}
          onConfirm={async (opts) => {
            try {
              const res = await api.granularPrune(activeHostId, opts);
              notify(
                "ok",
                `Pruned ${res.containers_deleted ?? 0} containers, ${res.images_deleted ?? 0} images, ${res.volumes_deleted ?? 0} volumes`,
              );
            } catch (e) {
              notify("error", e instanceof Error ? e.message : "Prune failed");
            }
            setShowPrune(false);
            refreshResources();
          }}
        />
      )}
      {terminalTarget && (
        <TerminalModal
          hostId={activeHostId}
          container={terminalTarget}
          onClose={() => setTerminalTarget(null)}
        />
      )}
      {inspectTarget && (
        <InspectModal
          hostId={activeHostId}
          container={inspectTarget}
          isAdmin={authState.user.role === "admin"}
          onClose={() => setInspectTarget(null)}
        />
      )}
      {showPalette && (
        <CommandPalette
          containers={containers}
          onClose={() => setShowPalette(false)}
          onSelectContainer={(c) => {
            setSelectedId(c.id);
            setSection("dashboard");
          }}
          onNavigate={setSection}
        />
      )}
      <ToastStack
        toasts={toasts}
        onDismiss={(id) => setToasts((prev) => prev.filter((t) => t.id !== id))}
      />
    </div>
  );
}
