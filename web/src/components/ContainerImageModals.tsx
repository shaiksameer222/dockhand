import {
  CheckCircle2,
  ClipboardPaste,
  Copy,
  Download,
  Eye,
  EyeOff,
  Loader2,
  Play,
  Plus,
  Search,
  ShieldCheck,
  Star,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import { FormEvent, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import {
  parseDockerRun,
  suggestContainerName,
  type KvRow,
  type PortRow,
  type VolumeRow,
} from "../lib/dockerRunParser";
import { formatBytes, wsUrl } from "../lib/format";
import type { ImageSummary, NetworkSummary, VolumeSummary } from "../lib/types";

const POPULAR_IMAGES = [
  "nginx:alpine",
  "postgres:16-alpine",
  "redis:7-alpine",
  "node:20-alpine",
  "python:3.12-slim",
  "caddy:alpine",
  "ubuntu:24.04",
  "traefik:v3",
  "prom/prometheus:latest",
  "grafana/grafana:latest",
];

interface LayerProgress {
  id: string;
  status: string;
  current: number;
  total: number;
}

interface SearchHit {
  name: string;
  description: string;
  star_count: number;
  is_official: boolean;
}

export function PullImageModal({
  hostId,
  onClose,
  onPulled,
  onRunImage,
}: {
  hostId: string;
  onClose: () => void;
  onPulled: () => void;
  onRunImage?: (image: string) => void;
}) {
  const [image, setImage] = useState("");
  const [platform, setPlatform] = useState("");
  const [searchQuery, setSearchQuery] = useState("");
  const [searchHits, setSearchHits] = useState<SearchHit[]>([]);
  const [searching, setSearching] = useState(false);

  const [pulling, setPulling] = useState(false);
  const [doneOk, setDoneOk] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [statusLine, setStatusLine] = useState<string | null>(null);
  const [layers, setLayers] = useState<Record<string, LayerProgress>>({});
  const wsRef = useRef<WebSocket | null>(null);

  // Debounced Docker Hub search via daemon
  useEffect(() => {
    const q = searchQuery.trim();
    if (q.length < 2) {
      setSearchHits([]);
      return;
    }
    const timer = window.setTimeout(async () => {
      setSearching(true);
      try {
        const res = await fetch(
          `/api/v1/images/search?host=${encodeURIComponent(hostId)}&q=${encodeURIComponent(q)}&limit=12`,
          { credentials: "same-origin" },
        );
        if (res.ok) {
          setSearchHits((await res.json()) as SearchHit[]);
        }
      } catch {
        // ignore search errors (offline registry / rate limit)
      } finally {
        setSearching(false);
      }
    }, 350);
    return () => window.clearTimeout(timer);
  }, [hostId, searchQuery]);

  useEffect(() => {
    return () => {
      wsRef.current?.close();
    };
  }, []);

  const layerList = useMemo(() => Object.values(layers), [layers]);
  const totalBytes = layerList.reduce((acc, l) => acc + l.total, 0);
  const currentBytes = layerList.reduce((acc, l) => acc + Math.min(l.current, l.total || l.current), 0);
  const overallPct =
    doneOk
      ? 100
      : totalBytes > 0
        ? Math.min(99, Math.round((currentBytes / totalBytes) * 100))
        : 0;

  const startPull = (targetRef?: string) => {
    const ref = (targetRef ?? image).trim();
    if (!ref) return;
    setImage(ref);
    setPulling(true);
    setDoneOk(false);
    setErrorMsg(null);
    setLayers({});
    setStatusLine(`Connecting to pull ${ref}…`);

    const params = new URLSearchParams({ host: hostId, image: ref });
    if (platform) params.set("platform", platform);
    const ws = new WebSocket(wsUrl(`/api/v1/ws/images/pull?${params.toString()}`));
    wsRef.current = ws;

    ws.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data) as {
          id?: string | null;
          status: string;
          current?: number | null;
          total?: number | null;
          done: boolean;
          error?: string | null;
        };
        if (msg.error) {
          setErrorMsg(msg.error);
          setPulling(false);
          ws.close();
          return;
        }
        if (msg.id) {
          const id = msg.id;
          setLayers((prev) => {
            const existing = prev[id] ?? { id, status: "", current: 0, total: 0 };
            const isComplete =
              msg.status.includes("complete") || msg.status.includes("Already exists");
            return {
              ...prev,
              [id]: {
                id,
                status: msg.status || existing.status,
                current: isComplete
                  ? msg.total ?? existing.total
                  : msg.current ?? existing.current,
                total: msg.total ?? existing.total,
              },
            };
          });
        } else if (msg.status) {
          setStatusLine(msg.status);
        }
        if (msg.done) {
          setPulling(false);
          setDoneOk(true);
          onPulled();
          ws.close();
        }
      } catch {
        // ignore bad chunk
      }
    };
    ws.onerror = () => {
      setErrorMsg("WebSocket connection failed while pulling image.");
      setPulling(false);
    };
    ws.onclose = () => {
      wsRef.current = null;
      setPulling(false);
    };
  };

  const cancelPull = () => {
    wsRef.current?.close();
    wsRef.current = null;
    setPulling(false);
    setStatusLine("Pull cancelled.");
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4">
      <div className="w-full max-w-2xl max-h-[88vh] bg-card border border-hairline rounded-xl flex flex-col overflow-hidden shadow-2xl">
        {/* Header */}
        <div className="px-5 py-3 bg-chrome border-b border-hairline flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Download className="w-4 h-4 text-ubuntu" />
            <h3 className="text-sm font-semibold">Pull Image & Registry Search</h3>
          </div>
          <button onClick={onClose} className="text-muted hover:text-ink">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-5 overflow-y-auto space-y-4 text-xs">
          {/* Image Reference + Platform */}
          <div className="grid grid-cols-1 md:grid-cols-12 gap-2">
            <div className="md:col-span-8">
              <label className="block text-muted mb-1">Image Reference</label>
              <input
                value={image}
                onChange={(e) => setImage(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && !pulling) {
                    e.preventDefault();
                    startPull();
                  }
                }}
                placeholder="nginx:alpine  or  ghcr.io/org/app:v1.2"
                className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono text-ink outline-none focus:border-ubuntu"
              />
            </div>
            <div className="md:col-span-4">
              <label className="block text-muted mb-1">Platform (optional)</label>
              <select
                value={platform}
                onChange={(e) => setPlatform(e.target.value)}
                className="w-full bg-[#201d1d] border border-hairline rounded-md px-2.5 py-2 text-ink outline-none"
              >
                <option value="">Host default</option>
                <option value="linux/amd64">linux/amd64</option>
                <option value="linux/arm64">linux/arm64</option>
                <option value="linux/arm/v7">linux/arm/v7</option>
              </select>
            </div>
          </div>

          {/* Action Row */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap gap-1.5">
              {POPULAR_IMAGES.slice(0, 6).map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => setImage(preset)}
                  className="px-2 py-0.5 rounded bg-[#232020] hover:bg-[#383333] border border-hairline font-mono text-[10px] text-muted hover:text-ink"
                >
                  {preset}
                </button>
              ))}
            </div>
            <div className="flex items-center gap-2">
              {pulling ? (
                <button
                  onClick={cancelPull}
                  className="px-3 py-1.5 rounded-md bg-danger/20 border border-danger/50 text-danger font-medium"
                >
                  Cancel
                </button>
              ) : (
                <button
                  disabled={!image.trim()}
                  onClick={() => startPull()}
                  className="flex items-center gap-1.5 px-4 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white font-medium disabled:opacity-50"
                >
                  <Download className="w-3.5 h-3.5" /> Pull Image
                </button>
              )}
              {doneOk && onRunImage && (
                <button
                  onClick={() => {
                    onRunImage(image.trim());
                    onClose();
                  }}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-ok text-black font-medium hover:brightness-110"
                >
                  <Play className="w-3.5 h-3.5 fill-current" /> Run Container
                </button>
              )}
            </div>
          </div>

          {/* Streaming Layer Progress Panel */}
          {(pulling || layerList.length > 0 || errorMsg || statusLine) && (
            <div className="bg-[#191717] border border-hairline rounded-lg p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 font-medium">
                  {pulling && <Loader2 className="w-3.5 h-3.5 animate-spin text-ubuntu" />}
                  {doneOk && <CheckCircle2 className="w-3.5 h-3.5 text-ok" />}
                  {errorMsg && <XCircle className="w-3.5 h-3.5 text-danger" />}
                  <span className={errorMsg ? "text-danger" : doneOk ? "text-ok" : "text-ink"}>
                    {errorMsg ?? statusLine ?? "Pulling…"}
                  </span>
                </span>
                {(totalBytes > 0 || doneOk) && (
                  <span className="font-mono text-[11px] text-muted">
                    {totalBytes > 0
                      ? `${formatBytes(currentBytes)} / ${formatBytes(totalBytes)} (${overallPct}%)`
                      : "100%"}
                  </span>
                )}
              </div>

              {(pulling || doneOk) && (
                <div className="h-1.5 rounded-full bg-[#332d2d] overflow-hidden">
                  <div
                    className={`h-full transition-all duration-200 ${doneOk ? "bg-ok" : "bg-ubuntu"}`}
                    style={{ width: `${overallPct}%` }}
                  />
                </div>
              )}

              {layerList.length > 0 && (
                <div className="max-h-40 overflow-y-auto space-y-1 pt-1 font-mono text-[10px]">
                  {layerList.map((l) => {
                    const pct =
                      l.status.includes("complete") || l.status.includes("Already exists")
                        ? 100
                        : l.total > 0
                          ? Math.round((l.current / l.total) * 100)
                          : 0;
                    return (
                      <div key={l.id} className="grid grid-cols-12 items-center gap-2">
                        <span className="col-span-2 text-muted truncate">{l.id.slice(0, 10)}</span>
                        <span className="col-span-4 truncate text-[#c9c3c0]">{l.status}</span>
                        <div className="col-span-4 h-1 rounded bg-[#332d2d] overflow-hidden">
                          <div
                            className={`h-full ${pct === 100 ? "bg-ok" : "bg-cyanLine"}`}
                            style={{ width: `${pct}%` }}
                          />
                        </div>
                        <span className="col-span-2 text-right text-muted">
                          {l.total > 0 ? `${pct}%` : ""}
                        </span>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          )}

          {/* Live Registry Search */}
          <div className="border-t border-hairline pt-3 space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-[11px] uppercase tracking-wider text-muted font-medium">
                Search Docker Hub
              </span>
              {searching && <Loader2 className="w-3.5 h-3.5 animate-spin text-muted" />}
            </div>
            <div className="flex items-center gap-2 bg-[#201d1d] border border-hairline rounded-md px-3 py-1.5">
              <Search className="w-3.5 h-3.5 text-muted" />
              <input
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Search official or community images (e.g. caddy, minio, mongo)…"
                className="w-full bg-transparent outline-none text-ink"
              />
            </div>
            {searchHits.length > 0 && (
              <div className="max-h-48 overflow-y-auto divide-y divide-hairline border border-hairline rounded-md bg-[#221f1f]">
                {searchHits.map((hit) => (
                  <button
                    key={hit.name}
                    onClick={() => setImage(hit.name.includes(":") ? hit.name : `${hit.name}:latest`)}
                    className="w-full px-3 py-2 text-left hover:bg-[#322d2d] flex items-center justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="font-mono font-medium text-ink">{hit.name}</span>
                        {hit.is_official && (
                          <span className="text-[9px] px-1.5 py-0.5 rounded bg-ok/15 text-ok uppercase">
                            Official
                          </span>
                        )}
                      </div>
                      <p className="text-[11px] text-muted truncate">
                        {hit.description || "No description"}
                      </p>
                    </div>
                    <span className="flex items-center gap-1 text-[11px] text-muted shrink-0">
                      <Star className="w-3 h-3 text-[#f1c40f]" /> {hit.star_count}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

const TEMPLATES: {
  label: string;
  image: string;
  name: string;
  ports: PortRow[];
  volumes: VolumeRow[];
  env: KvRow[];
  memoryMb?: string;
}[] = [
  {
    label: "Nginx",
    image: "nginx:alpine",
    name: "nginx-web",
    ports: [{ host: "8080", container: "80", protocol: "tcp" }],
    volumes: [],
    env: [],
    memoryMb: "256",
  },
  {
    label: "Postgres 16",
    image: "postgres:16-alpine",
    name: "postgres-db",
    ports: [{ host: "5432", container: "5432", protocol: "tcp" }],
    volumes: [{ source: "pgdata", target: "/var/lib/postgresql/data", mode: "rw" }],
    env: [
      { key: "POSTGRES_USER", value: "app" },
      { key: "POSTGRES_PASSWORD", value: "changeme" },
      { key: "POSTGRES_DB", value: "appdb" },
    ],
    memoryMb: "1024",
  },
  {
    label: "Redis 7",
    image: "redis:7-alpine",
    name: "redis-cache",
    ports: [{ host: "6379", container: "6379", protocol: "tcp" }],
    volumes: [{ source: "redisdata", target: "/data", mode: "rw" }],
    env: [],
    memoryMb: "512",
  },
  {
    label: "Caddy",
    image: "caddy:alpine",
    name: "caddy-proxy",
    ports: [
      { host: "80", container: "80", protocol: "tcp" },
      { host: "443", container: "443", protocol: "tcp" },
    ],
    volumes: [{ source: "caddy_data", target: "/data", mode: "rw" }],
    env: [],
    memoryMb: "256",
  },
  {
    label: "Node 20",
    image: "node:20-alpine",
    name: "node-app",
    ports: [{ host: "3000", container: "3000", protocol: "tcp" }],
    volumes: [],
    env: [{ key: "NODE_ENV", value: "production" }],
    memoryMb: "512",
  },
];

const CAP_PRESETS = ["NET_BIND_SERVICE", "NET_RAW", "CHOWN", "SETUID", "SETGID", "SYS_TIME"];

export function CreateContainerModal({
  hostId,
  initialImage,
  localImages,
  volumesList,
  networksList,
  onClose,
  onCreated,
}: {
  hostId: string;
  initialImage?: string;
  localImages: ImageSummary[];
  volumesList: VolumeSummary[];
  networksList: NetworkSummary[];
  onClose: () => void;
  onCreated: () => void;
}) {
  const [tab, setTab] = useState<"basic" | "network" | "storage" | "resources" | "preview">("basic");
  const [name, setName] = useState(initialImage ? suggestContainerName(initialImage) : "");
  const [image, setImage] = useState(initialImage ?? "nginx:alpine");
  const [cmd, setCmd] = useState("");
  const [workingDir, setWorkingDir] = useState("");
  const [user, setUser] = useState("");
  const [autoPull, setAutoPull] = useState(true);
  const [startImmediately, setStartImmediately] = useState(true);

  const [ports, setPorts] = useState<PortRow[]>([{ host: "8081", container: "80", protocol: "tcp" }]);
  const [network, setNetwork] = useState("");

  const [volumes, setVolumes] = useState<VolumeRow[]>([]);
  const [env, setEnv] = useState<KvRow[]>([]);
  const [showEnvValues, setShowEnvValues] = useState(false);
  const [labels, setLabels] = useState<KvRow[]>([]);
  const [bulkEnvText, setBulkEnvText] = useState("");
  const [showBulkEnv, setShowBulkEnv] = useState(false);

  const [memoryMb, setMemoryMb] = useState("");
  const [cpuCores, setCpuCores] = useState("");
  const [pidsLimit, setPidsLimit] = useState("");
  const [restartPolicy, setRestartPolicy] = useState("unless-stopped");
  const [readOnly, setReadOnly] = useState(false);
  const [dropAllCaps, setDropAllCaps] = useState(false);
  const [capAdd, setCapAdd] = useState<string[]>([]);

  const [showImportRun, setShowImportRun] = useState(false);
  const [runInput, setRunInput] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const localTags = useMemo(() => {
    const set = new Set<string>();
    for (const img of localImages) {
      for (const t of img.repo_tags) {
        if (t && t !== "<none>:<none>") set.add(t);
      }
    }
    return Array.from(set).sort();
  }, [localImages]);

  const applyTemplate = (tpl: (typeof TEMPLATES)[number]) => {
    setImage(tpl.image);
    setName(tpl.name);
    setPorts(tpl.ports.map((p) => ({ ...p })));
    setVolumes(tpl.volumes.map((v) => ({ ...v })));
    setEnv(tpl.env.map((e) => ({ ...e })));
    setMemoryMb(tpl.memoryMb ?? "");
    setError(null);
  };

  const applyDockerRun = () => {
    const p = parseDockerRun(runInput);
    if (p.name) setName(p.name);
    if (p.image) setImage(p.image);
    if (p.ports.length) setPorts(p.ports);
    if (p.volumes.length) setVolumes(p.volumes);
    if (p.env.length) setEnv(p.env);
    if (p.labels.length) setLabels(p.labels);
    if (p.network) setNetwork(p.network);
    if (p.restartPolicy) setRestartPolicy(p.restartPolicy);
    if (p.workingDir) setWorkingDir(p.workingDir);
    if (p.user) setUser(p.user);
    if (p.memoryLimitMb) setMemoryMb(p.memoryLimitMb);
    if (p.cpuLimitCores) setCpuCores(p.cpuLimitCores);
    if (p.readOnlyRootfs !== undefined) setReadOnly(p.readOnlyRootfs);
    if (p.capDrop.includes("ALL")) setDropAllCaps(true);
    if (p.capAdd.length) setCapAdd(p.capAdd);
    if (p.cmd) setCmd(p.cmd);
    setShowImportRun(false);
    setRunInput("");
  };

  const previewCommand = useMemo(() => {
    const parts = ["docker run"];
    if (startImmediately) parts.push("-d");
    const finalName = name.trim() || suggestContainerName(image);
    parts.push(`--name ${finalName}`);
    if (restartPolicy && restartPolicy !== "no") parts.push(`--restart ${restartPolicy}`);
    if (network) parts.push(`--network ${network}`);
    if (memoryMb) parts.push(`-m ${memoryMb}m`);
    if (cpuCores) parts.push(`--cpus ${cpuCores}`);
    if (pidsLimit) parts.push(`--pids-limit ${pidsLimit}`);
    if (workingDir.trim()) parts.push(`-w ${workingDir.trim()}`);
    if (user.trim()) parts.push(`-u ${user.trim()}`);
    if (readOnly) parts.push("--read-only");
    if (dropAllCaps) parts.push("--cap-drop ALL");
    capAdd.forEach((c) => parts.push(`--cap-add ${c}`));
    ports
      .filter((p) => p.host.trim() && p.container.trim())
      .forEach((p) =>
        parts.push(
          `-p ${p.host.trim()}:${p.container.trim()}${p.protocol === "udp" ? "/udp" : ""}`,
        ),
      );
    volumes
      .filter((v) => v.source.trim() && v.target.trim())
      .forEach((v) => parts.push(`-v ${v.source.trim()}:${v.target.trim()}:${v.mode}`));
    env
      .filter((e) => e.key.trim())
      .forEach((e) => parts.push(`-e ${e.key.trim()}=${JSON.stringify(e.value)}`));
    labels
      .filter((l) => l.key.trim())
      .forEach((l) => parts.push(`-l ${l.key.trim()}=${JSON.stringify(l.value)}`));
    parts.push(image.trim() || "image:tag");
    if (cmd.trim()) parts.push(cmd.trim());
    return parts.join(" \\\n  ");
  }, [
    name,
    image,
    startImmediately,
    restartPolicy,
    network,
    memoryMb,
    cpuCores,
    pidsLimit,
    workingDir,
    user,
    readOnly,
    dropAllCaps,
    capAdd,
    ports,
    volumes,
    env,
    labels,
    cmd,
  ]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const finalName = name.trim() || suggestContainerName(image);
    setBusy(true);
    setError(null);
    try {
      const labelMap: Record<string, string> = {};
      labels.filter((l) => l.key.trim()).forEach((l) => {
        labelMap[l.key.trim()] = l.value;
      });
      await api.createContainer(hostId, {
        name: finalName,
        image: image.trim(),
        ports: ports
          .filter((p) => p.host.trim() && p.container.trim())
          .map(
            (p) =>
              `${p.host.trim()}:${p.container.trim()}${p.protocol === "udp" ? "/udp" : ""}`,
          ),
        volumes: volumes
          .filter((v) => v.source.trim() && v.target.trim())
          .map((v) => `${v.source.trim()}:${v.target.trim()}:${v.mode}`),
        env: env.filter((r) => r.key.trim()).map((r) => `${r.key.trim()}=${r.value}`),
        labels: labelMap,
        network: network || null,
        working_dir: workingDir.trim() || null,
        user: user.trim() || null,
        cmd: cmd.trim() ? cmd.trim().split(/\s+/) : [],
        memory_limit_mb: memoryMb ? Number(memoryMb) : null,
        cpu_limit_cores: cpuCores ? Number(cpuCores) : null,
        pids_limit: pidsLimit ? Number(pidsLimit) : null,
        read_only_rootfs: readOnly,
        cap_drop: dropAllCaps ? ["ALL"] : [],
        cap_add: capAdd,
        auto_pull: autoPull,
        start_immediately: startImmediately,
        restart_policy: restartPolicy,
      });
      onCreated();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create container");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/75 flex items-center justify-center p-4">
      <form
        onSubmit={submit}
        className="w-full max-w-3xl max-h-[90vh] bg-card border border-hairline rounded-xl flex flex-col overflow-hidden shadow-2xl"
      >
        {/* Header */}
        <div className="px-5 py-3 bg-chrome border-b border-hairline flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Plus className="w-4 h-4 text-ubuntu" />
            <h3 className="text-sm font-semibold">Deploy New Container</h3>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setShowImportRun((v) => !v)}
              className="flex items-center gap-1 px-2.5 py-1 rounded border border-hairline bg-[#322d2d] hover:bg-[#403939] text-[11px]"
            >
              <ClipboardPaste className="w-3 h-3" /> Import `docker run`
            </button>
            <button type="button" onClick={onClose} className="text-muted hover:text-ink">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Optional docker run Importer */}
        {showImportRun && (
          <div className="px-5 py-3 bg-[#1d1a1a] border-b border-hairline space-y-2 text-xs">
            <textarea
              rows={2}
              value={runInput}
              onChange={(e) => setRunInput(e.target.value)}
              placeholder="Paste: docker run -d --name api -p 3000:3000 -e NODE_ENV=production node:20-alpine"
              className="w-full bg-card border border-hairline rounded p-2 font-mono text-[11px] outline-none focus:border-ubuntu"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowImportRun(false)}
                className="px-2.5 py-1 rounded bg-[#363131]"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={applyDockerRun}
                className="px-3 py-1 rounded bg-ubuntu text-white font-medium"
              >
                Parse & Fill Wizard
              </button>
            </div>
          </div>
        )}

        {/* Quick Templates + Tabs */}
        <div className="px-5 pt-3 pb-2 border-b border-hairline bg-[#262323] space-y-2.5">
          <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
            <span className="text-muted mr-1">Quick start:</span>
            {TEMPLATES.map((t) => (
              <button
                key={t.label}
                type="button"
                onClick={() => applyTemplate(t)}
                className="px-2 py-0.5 rounded bg-card hover:bg-[#3a3434] border border-hairline text-ink"
              >
                {t.label}
              </button>
            ))}
          </div>
          <div className="flex gap-1 text-xs overflow-x-auto">
            {(
              [
                ["basic", "Basic"],
                ["network", `Ports & Net (${ports.filter((p) => p.container).length})`],
                ["storage", `Storage & Env (${volumes.length + env.length})`],
                ["resources", "Limits & Security"],
                ["preview", "docker run"],
              ] as const
            ).map(([id, label]) => (
              <button
                key={id}
                type="button"
                onClick={() => setTab(id)}
                className={`px-3 py-1.5 rounded-t-md border-b-2 transition-colors whitespace-nowrap ${
                  tab === id
                    ? "border-ubuntu text-ink font-medium bg-card/60"
                    : "border-transparent text-muted hover:text-ink"
                }`}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-5 space-y-3 text-xs">
          {tab === "basic" && (
            <>
              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                <div>
                  <label className="block text-muted mb-1">Container Name</label>
                  <input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder={suggestContainerName(image)}
                    className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 outline-none focus:border-ubuntu"
                  />
                </div>
                <div>
                  <label className="block text-muted mb-1">Image (pick local or type any)</label>
                  <input
                    list="dockhand-local-images"
                    value={image}
                    onChange={(e) => setImage(e.target.value)}
                    className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono outline-none focus:border-ubuntu"
                    required
                  />
                  <datalist id="dockhand-local-images">
                    {localTags.map((t) => (
                      <option key={t} value={t} />
                    ))}
                  </datalist>
                </div>
              </div>
              <div>
                <label className="block text-muted mb-1">Command Override (optional)</label>
                <input
                  value={cmd}
                  onChange={(e) => setCmd(e.target.value)}
                  placeholder="e.g. --appendonly yes"
                  className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono outline-none focus:border-ubuntu"
                />
              </div>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-muted mb-1">Working Directory (optional)</label>
                  <input
                    value={workingDir}
                    onChange={(e) => setWorkingDir(e.target.value)}
                    placeholder="/app"
                    className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono outline-none focus:border-ubuntu"
                  />
                </div>
                <div>
                  <label className="block text-muted mb-1">Run As User (optional)</label>
                  <input
                    value={user}
                    onChange={(e) => setUser(e.target.value)}
                    placeholder="1000:1000"
                    className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono outline-none focus:border-ubuntu"
                  />
                </div>
              </div>
              <div className="flex flex-wrap gap-5 pt-1 text-muted">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={autoPull}
                    onChange={(e) => setAutoPull(e.target.checked)}
                  />
                  Auto-pull image if missing locally
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={startImmediately}
                    onChange={(e) => setStartImmediately(e.target.checked)}
                  />
                  Start container immediately
                </label>
              </div>
            </>
          )}

          {tab === "network" && (
            <div className="space-y-4">
              <div>
                <div className="flex items-center justify-between mb-2">
                  <label className="font-medium text-ink">Port Mappings</label>
                  <button
                    type="button"
                    onClick={() =>
                      setPorts((prev) => [...prev, { host: "", container: "", protocol: "tcp" }])
                    }
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                  >
                    <Plus className="w-3 h-3" /> Add Port
                  </button>
                </div>
                <div className="space-y-2">
                  {ports.map((row, idx) => (
                    <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                      <input
                        value={row.host}
                        onChange={(e) =>
                          setPorts((p) =>
                            p.map((r, i) => (i === idx ? { ...r, host: e.target.value } : r)),
                          )
                        }
                        placeholder="Host port (8080)"
                        className="col-span-4 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <span className="col-span-1 text-center text-muted">→</span>
                      <input
                        value={row.container}
                        onChange={(e) =>
                          setPorts((p) =>
                            p.map((r, i) => (i === idx ? { ...r, container: e.target.value } : r)),
                          )
                        }
                        placeholder="Container (80)"
                        className="col-span-4 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <select
                        value={row.protocol}
                        onChange={(e) =>
                          setPorts((p) =>
                            p.map((r, i) =>
                              i === idx
                                ? { ...r, protocol: e.target.value as "tcp" | "udp" }
                                : r,
                            ),
                          )
                        }
                        className="col-span-2 bg-[#201d1d] border border-hairline rounded px-2 py-1.5"
                      >
                        <option value="tcp">TCP</option>
                        <option value="udp">UDP</option>
                      </select>
                      <button
                        type="button"
                        onClick={() => setPorts((p) => p.filter((_, i) => i !== idx))}
                        className="col-span-1 flex justify-center text-muted hover:text-danger"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>

              <div>
                <label className="block font-medium text-ink mb-1">Docker Network</label>
                <select
                  value={network}
                  onChange={(e) => setNetwork(e.target.value)}
                  className="w-full bg-[#201d1d] border border-hairline rounded-md px-3 py-2 font-mono"
                >
                  <option value="">Default (bridge)</option>
                  {networksList.map((n) => (
                    <option key={n.id} value={n.name}>
                      {n.name} ({n.driver}{n.subnet ? ` · ${n.subnet}` : ""})
                    </option>
                  ))}
                </select>
              </div>
            </div>
          )}

          {tab === "storage" && (
            <div className="space-y-4">
              {/* Volumes */}
              <div>
                <div className="flex items-center justify-between mb-2">
                  <label className="font-medium text-ink">Volumes & Bind Mounts</label>
                  <button
                    type="button"
                    onClick={() =>
                      setVolumes((v) => [...v, { source: "", target: "", mode: "rw" }])
                    }
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                  >
                    <Plus className="w-3 h-3" /> Add Volume
                  </button>
                </div>
                <datalist id="dockhand-volumes">
                  {volumesList.map((v) => (
                    <option key={v.name} value={v.name} />
                  ))}
                </datalist>
                <div className="space-y-2">
                  {volumes.map((row, idx) => (
                    <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                      <input
                        list="dockhand-volumes"
                        value={row.source}
                        onChange={(e) =>
                          setVolumes((v) =>
                            v.map((r, i) => (i === idx ? { ...r, source: e.target.value } : r)),
                          )
                        }
                        placeholder="volume or /host/path"
                        className="col-span-5 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <input
                        value={row.target}
                        onChange={(e) =>
                          setVolumes((v) =>
                            v.map((r, i) => (i === idx ? { ...r, target: e.target.value } : r)),
                          )
                        }
                        placeholder="/container/path"
                        className="col-span-4 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <select
                        value={row.mode}
                        onChange={(e) =>
                          setVolumes((v) =>
                            v.map((r, i) =>
                              i === idx ? { ...r, mode: e.target.value as "rw" | "ro" } : r,
                            ),
                          )
                        }
                        className="col-span-2 bg-[#201d1d] border border-hairline rounded px-1.5 py-1.5"
                      >
                        <option value="rw">RW</option>
                        <option value="ro">RO</option>
                      </select>
                      <button
                        type="button"
                        onClick={() => setVolumes((v) => v.filter((_, i) => i !== idx))}
                        className="col-span-1 flex justify-center text-muted hover:text-danger"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                  {volumes.length === 0 && (
                    <p className="text-muted text-[11px]">No volumes attached.</p>
                  )}
                </div>
              </div>

              {/* Environment Variables */}
              <div>
                <div className="flex items-center justify-between mb-2">
                  <label className="font-medium text-ink">Environment Variables</label>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={() => setShowEnvValues((v) => !v)}
                      className="p-1 rounded bg-[#363131] text-muted hover:text-ink"
                      title="Toggle mask values"
                    >
                      {showEnvValues ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
                    </button>
                    <button
                      type="button"
                      onClick={() => setShowBulkEnv((v) => !v)}
                      className="px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                    >
                      Paste .env
                    </button>
                    <button
                      type="button"
                      onClick={() => setEnv((e) => [...e, { key: "", value: "" }])}
                      className="flex items-center gap-1 px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                    >
                      <Plus className="w-3 h-3" /> Add Var
                    </button>
                  </div>
                </div>
                {showBulkEnv && (
                  <div className="mb-2 bg-[#1c1919] p-2 rounded border border-hairline space-y-1.5">
                    <textarea
                      rows={3}
                      value={bulkEnvText}
                      onChange={(e) => setBulkEnvText(e.target.value)}
                      placeholder={"FOO=bar\nDB_URL=postgres://..."}
                      className="w-full bg-card border border-hairline rounded p-2 font-mono text-[11px]"
                    />
                    <button
                      type="button"
                      onClick={() => {
                        const parsed = bulkEnvText
                          .split("\n")
                          .map((l) => l.trim())
                          .filter((l) => l && !l.startsWith("#") && l.includes("="))
                          .map((l) => {
                            const idx = l.indexOf("=");
                            return { key: l.slice(0, idx).trim(), value: l.slice(idx + 1) };
                          });
                        setEnv((prev) => [...prev, ...parsed]);
                        setBulkEnvText("");
                        setShowBulkEnv(false);
                      }}
                      className="px-2.5 py-1 rounded bg-ubuntu text-white"
                    >
                      Import {bulkEnvText.split("\n").filter((l) => l.includes("=")).length} var(s)
                    </button>
                  </div>
                )}
                <div className="space-y-1.5">
                  {env.map((row, idx) => (
                    <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                      <input
                        value={row.key}
                        onChange={(e) =>
                          setEnv((arr) =>
                            arr.map((r, i) => (i === idx ? { ...r, key: e.target.value } : r)),
                          )
                        }
                        placeholder="KEY"
                        className="col-span-5 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <input
                        type={showEnvValues ? "text" : "password"}
                        value={row.value}
                        onChange={(e) =>
                          setEnv((arr) =>
                            arr.map((r, i) => (i === idx ? { ...r, value: e.target.value } : r)),
                          )
                        }
                        placeholder="value"
                        className="col-span-6 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <button
                        type="button"
                        onClick={() => setEnv((arr) => arr.filter((_, i) => i !== idx))}
                        className="col-span-1 flex justify-center text-muted hover:text-danger"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>

              {/* Labels */}
              <div>
                <div className="flex items-center justify-between mb-1.5">
                  <label className="font-medium text-ink">Labels</label>
                  <button
                    type="button"
                    onClick={() => setLabels((l) => [...l, { key: "", value: "" }])}
                    className="flex items-center gap-1 px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                  >
                    <Plus className="w-3 h-3" /> Add Label
                  </button>
                </div>
                <div className="space-y-1.5">
                  {labels.map((row, idx) => (
                    <div key={idx} className="grid grid-cols-12 gap-2 items-center">
                      <input
                        value={row.key}
                        onChange={(e) =>
                          setLabels((arr) =>
                            arr.map((r, i) => (i === idx ? { ...r, key: e.target.value } : r)),
                          )
                        }
                        placeholder="traefik.enable"
                        className="col-span-5 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <input
                        value={row.value}
                        onChange={(e) =>
                          setLabels((arr) =>
                            arr.map((r, i) => (i === idx ? { ...r, value: e.target.value } : r)),
                          )
                        }
                        placeholder="true"
                        className="col-span-6 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                      />
                      <button
                        type="button"
                        onClick={() => setLabels((arr) => arr.filter((_, i) => i !== idx))}
                        className="col-span-1 flex justify-center text-muted hover:text-danger"
                      >
                        <Trash2 className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          )}

          {tab === "resources" && (
            <div className="space-y-4">
              <div>
                <label className="block font-medium text-ink mb-1.5">Memory Limit (MB)</label>
                <div className="flex flex-wrap gap-1.5 mb-2">
                  {[
                    ["", "Unlimited"],
                    ["256", "256 MB"],
                    ["512", "512 MB"],
                    ["1024", "1 GB"],
                    ["2048", "2 GB"],
                    ["4096", "4 GB"],
                  ].map(([val, lbl]) => (
                    <button
                      key={lbl}
                      type="button"
                      onClick={() => setMemoryMb(val)}
                      className={`px-2.5 py-1 rounded border text-[11px] ${
                        memoryMb === val
                          ? "bg-ubuntu/20 border-ubuntu text-ink"
                          : "border-hairline bg-[#221f1f] text-muted"
                      }`}
                    >
                      {lbl}
                    </button>
                  ))}
                </div>
                <input
                  type="number"
                  value={memoryMb}
                  onChange={(e) => setMemoryMb(e.target.value)}
                  placeholder="Custom MB"
                  className="w-40 bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                />
              </div>

              <div>
                <label className="block font-medium text-ink mb-1.5">CPU Limit (cores)</label>
                <div className="flex flex-wrap gap-1.5 mb-2">
                  {[
                    ["", "Unlimited"],
                    ["0.5", "0.5 CPU"],
                    ["1", "1 CPU"],
                    ["2", "2 CPU"],
                    ["4", "4 CPU"],
                  ].map(([val, lbl]) => (
                    <button
                      key={lbl}
                      type="button"
                      onClick={() => setCpuCores(val)}
                      className={`px-2.5 py-1 rounded border text-[11px] ${
                        cpuCores === val
                          ? "bg-ubuntu/20 border-ubuntu text-ink"
                          : "border-hairline bg-[#221f1f] text-muted"
                      }`}
                    >
                      {lbl}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-muted mb-1">Restart Policy</label>
                  <select
                    value={restartPolicy}
                    onChange={(e) => setRestartPolicy(e.target.value)}
                    className="w-full bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5"
                  >
                    <option value="unless-stopped">unless-stopped</option>
                    <option value="always">always</option>
                    <option value="on-failure">on-failure</option>
                    <option value="no">no</option>
                  </select>
                </div>
                <div>
                  <label className="block text-muted mb-1">PIDs Limit (optional)</label>
                  <input
                    type="number"
                    value={pidsLimit}
                    onChange={(e) => setPidsLimit(e.target.value)}
                    placeholder="256"
                    className="w-full bg-[#201d1d] border border-hairline rounded px-2.5 py-1.5 font-mono"
                  />
                </div>
              </div>

              <div className="border-t border-hairline pt-3 space-y-2">
                <p className="font-medium text-ink flex items-center gap-1.5">
                  <ShieldCheck className="w-4 h-4 text-ok" /> Security Hardening
                </p>
                <div className="flex flex-wrap gap-5 text-muted">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={readOnly}
                      onChange={(e) => setReadOnly(e.target.checked)}
                    />
                    Read-only root filesystem
                  </label>
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={dropAllCaps}
                      onChange={(e) => setDropAllCaps(e.target.checked)}
                    />
                    Drop ALL Linux capabilities
                  </label>
                </div>
                <div className="pt-1">
                  <p className="text-[11px] text-muted mb-1.5">Add capabilities:</p>
                  <div className="flex flex-wrap gap-1.5">
                    {CAP_PRESETS.map((cap) => {
                      const active = capAdd.includes(cap);
                      return (
                        <button
                          key={cap}
                          type="button"
                          onClick={() =>
                            setCapAdd((prev) =>
                              active ? prev.filter((c) => c !== cap) : [...prev, cap],
                            )
                          }
                          className={`px-2 py-0.5 rounded font-mono text-[10px] border ${
                            active
                              ? "bg-ok/15 border-ok/50 text-ok"
                              : "bg-[#221f1f] border-hairline text-muted"
                          }`}
                        >
                          {cap}
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            </div>
          )}

          {tab === "preview" && (
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-muted">Equivalent CLI command:</span>
                <button
                  type="button"
                  onClick={() => navigator.clipboard.writeText(previewCommand)}
                  className="flex items-center gap-1 px-2 py-1 rounded bg-[#363131] hover:bg-[#463f3f]"
                >
                  <Copy className="w-3 h-3" /> Copy
                </button>
              </div>
              <pre className="bg-[#181616] border border-hairline rounded-lg p-3 font-mono text-[11px] text-[#e8e3e0] overflow-x-auto whitespace-pre-wrap leading-relaxed">
                {previewCommand}
              </pre>
            </div>
          )}

          {error && (
            <div className="bg-danger/10 border border-danger/40 rounded-md px-3 py-2 text-[#f5b4ad]">
              {error}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="px-5 py-3 bg-chrome border-t border-hairline flex items-center justify-between">
          <span className="text-[11px] font-mono text-muted truncate max-w-xs">
            {name.trim() || suggestContainerName(image)} ← {image}
          </span>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-1.5 rounded-md bg-[#363131] hover:bg-[#453f3f] text-xs"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={busy || !image.trim()}
              className="px-4 py-1.5 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium disabled:opacity-50"
            >
              {busy
                ? "Deploying…"
                : startImmediately
                  ? "Deploy & Start"
                  : "Create Container"}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}
