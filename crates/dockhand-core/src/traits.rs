use crate::{
    ComposeStackSummary, ContainerDiffItem, ContainerStatPoint, ContainerSummary,
    CreateContainerRequest, DaemonEvent, GranularPruneRequest, ImagePullEvent, ImageSearchResult,
    ImageSummary, NetworkSummary, ProcessTable, PruneResult, Result, SystemDfSummary, SystemInfo,
    VolumeSummary,
};
use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::mpsc;

/// Bidirectional handle for an interactive container exec PTY session.
pub struct ExecHandle {
    pub exec_id: String,
    pub output_rx: mpsc::Receiver<Vec<u8>>,
    pub input_tx: mpsc::Sender<Vec<u8>>,
}

#[async_trait]
pub trait DockerBackend: Send + Sync {
    /// Human-readable description of the transport (e.g., "unix socket", "ssh direct-streamlocal").
    fn transport_mode(&self) -> String;

    /// Returns true if OS-level host metrics (CPU, RAM, disk) are natively available on this host.
    fn supports_host_metrics(&self) -> bool {
        false
    }

    async fn system_info(&self) -> Result<SystemInfo>;
    async fn list_containers(&self, all: bool) -> Result<Vec<ContainerSummary>>;
    async fn create_container(&self, req: CreateContainerRequest) -> Result<String>;
    async fn start_container(&self, id: &str) -> Result<()>;
    async fn stop_container(&self, id: &str) -> Result<()>;
    async fn restart_container(&self, id: &str) -> Result<()>;
    async fn pause_container(&self, id: &str) -> Result<()>;
    async fn unpause_container(&self, id: &str) -> Result<()>;
    async fn remove_container(&self, id: &str, force: bool) -> Result<()>;
    async fn inspect_container(&self, id: &str) -> Result<Value>;
    async fn container_top(&self, id: &str) -> Result<ProcessTable>;
    async fn container_diff(&self, id: &str) -> Result<Vec<ContainerDiffItem>>;

    /// Fetch one-shot telemetry stats for the specified running container IDs.
    async fn collect_container_stats(&self, container_ids: &[String]) -> Result<Vec<ContainerStatPoint>>;

    /// Fetch recent logs (tail lines) as formatted text lines.
    async fn container_logs(&self, id: &str, tail: usize, timestamps: bool) -> Result<String>;

    /// Stream container logs into a channel; drops/stops when receiver closes.
    async fn stream_container_logs(
        &self,
        id: &str,
        tail: usize,
        timestamps: bool,
    ) -> Result<mpsc::Receiver<crate::LogFrame>>;

    /// Spawn an interactive PTY exec session inside the container.
    async fn start_exec(&self, id: &str, shell: Option<String>) -> Result<ExecHandle>;
    async fn resize_exec(&self, exec_id: &str, cols: u16, rows: u16) -> Result<()>;

    async fn list_images(&self) -> Result<Vec<ImageSummary>>;
    async fn search_images(&self, term: &str, limit: i32) -> Result<Vec<ImageSearchResult>>;
    async fn pull_image(&self, image: &str) -> Result<String>;
    async fn pull_image_stream(
        &self,
        image: &str,
        platform: Option<String>,
    ) -> Result<mpsc::Receiver<ImagePullEvent>>;
    async fn remove_image(&self, id: &str, force: bool) -> Result<()>;

    async fn list_volumes(&self) -> Result<Vec<VolumeSummary>>;
    async fn create_volume(&self, name: &str) -> Result<VolumeSummary>;
    async fn remove_volume(&self, name: &str, force: bool) -> Result<()>;

    async fn list_networks(&self) -> Result<Vec<NetworkSummary>>;
    async fn create_network(&self, name: &str, driver: &str) -> Result<NetworkSummary>;
    async fn create_network_full(
        &self,
        name: &str,
        driver: &str,
        subnet: Option<String>,
        gateway: Option<String>,
        internal: bool,
        attachable: bool,
    ) -> Result<NetworkSummary>;
    async fn connect_container_network(&self, network_id: &str, container_id: &str) -> Result<()>;
    async fn disconnect_container_network(&self, network_id: &str, container_id: &str) -> Result<()>;
    async fn remove_network(&self, id: &str) -> Result<()>;

    async fn list_compose_stacks(&self) -> Result<Vec<ComposeStackSummary>>;
    async fn system_df(&self) -> Result<SystemDfSummary>;
    async fn system_prune(&self) -> Result<PruneResult>;
    async fn granular_prune(&self, req: GranularPruneRequest) -> Result<PruneResult>;

    async fn stream_events(&self) -> Result<mpsc::Receiver<DaemonEvent>>;
}
