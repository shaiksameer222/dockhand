import type {
  AlertEvent,
  AlertRule,
  ApiTokenInfo,
  AuditLogEntry,
  ComposeFileEntry,
  ComposeStackSummary,
  ContainerDiffItem,
  ContainerSummary,
  HostStatus,
  ImageSummary,
  MetricRollupPoint,
  NetworkSummary,
  ProcessTable,
  SessionInfo,
  SystemDfSummary,
  SystemInfo,
  UserInfo,
  VolumeSummary,
} from "./types";

export class ApiError extends Error {
  status: number;
  data: Record<string, unknown>;
  constructor(status: number, message: string, data: Record<string, unknown> = {}) {
    super(message);
    this.status = status;
    this.data = data;
  }
}

async function req<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: "same-origin",
    headers: {
      "Content-Type": "application/json",
      ...(init?.headers ?? {}),
    },
    ...init,
  });
  const text = await res.text();
  const data = text ? JSON.parse(text) : {};
  if (!res.ok) {
    throw new ApiError(res.status, data?.error ?? res.statusText, data);
  }
  return data as T;
}

const h = (hostId: string) => `host=${encodeURIComponent(hostId)}`;

export const api = {
  authStatus: () =>
    req<{
      needs_setup: boolean;
      bootstrap_required?: boolean;
      authenticated: boolean;
      user: UserInfo | null;
      version: string;
    }>("/api/v1/auth/status"),
  setup: (username: string, password: string, bootstrap_token?: string) =>
    req<{ user: UserInfo }>("/api/v1/auth/setup", {
      method: "POST",
      body: JSON.stringify({ username, password, bootstrap_token }),
    }),
  login: (username: string, password: string, totp_code?: string) =>
    req<{ user: UserInfo }>("/api/v1/auth/login", {
      method: "POST",
      body: JSON.stringify({ username, password, totp_code }),
    }),
  logout: () => req<{ ok: boolean }>("/api/v1/auth/logout", { method: "POST" }),

  // Users / RBAC / 2FA / Sessions / PATs
  listUsers: () => req<UserInfo[]>("/api/v1/users"),
  createUser: (username: string, password: string, role: string) =>
    req<UserInfo>("/api/v1/users", {
      method: "POST",
      body: JSON.stringify({ username, password, role }),
    }),
  updateUserRole: (id: string, role: string) =>
    req<{ ok: boolean }>(`/api/v1/users/${encodeURIComponent(id)}/role`, {
      method: "POST",
      body: JSON.stringify({ role }),
    }),
  deleteUser: (id: string) =>
    req<{ ok: boolean }>(`/api/v1/users/${encodeURIComponent(id)}`, { method: "DELETE" }),
  totpSetup: () =>
    req<{ secret: string; otpauth_uri: string; recovery_codes: string[] }>("/api/v1/auth/totp/setup", {
      method: "POST",
    }),
  totpEnable: (code: string) =>
    req<{ enabled: boolean }>("/api/v1/auth/totp/enable", {
      method: "POST",
      body: JSON.stringify({ code }),
    }),
  totpDisable: () => req<{ enabled: boolean }>("/api/v1/auth/totp/disable", { method: "POST" }),
  listSessions: () => req<SessionInfo[]>("/api/v1/sessions"),
  revokeSession: (prefix: string) =>
    req<{ ok: boolean }>(`/api/v1/sessions/${encodeURIComponent(prefix)}`, { method: "DELETE" }),
  revokeAllSessions: () =>
    req<{ revoked: number }>("/api/v1/sessions/revoke-all", { method: "POST" }),
  listTokens: () => req<ApiTokenInfo[]>("/api/v1/tokens"),
  createToken: (name: string, scope: string, ttl_days?: number) =>
    req<{ token: ApiTokenInfo; plaintext: string }>("/api/v1/tokens", {
      method: "POST",
      body: JSON.stringify({ name, scope, ttl_days }),
    }),
  revokeToken: (id: string) =>
    req<{ ok: boolean }>(`/api/v1/tokens/${encodeURIComponent(id)}`, { method: "DELETE" }),

  listHosts: () => req<HostStatus[]>("/api/v1/hosts"),
  addHost: (payload: Record<string, unknown>) =>
    req<{ host: HostStatus; connected: boolean; warning?: string }>("/api/v1/hosts", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  testHostKey: (endpoint: string, trust = false) =>
    req<{
      host_port: string;
      key_type: string;
      fingerprint_sha256: string;
      trusted: boolean;
      previous_fingerprint: string | null;
    }>("/api/v1/hosts/test", {
      method: "POST",
      body: JSON.stringify({ endpoint, trust }),
    }),
  connectHost: (id: string, trust_host_key = false) =>
    req<{ connected: boolean }>(`/api/v1/hosts/${encodeURIComponent(id)}/connect`, {
      method: "POST",
      body: JSON.stringify({ trust_host_key }),
    }),
  deleteHost: (id: string) =>
    req<{ ok: boolean }>(`/api/v1/hosts/${encodeURIComponent(id)}`, { method: "DELETE" }),

  systemInfo: (host: string) => req<SystemInfo>(`/api/v1/system/info?${h(host)}`),
  systemPrune: (host: string) =>
    req<Record<string, number>>(`/api/v1/system/prune?${h(host)}`, { method: "POST" }),
  listAudit: () => req<AuditLogEntry[]>("/api/v1/audit"),

  listContainers: (host: string) => req<ContainerSummary[]>(`/api/v1/containers?${h(host)}`),
  createContainer: (host: string, payload: Record<string, unknown>) =>
    req<{ id: string }>(`/api/v1/containers?${h(host)}`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  containerAction: (
    host: string,
    id: string,
    action: "start" | "stop" | "restart" | "pause" | "unpause",
  ) =>
    req<{ ok: boolean }>(`/api/v1/containers/${encodeURIComponent(id)}/${action}?${h(host)}`, {
      method: "POST",
    }),
  removeContainer: (host: string, id: string, force = true) =>
    req<{ ok: boolean }>(`/api/v1/containers/${encodeURIComponent(id)}?${h(host)}&force=${force}`, {
      method: "DELETE",
    }),
  togglePin: (host: string, id: string) =>
    req<{ pinned: boolean }>(`/api/v1/containers/${encodeURIComponent(id)}/pin?${h(host)}`, {
      method: "POST",
    }),
  inspectContainer: (host: string, id: string, reveal = false) =>
    req<Record<string, unknown>>(
      `/api/v1/containers/${encodeURIComponent(id)}/inspect?${h(host)}&reveal=${reveal}`,
    ),
  containerTop: (host: string, id: string) =>
    req<ProcessTable>(`/api/v1/containers/${encodeURIComponent(id)}/top?${h(host)}`),
  containerDiff: (host: string, id: string) =>
    req<ContainerDiffItem[]>(`/api/v1/containers/${encodeURIComponent(id)}/diff?${h(host)}`),
  bulkContainerAction: (host: string, ids: string[], action: string) =>
    req<{ ok: number; errors: string[] }>(`/api/v1/containers/bulk?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ ids, action }),
    }),
  systemDf: (host: string) => req<SystemDfSummary>(`/api/v1/system/df?${h(host)}`),
  granularPrune: (host: string, payload: Record<string, boolean>) =>
    req<Record<string, number>>(`/api/v1/system/prune/granular?${h(host)}`, {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  listComposeRoots: (host: string) => req<string[]>(`/api/v1/compose/roots?${h(host)}`),
  addComposeRoot: (host: string, path: string) =>
    req<{ path: string }>(`/api/v1/compose/roots?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ path }),
    }),
  deleteComposeRoot: (host: string, path: string) =>
    req<{ ok: boolean }>(`/api/v1/compose/roots?${h(host)}`, {
      method: "DELETE",
      body: JSON.stringify({ path }),
    }),
  listComposeFiles: (host: string) => req<ComposeFileEntry[]>(`/api/v1/compose/files?${h(host)}`),
  readComposeFile: (host: string, path: string, reveal = false) =>
    req<{ content: string; masked: boolean }>(
      `/api/v1/compose/file?${h(host)}&path=${encodeURIComponent(path)}&reveal=${reveal}`,
    ),
  writeComposeFile: (host: string, path: string, content: string) =>
    req<{ ok: boolean }>(`/api/v1/compose/file?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ path, content }),
    }),
  runComposeAction: (host: string, path: string, action: string) =>
    req<{ output: string }>(`/api/v1/compose/action?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ path, action }),
    }),
  metricsHistory: (host: string, windowSecs = 3600) =>
    req<MetricRollupPoint[]>(`/api/v1/metrics/history?${h(host)}&window_secs=${windowSecs}`),
  listAlertRules: () => req<AlertRule[]>("/api/v1/alerts/rules"),
  createAlertRule: (payload: Record<string, unknown>) =>
    req<AlertRule>("/api/v1/alerts/rules", { method: "POST", body: JSON.stringify(payload) }),
  toggleAlertRule: (id: string, enabled: boolean) =>
    req<{ ok: boolean }>(`/api/v1/alerts/rules/${encodeURIComponent(id)}/toggle`, {
      method: "POST",
      body: JSON.stringify({ enabled }),
    }),
  deleteAlertRule: (id: string) =>
    req<{ ok: boolean }>(`/api/v1/alerts/rules/${encodeURIComponent(id)}`, { method: "DELETE" }),
  listAlertHistory: () => req<AlertEvent[]>("/api/v1/alerts/history"),
  ackAlert: (id: number) =>
    req<{ ok: boolean }>(`/api/v1/alerts/history/${id}/ack`, { method: "POST" }),
  containerLogs: (host: string, id: string, tail = 120) =>
    req<{ logs: string }>(
      `/api/v1/containers/${encodeURIComponent(id)}/logs?${h(host)}&tail=${tail}&timestamps=true`,
    ),

  listImages: (host: string) => req<ImageSummary[]>(`/api/v1/images?${h(host)}`),
  pullImage: (host: string, image: string) =>
    req<{ status: string }>(`/api/v1/images/pull?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ image }),
    }),
  removeImage: (host: string, id: string, force = false) =>
    req<{ ok: boolean }>(`/api/v1/images/${encodeURIComponent(id)}?${h(host)}&force=${force}`, {
      method: "DELETE",
    }),

  listVolumes: (host: string) => req<VolumeSummary[]>(`/api/v1/volumes?${h(host)}`),
  createVolume: (host: string, name: string) =>
    req<VolumeSummary>(`/api/v1/volumes?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ name }),
    }),
  removeVolume: (host: string, name: string) =>
    req<{ ok: boolean }>(`/api/v1/volumes/${encodeURIComponent(name)}?${h(host)}`, {
      method: "DELETE",
    }),

  listNetworks: (host: string) => req<NetworkSummary[]>(`/api/v1/networks?${h(host)}`),
  createNetwork: (host: string, name: string, driver = "bridge") =>
    req<NetworkSummary>(`/api/v1/networks?${h(host)}`, {
      method: "POST",
      body: JSON.stringify({ name, driver }),
    }),
  removeNetwork: (host: string, id: string) =>
    req<{ ok: boolean }>(`/api/v1/networks/${encodeURIComponent(id)}?${h(host)}`, {
      method: "DELETE",
    }),

  listCompose: (host: string) => req<ComposeStackSummary[]>(`/api/v1/compose?${h(host)}`),
};
