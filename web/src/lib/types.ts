export interface UserInfo {
  id: string;
  username: string;
  role: "admin" | "operator" | "viewer";
  totp_enabled?: boolean;
  created_at: number;
}

export interface SessionInfo {
  id_prefix: string;
  user_id: string;
  user_agent: string | null;
  ip_addr: string | null;
  last_seen_at: number;
  expires_at: number;
  created_at: number;
  is_current: boolean;
}

export interface ApiTokenInfo {
  id: string;
  name: string;
  scope: "read" | "operate" | "admin";
  expires_at: number | null;
  last_used_at: number | null;
  created_at: number;
}

export interface AlertRule {
  id: string;
  host_id: string;
  name: string;
  kind: string;
  threshold: number;
  webhook_configured: boolean;
  enabled: boolean;
  last_fired_at: number | null;
  created_at: number;
}

export interface AlertEvent {
  id: number;
  rule_id: string | null;
  host_id: string;
  severity: string;
  title: string;
  detail: string | null;
  acknowledged: boolean;
  created_at: number;
}

export interface ComposeFileEntry {
  root: string;
  rel_path: string;
  abs_path: string;
  kind: "yaml" | "env";
  size_bytes: number;
}

export interface MetricRollupPoint {
  bucket_ts: number;
  cpu_avg: number;
  mem_used_bytes: number;
  mem_total_bytes: number;
  disk_used_bytes: number;
  disk_total_bytes: number;
  net_rx_bytes_per_sec: number;
  net_tx_bytes_per_sec: number;
  containers_running: number;
  containers_total: number;
}

export interface ProcessTable {
  titles: string[];
  processes: string[][];
}

export interface ContainerDiffItem {
  path: string;
  kind: string;
}

export interface SystemDfSummary {
  images_count: number;
  images_size_bytes: number;
  images_reclaimable_bytes: number;
  containers_count: number;
  containers_rw_bytes: number;
  volumes_count: number;
  volumes_size_bytes: number;
  build_cache_bytes: number;
}

export interface HostStatus {
  id: string;
  name: string;
  kind: "local" | "ssh" | "agent" | "tcp";
  endpoint: string;
  poll_interval_ms: number;
  connected: boolean;
  daemon_version: string | null;
  api_version: string | null;
  negotiated_api_version: string | null;
  api_mismatch: boolean;
  compose_version: string | null;
  transport_mode: string | null;
  host_metrics_available: boolean;
  last_error: string | null;
}

export interface PortMapping {
  ip: string | null;
  private_port: number;
  public_port: number | null;
  protocol: string;
}

export interface VolumeMount {
  source: string;
  destination: string;
  mode: string;
  rw: boolean;
}

export interface ContainerSummary {
  id: string;
  short_id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  created: number;
  ports: PortMapping[];
  mounts: VolumeMount[];
  labels: Record<string, string>;
  compose_project: string | null;
  compose_service: string | null;
  pinned: boolean;
  cpu_percent: number;
  mem_used_bytes: number;
  mem_limit_bytes: number;
  net_rx_bytes_per_sec: number;
  net_tx_bytes_per_sec: number;
  block_read_bytes_per_sec: number;
  block_write_bytes_per_sec: number;
  cpu_history: number[];
  net_history: number[];
}

export interface ImageSummary {
  id: string;
  short_id: string;
  repo_tags: string[];
  size_bytes: number;
  created: number;
  containers: number;
}

export interface VolumeSummary {
  name: string;
  driver: string;
  mountpoint: string;
  scope: string;
  created_at: string | null;
  labels: Record<string, string>;
}

export interface NetworkSummary {
  id: string;
  short_id: string;
  name: string;
  driver: string;
  scope: string;
  internal: boolean;
  attachable: boolean;
  subnet: string | null;
  container_count: number;
}

export interface ComposeStackSummary {
  project: string;
  working_dir: string | null;
  config_files: string[];
  service_count: number;
  running_count: number;
  stopped_count: number;
  containers: string[];
  editable: boolean;
}

export interface DiskSummary {
  device: string;
  mount_point: string;
  fs_type: string;
  used_bytes: number;
  total_bytes: number;
}

export interface HostMetrics {
  available: boolean;
  source: string;
  cpu_percent: number;
  mem_used_bytes: number;
  mem_total_bytes: number;
  disk_used_bytes: number;
  disk_total_bytes: number;
  disk_mount: string;
  net_rx_bytes_per_sec: number;
  net_tx_bytes_per_sec: number;
  disk_read_bytes_per_sec: number;
  disk_write_bytes_per_sec: number;
  disks: DiskSummary[];
}

export interface ContainerStatPoint {
  id: string;
  cpu_percent: number;
  mem_used_bytes: number;
  mem_limit_bytes: number;
  net_rx_bytes_per_sec: number;
  net_tx_bytes_per_sec: number;
  block_read_bytes_per_sec: number;
  block_write_bytes_per_sec: number;
}

export interface TelemetrySnapshot {
  host_id: string;
  timestamp_ms: number;
  host_metrics: HostMetrics;
  cpu_history: number[];
  mem_history: number[];
  net_rx_history: number[];
  net_tx_history: number[];
  containers_total: number;
  containers_running: number;
  containers_stopped: number;
  container_stats: ContainerStatPoint[];
}

export interface SystemInfo {
  daemon_running: boolean;
  daemon_version: string;
  api_version: string;
  negotiated_api_version: string | null;
  api_mismatch: boolean;
  compose_version: string | null;
  operating_system: string;
  architecture: string;
  kernel_version: string;
  docker_root_dir: string;
  ncpu: number;
  mem_total_bytes: number;
  containers_total: number;
  containers_running: number;
  containers_paused: number;
  containers_stopped: number;
  images_total: number;
  swarm_active: boolean;
  swarm_node_id: string | null;
  server_name: string;
}

export interface AuditLogEntry {
  id: number;
  user_id: string | null;
  host_id: string | null;
  action: string;
  target: string | null;
  outcome: string;
  detail: string | null;
  created_at: number;
}

export interface DaemonEvent {
  timestamp: number;
  event_type: string;
  action: string;
  actor_id: string | null;
  actor_name: string | null;
  attributes: Record<string, string>;
}

export type NavSection =
  | "dashboard"
  | "metrics"
  | "logs"
  | "containers"
  | "images"
  | "volumes"
  | "networks"
  | "compose"
  | "swarm"
  | "registries"
  | "events"
  | "alerts"
  | "daemon"
  | "limits"
  | "hosts"
  | "settings";
