use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    Admin,
    Operator,
    Viewer,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            UserRole::Admin => "admin",
            UserRole::Operator => "operator",
            UserRole::Viewer => "viewer",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "operator" => UserRole::Operator,
            "viewer" => UserRole::Viewer,
            _ => UserRole::Admin,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub role: UserRole,
    #[serde(default)]
    pub totp_enabled: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id_prefix: String,
    pub user_id: String,
    pub user_agent: Option<String>,
    pub ip_addr: Option<String>,
    pub last_seen_at: i64,
    pub expires_at: i64,
    pub created_at: i64,
    pub is_current: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiTokenInfo {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub expires_at: Option<i64>,
    pub last_used_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricRollupPoint {
    pub bucket_ts: i64,
    pub cpu_avg: f64,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub containers_running: usize,
    pub containers_total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertRule {
    pub id: String,
    pub host_id: String,
    pub name: String,
    pub kind: String, // host_cpu_gt | host_mem_gt | host_disk_gt | container_down | container_oom
    pub threshold: f64,
    pub webhook_configured: bool,
    pub enabled: bool,
    pub last_fired_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertEvent {
    pub id: i64,
    pub rule_id: Option<String>,
    pub host_id: String,
    pub severity: String,
    pub title: String,
    pub detail: Option<String>,
    pub acknowledged: bool,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessTable {
    pub titles: Vec<String>,
    pub processes: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerDiffItem {
    pub path: String,
    pub kind: String, // modified | added | deleted
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GranularPruneRequest {
    #[serde(default)]
    pub containers: bool,
    #[serde(default)]
    pub images: bool,
    #[serde(default)]
    pub images_unused_only: bool,
    #[serde(default)]
    pub volumes: bool,
    #[serde(default)]
    pub networks: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SystemDfSummary {
    pub images_count: usize,
    pub images_size_bytes: u64,
    pub images_reclaimable_bytes: u64,
    pub containers_count: usize,
    pub containers_rw_bytes: u64,
    pub volumes_count: usize,
    pub volumes_size_bytes: u64,
    pub build_cache_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposeFileEntry {
    pub root: String,
    pub rel_path: String,
    pub abs_path: String,
    pub kind: String, // yaml | env
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostKind {
    Local,
    Ssh,
    Agent,
    Tcp,
}

impl HostKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            HostKind::Local => "local",
            HostKind::Ssh => "ssh",
            HostKind::Agent => "agent",
            HostKind::Tcp => "tcp",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "ssh" => HostKind::Ssh,
            "agent" => HostKind::Agent,
            "tcp" => HostKind::Tcp,
            _ => HostKind::Local,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostRecord {
    pub id: String,
    pub name: String,
    pub kind: HostKind,
    pub endpoint: String,
    pub poll_interval_ms: u64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum SshAuthConfig {
    Agent,
    PrivateKey {
        private_key_pem: String,
        #[serde(default)]
        passphrase: Option<String>,
    },
    Password {
        password: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostAuthSecrets {
    pub ssh: Option<SshAuthConfig>,
    pub ssh_socket_path: Option<String>,
    pub agent_token: Option<String>,
    pub tls_ca_pem: Option<String>,
    pub tls_cert_pem: Option<String>,
    pub tls_key_pem: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostStatusView {
    pub id: String,
    pub name: String,
    pub kind: HostKind,
    pub endpoint: String,
    pub poll_interval_ms: u64,
    pub connected: bool,
    pub daemon_version: Option<String>,
    pub api_version: Option<String>,
    pub negotiated_api_version: Option<String>,
    pub api_mismatch: bool,
    pub compose_version: Option<String>,
    pub transport_mode: Option<String>,
    pub host_metrics_available: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortMapping {
    pub ip: Option<String>,
    pub private_port: u16,
    pub public_port: Option<u16>,
    pub protocol: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeMount {
    pub source: String,
    pub destination: String,
    pub mode: String,
    pub rw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerSummary {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub created: i64,
    pub ports: Vec<PortMapping>,
    pub mounts: Vec<VolumeMount>,
    pub labels: HashMap<String, String>,
    pub compose_project: Option<String>,
    pub compose_service: Option<String>,
    pub pinned: bool,
    pub cpu_percent: f64,
    pub mem_used_bytes: u64,
    pub mem_limit_bytes: u64,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub block_read_bytes_per_sec: f64,
    pub block_write_bytes_per_sec: f64,
    pub cpu_history: Vec<f64>,
    pub net_history: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageSearchResult {
    pub name: String,
    pub description: String,
    pub star_count: i64,
    pub is_official: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImagePullEvent {
    pub id: Option<String>,
    pub status: String,
    pub current: Option<i64>,
    pub total: Option<i64>,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateContainerRequest {
    pub name: String,
    pub image: String,
    #[serde(default)]
    pub ports: Vec<String>,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub volumes: Vec<String>,
    #[serde(default)]
    pub labels: HashMap<String, String>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default)]
    pub working_dir: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub memory_limit_mb: Option<u64>,
    #[serde(default)]
    pub cpu_limit_cores: Option<f64>,
    #[serde(default)]
    pub pids_limit: Option<i64>,
    #[serde(default)]
    pub read_only_rootfs: bool,
    #[serde(default)]
    pub cap_add: Vec<String>,
    #[serde(default)]
    pub cap_drop: Vec<String>,
    #[serde(default)]
    pub restart_policy: Option<String>,
    #[serde(default)]
    pub cmd: Vec<String>,
    #[serde(default)]
    pub auto_pull: bool,
    #[serde(default = "default_true")]
    pub start_immediately: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageSummary {
    pub id: String,
    pub short_id: String,
    pub repo_tags: Vec<String>,
    pub size_bytes: i64,
    pub created: i64,
    pub containers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeSummary {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub scope: String,
    pub created_at: Option<String>,
    pub labels: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkSummary {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub internal: bool,
    pub attachable: bool,
    pub subnet: Option<String>,
    pub container_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposeStackSummary {
    pub project: String,
    pub working_dir: Option<String>,
    pub config_files: Vec<String>,
    pub service_count: usize,
    pub running_count: usize,
    pub stopped_count: usize,
    pub containers: Vec<String>,
    pub editable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemInfo {
    pub daemon_running: bool,
    pub daemon_version: String,
    pub api_version: String,
    pub negotiated_api_version: Option<String>,
    pub api_mismatch: bool,
    pub compose_version: Option<String>,
    pub operating_system: String,
    pub architecture: String,
    pub kernel_version: String,
    pub docker_root_dir: String,
    pub ncpu: u64,
    pub mem_total_bytes: u64,
    pub containers_total: u64,
    pub containers_running: u64,
    pub containers_paused: u64,
    pub containers_stopped: u64,
    pub images_total: u64,
    pub swarm_active: bool,
    pub swarm_node_id: Option<String>,
    pub server_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskSummary {
    pub device: String,
    pub mount_point: String,
    pub fs_type: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostMetrics {
    pub available: bool,
    pub source: String,
    pub cpu_percent: f64,
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_total_bytes: u64,
    pub disk_mount: String,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub disk_read_bytes_per_sec: f64,
    pub disk_write_bytes_per_sec: f64,
    pub disks: Vec<DiskSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerStatPoint {
    pub id: String,
    pub cpu_percent: f64,
    pub mem_used_bytes: u64,
    pub mem_limit_bytes: u64,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub block_read_bytes_per_sec: f64,
    pub block_write_bytes_per_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub host_id: String,
    pub timestamp_ms: i64,
    pub host_metrics: HostMetrics,
    pub cpu_history: Vec<f64>,
    pub mem_history: Vec<f64>,
    pub net_rx_history: Vec<f64>,
    pub net_tx_history: Vec<f64>,
    pub containers_total: usize,
    pub containers_running: usize,
    pub containers_stopped: usize,
    pub container_stats: Vec<ContainerStatPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonEvent {
    pub timestamp: i64,
    pub event_type: String,
    pub action: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub attributes: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PruneResult {
    pub containers_deleted: usize,
    pub images_deleted: usize,
    pub volumes_deleted: usize,
    pub networks_deleted: usize,
    pub space_reclaimed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: i64,
    pub user_id: Option<String>,
    pub host_id: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub outcome: String,
    pub detail: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnownHostEntry {
    pub host_port: String,
    pub key_type: String,
    pub fingerprint_sha256: String,
    pub trusted_at: i64,
}
