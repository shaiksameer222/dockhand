use crate::stats::{compute_cpu_percent, compute_rates, PrevNetBlock};
use async_trait::async_trait;
use bollard::exec::{CreateExecOptions, ResizeExecOptions, StartExecOptions, StartExecResults};
use bollard::query_parameters::{
    CreateContainerOptions, CreateImageOptions, EventsOptions, InspectContainerOptions,
    ListContainersOptions, ListImagesOptions, ListNetworksOptions, ListVolumesOptions,
    LogsOptions, RemoveContainerOptions, RemoveImageOptions, RemoveVolumeOptions,
    RestartContainerOptions, StartContainerOptions, StatsOptions, StopContainerOptions,
};
use bollard::models::{
    ContainerCreateBody, EndpointSettings, HostConfig, Ipam, IpamConfig, NetworkConnectRequest,
    NetworkCreateRequest, NetworkDisconnectRequest, NetworkingConfig, PortBinding, RestartPolicy,
    RestartPolicyNameEnum, VolumeCreateRequest,
};
use bollard::{Docker, API_DEFAULT_VERSION};
use dockhand_core::{
    validate_container_id, validate_image_ref, validate_resource_name, ComposeStackSummary,
    ContainerDiffItem, ContainerStatPoint, ContainerSummary, CreateContainerRequest, DaemonEvent,
    DockerBackend, DockhandError, ExecHandle, GranularPruneRequest, ImagePullEvent,
    ImageSearchResult, ImageSummary, LogFrame, LogStream, NetworkSummary, PortMapping,
    ProcessTable, PruneResult, Result, SystemDfSummary, SystemInfo, VolumeMount, VolumeSummary,
};
use futures_util::{StreamExt, TryStreamExt};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, Semaphore};

/// Docker Engine adapter backed by `bollard` with mandatory `.negotiate_version()`.
pub struct BollardBackend {
    client: Docker,
    transport_mode: String,
    host_metrics_native: bool,
    negotiated_api: Option<String>,
    max_stats_concurrency: usize,
    prev_counters: Arc<Mutex<HashMap<String, PrevNetBlock>>>,
}

impl BollardBackend {
    /// Connects to a local Docker socket (or `DOCKER_HOST`) and negotiates API version.
    pub async fn connect_local(socket_override: Option<&str>) -> Result<Self> {
        let client = match socket_override {
            Some(ep) if ep.starts_with("unix://") => {
                let path = ep.trim_start_matches("unix://");
                Docker::connect_with_unix(path, 120, API_DEFAULT_VERSION)
                    .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?
            }
            Some(ep) if ep.starts_with('/') => {
                Docker::connect_with_unix(ep, 120, API_DEFAULT_VERSION)
                    .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?
            }
            Some(ep) if ep.starts_with("tcp://") || ep.starts_with("http://") => {
                Docker::connect_with_http(ep, 120, API_DEFAULT_VERSION)
                    .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?
            }
            _ => Docker::connect_with_local_defaults()
                .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?,
        };

        Self::finalize(
            client,
            socket_override
                .unwrap_or("local unix socket")
                .to_string(),
            true,
            8,
        )
        .await
    }

    /// Connects to a bridged local Unix socket (used by `dockhand-ssh` `direct-streamlocal`).
    pub async fn connect_unix_tunnel(
        local_socket_path: &str,
        transport_label: String,
        max_stats_concurrency: usize,
    ) -> Result<Self> {
        let client = Docker::connect_with_unix(local_socket_path, 120, API_DEFAULT_VERSION)
            .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?;
        Self::finalize(client, transport_label, false, max_stats_concurrency.max(1)).await
    }

    /// Connects to a remote TCP/HTTP Docker endpoint (optionally without TLS).
    pub async fn connect_http(endpoint: &str) -> Result<Self> {
        let client = Docker::connect_with_http(endpoint, 120, API_DEFAULT_VERSION)
            .map_err(|e| DockhandError::DockerUnavailable(e.to_string()))?;
        Self::finalize(client, format!("http ({endpoint})"), false, 6).await
    }

    async fn finalize(
        client: Docker,
        transport_mode: String,
        host_metrics_native: bool,
        max_stats_concurrency: usize,
    ) -> Result<Self> {
        // Rebind returned client immediately so subsequent clones carry the negotiated API version.
        let negotiated = client
            .negotiate_version()
            .await
            .map_err(|e| DockhandError::DockerUnavailable(format!("version negotiation failed: {e}")))?;
        let ver = negotiated.client_version();
        let negotiated_api = Some(format!("{}.{}", ver.major_version, ver.minor_version));

        Ok(Self {
            client: negotiated,
            transport_mode,
            host_metrics_native,
            negotiated_api,
            max_stats_concurrency,
            prev_counters: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn negotiated_api_version(&self) -> Option<&str> {
        self.negotiated_api.as_deref()
    }
}

fn map_bollard(err: bollard::errors::Error) -> DockhandError {
    let msg = err.to_string();
    let lower = msg.to_lowercase();
    if lower.contains("permission denied") || lower.contains("os error 13") {
        return DockhandError::DockerUnavailable(format!(
            "{msg} — Tip: run `sudo dockhand install --service` (no usermod needed) or `sudo usermod -aG docker $USER && newgrp docker` (check with `dockhand doctor`)."
        ));
    }
    DockhandError::DockerUnavailable(msg)
}

#[async_trait]
impl DockerBackend for BollardBackend {
    fn transport_mode(&self) -> String {
        self.transport_mode.clone()
    }

    fn supports_host_metrics(&self) -> bool {
        self.host_metrics_native
    }

    async fn system_info(&self) -> Result<SystemInfo> {
        let ver = self.client.version().await.map_err(map_bollard)?;
        let info = self.client.info().await.map_err(map_bollard)?;
        let api_version = ver.api_version.clone().unwrap_or_default();
        let api_mismatch = match (&self.negotiated_api, api_version.is_empty()) {
            (Some(neg), false) => neg != &api_version,
            _ => false,
        };
        let compose_version = ver
            .components
            .as_ref()
            .and_then(|comps| {
                comps
                    .iter()
                    .find(|c| c.name.to_lowercase().contains("compose"))
                    .map(|c| c.version.clone())
            })
            .or_else(|| {
                if self.host_metrics_native {
                    detect_local_compose_version()
                } else {
                    None
                }
            });

        let swarm_active = info
            .swarm
            .as_ref()
            .and_then(|s| s.local_node_state)
            .map(|st| format!("{st:?}").to_lowercase().contains("active"))
            .unwrap_or(false);
        let swarm_node_id = info.swarm.as_ref().and_then(|s| s.node_id.clone());

        Ok(SystemInfo {
            daemon_running: true,
            daemon_version: ver.version.unwrap_or_else(|| "unknown".into()),
            api_version,
            negotiated_api_version: self.negotiated_api.clone(),
            api_mismatch,
            compose_version,
            operating_system: info.operating_system.unwrap_or_default(),
            architecture: info.architecture.unwrap_or_default(),
            kernel_version: info.kernel_version.unwrap_or_default(),
            docker_root_dir: info.docker_root_dir.unwrap_or_else(|| "/var/lib/docker".into()),
            ncpu: info.ncpu.unwrap_or(0).max(0) as u64,
            mem_total_bytes: info.mem_total.unwrap_or(0).max(0) as u64,
            containers_total: info.containers.unwrap_or(0).max(0) as u64,
            containers_running: info.containers_running.unwrap_or(0).max(0) as u64,
            containers_paused: info.containers_paused.unwrap_or(0).max(0) as u64,
            containers_stopped: info.containers_stopped.unwrap_or(0).max(0) as u64,
            images_total: info.images.unwrap_or(0).max(0) as u64,
            swarm_active,
            swarm_node_id,
            server_name: info.name.unwrap_or_else(|| "docker".into()),
        })
    }

    async fn list_containers(&self, all: bool) -> Result<Vec<ContainerSummary>> {
        let raw = self
            .client
            .list_containers(Some(ListContainersOptions {
                all,
                ..Default::default()
            }))
            .await
            .map_err(map_bollard)?;

        let mut out = Vec::with_capacity(raw.len());
        for c in raw {
            let id = c.id.unwrap_or_default();
            let short_id = id.chars().take(12).collect::<String>();
            let name = c
                .names
                .as_ref()
                .and_then(|n| n.first())
                .map(|s| s.trim_start_matches('/').to_string())
                .unwrap_or_else(|| short_id.clone());
            let labels = c.labels.unwrap_or_default();
            let compose_project = labels.get("com.docker.compose.project").cloned();
            let compose_service = labels.get("com.docker.compose.service").cloned();
            let ports = c
                .ports
                .unwrap_or_default()
                .into_iter()
                .map(|p| PortMapping {
                    ip: p.ip,
                    private_port: p.private_port,
                    public_port: p.public_port,
                    protocol: p
                        .typ
                        .map(|t| format!("{t:?}").to_lowercase())
                        .unwrap_or_else(|| "tcp".into()),
                })
                .collect();
            let mounts = c
                .mounts
                .unwrap_or_default()
                .into_iter()
                .map(|m| VolumeMount {
                    source: m.source.unwrap_or_else(|| m.name.unwrap_or_default()),
                    destination: m.destination.unwrap_or_default(),
                    mode: m.mode.unwrap_or_default(),
                    rw: m.rw.unwrap_or(true),
                })
                .collect();
            let state = c
                .state
                .map(|s| format!("{s:?}").to_lowercase())
                .unwrap_or_else(|| "unknown".into());

            out.push(ContainerSummary {
                id,
                short_id,
                name,
                image: c.image.unwrap_or_default(),
                state,
                status: c.status.unwrap_or_default(),
                created: c.created.unwrap_or(0),
                ports,
                mounts,
                labels,
                compose_project,
                compose_service,
                pinned: false,
                cpu_percent: 0.0,
                mem_used_bytes: 0,
                mem_limit_bytes: 0,
                net_rx_bytes_per_sec: 0.0,
                net_tx_bytes_per_sec: 0.0,
                block_read_bytes_per_sec: 0.0,
                block_write_bytes_per_sec: 0.0,
                cpu_history: Vec::new(),
                net_history: Vec::new(),
            });
        }
        Ok(out)
    }

    async fn create_container(&self, req: CreateContainerRequest) -> Result<String> {
        validate_resource_name(&req.name)?;
        validate_image_ref(&req.image)?;

        if req.auto_pull {
            let _ = self.pull_image(&req.image).await;
        }

        let mut port_bindings: HashMap<String, Option<Vec<PortBinding>>> = HashMap::new();
        for mapping in &req.ports {
            if let Some((host_p, cont_p)) = mapping.split_once(':') {
                let key = if cont_p.contains('/') {
                    cont_p.to_string()
                } else {
                    format!("{cont_p}/tcp")
                };
                port_bindings.insert(
                    key,
                    Some(vec![PortBinding {
                        host_ip: Some("0.0.0.0".into()),
                        host_port: Some(host_p.to_string()),
                    }]),
                );
            }
        }

        let restart_policy = req.restart_policy.as_deref().map(|p| RestartPolicy {
            name: Some(match p {
                "always" => RestartPolicyNameEnum::ALWAYS,
                "unless-stopped" => RestartPolicyNameEnum::UNLESS_STOPPED,
                "on-failure" => RestartPolicyNameEnum::ON_FAILURE,
                _ => RestartPolicyNameEnum::NO,
            }),
            maximum_retry_count: None,
        });

        let networking_config = req.network.as_deref().filter(|n| !n.trim().is_empty()).map(|net| {
            let mut endpoints = HashMap::new();
            endpoints.insert(net.to_string(), EndpointSettings::default());
            NetworkingConfig {
                endpoints_config: Some(endpoints),
            }
        });

        let body = ContainerCreateBody {
            image: Some(req.image),
            env: if req.env.is_empty() {
                None
            } else {
                Some(req.env)
            },
            cmd: if req.cmd.is_empty() {
                None
            } else {
                Some(req.cmd)
            },
            labels: if req.labels.is_empty() {
                None
            } else {
                Some(req.labels)
            },
            working_dir: req.working_dir.filter(|s| !s.trim().is_empty()),
            user: req.user.filter(|s| !s.trim().is_empty()),
            networking_config,
            host_config: Some(HostConfig {
                port_bindings: if port_bindings.is_empty() {
                    None
                } else {
                    Some(port_bindings)
                },
                binds: if req.volumes.is_empty() {
                    None
                } else {
                    Some(req.volumes)
                },
                memory: req.memory_limit_mb.map(|mb| (mb * 1024 * 1024) as i64),
                nano_cpus: req
                    .cpu_limit_cores
                    .filter(|c| *c > 0.0)
                    .map(|c| (c * 1_000_000_000.0) as i64),
                pids_limit: req.pids_limit,
                readonly_rootfs: if req.read_only_rootfs {
                    Some(true)
                } else {
                    None
                },
                cap_add: if req.cap_add.is_empty() {
                    None
                } else {
                    Some(req.cap_add)
                },
                cap_drop: if req.cap_drop.is_empty() {
                    None
                } else {
                    Some(req.cap_drop)
                },
                restart_policy,
                ..Default::default()
            }),
            ..Default::default()
        };

        let created = self
            .client
            .create_container(
                Some(CreateContainerOptions {
                    name: Some(req.name),
                    ..Default::default()
                }),
                body,
            )
            .await
            .map_err(map_bollard)?;
        if req.start_immediately {
            self.client
                .start_container(&created.id, None::<StartContainerOptions>)
                .await
                .map_err(map_bollard)?;
        }
        Ok(created.id)
    }

    async fn start_container(&self, id: &str) -> Result<()> {
        validate_container_id(id)?;
        self.client
            .start_container(id, None::<StartContainerOptions>)
            .await
            .map(|_| ())
            .map_err(map_bollard)
    }

    async fn stop_container(&self, id: &str) -> Result<()> {
        validate_container_id(id)?;
        self.client
            .stop_container(id, Some(StopContainerOptions { t: Some(10), ..Default::default() }))
            .await
            .map(|_| ())
            .map_err(map_bollard)
    }

    async fn restart_container(&self, id: &str) -> Result<()> {
        validate_container_id(id)?;
        self.client
            .restart_container(id, Some(RestartContainerOptions { t: Some(10), ..Default::default() }))
            .await
            .map_err(map_bollard)
    }

    async fn pause_container(&self, id: &str) -> Result<()> {
        validate_container_id(id)?;
        self.client.pause_container(id).await.map_err(map_bollard)
    }

    async fn unpause_container(&self, id: &str) -> Result<()> {
        validate_container_id(id)?;
        self.client.unpause_container(id).await.map_err(map_bollard)
    }

    async fn remove_container(&self, id: &str, force: bool) -> Result<()> {
        validate_container_id(id)?;
        self.client
            .remove_container(
                id,
                Some(RemoveContainerOptions {
                    force,
                    ..Default::default()
                }),
            )
            .await
            .map_err(map_bollard)
    }

    async fn inspect_container(&self, id: &str) -> Result<Value> {
        validate_container_id(id)?;
        let info = self
            .client
            .inspect_container(id, None::<InspectContainerOptions>)
            .await
            .map_err(map_bollard)?;
        serde_json::to_value(info).map_err(|e| DockhandError::Internal(e.to_string()))
    }

    async fn container_top(&self, id: &str) -> Result<ProcessTable> {
        validate_container_id(id)?;
        let top = self
            .client
            .top_processes(id, None::<bollard::query_parameters::TopOptions>)
            .await
            .map_err(map_bollard)?;
        Ok(ProcessTable {
            titles: top.titles.unwrap_or_default(),
            processes: top.processes.unwrap_or_default(),
        })
    }

    async fn container_diff(&self, id: &str) -> Result<Vec<ContainerDiffItem>> {
        validate_container_id(id)?;
        let items = self
            .client
            .container_changes(id)
            .await
            .map_err(map_bollard)?
            .unwrap_or_default();
        Ok(items
            .into_iter()
            .map(|d| {
                let kind = format!("{:?}", d.kind).to_lowercase();
                ContainerDiffItem {
                    path: d.path,
                    kind,
                }
            })
            .collect())
    }

    async fn collect_container_stats(
        &self,
        container_ids: &[String],
    ) -> Result<Vec<ContainerStatPoint>> {
        let sem = Arc::new(Semaphore::new(self.max_stats_concurrency));
        let mut handles = Vec::with_capacity(container_ids.len());
        for cid in container_ids {
            let client = self.client.clone();
            let cid = cid.clone();
            let sem = sem.clone();
            let prev_counters = self.prev_counters.clone();
            handles.push(tokio::spawn(async move {
                let _permit = sem.acquire().await.ok()?;
                let mut stream = client.stats(
                    &cid,
                    Some(StatsOptions {
                        stream: false,
                        one_shot: true,
                    }),
                );
                let stats = stream.next().await?.ok()?;

                let cpu_stats = stats.cpu_stats.as_ref();
                let precpu_stats = stats.precpu_stats.as_ref();
                let total_usage = cpu_stats
                    .and_then(|c| c.cpu_usage.as_ref())
                    .and_then(|u| u.total_usage)
                    .unwrap_or(0);
                let pre_total = precpu_stats
                    .and_then(|c| c.cpu_usage.as_ref())
                    .and_then(|u| u.total_usage)
                    .unwrap_or(0);
                let sys_usage = cpu_stats.and_then(|c| c.system_cpu_usage).unwrap_or(0);
                let pre_sys = precpu_stats.and_then(|c| c.system_cpu_usage).unwrap_or(0);
                let online_cpus = cpu_stats.and_then(|c| c.online_cpus).unwrap_or(1);

                let cpu_percent = compute_cpu_percent(
                    total_usage,
                    pre_total,
                    sys_usage,
                    pre_sys,
                    online_cpus.into(),
                );

                let mem_used_bytes = stats
                    .memory_stats
                    .as_ref()
                    .and_then(|m| m.usage)
                    .unwrap_or(0);
                let mem_limit_bytes = stats
                    .memory_stats
                    .as_ref()
                    .and_then(|m| m.limit)
                    .unwrap_or(0);

                let (mut net_rx, mut net_tx) = (0u64, 0u64);
                if let Some(nets) = &stats.networks {
                    for v in nets.values() {
                        net_rx = net_rx.saturating_add(v.rx_bytes.unwrap_or(0));
                        net_tx = net_tx.saturating_add(v.tx_bytes.unwrap_or(0));
                    }
                }

                let (mut blk_r, mut blk_w) = (0u64, 0u64);
                if let Some(entries) = stats
                    .blkio_stats
                    .as_ref()
                    .and_then(|b| b.io_service_bytes_recursive.as_ref())
                {
                    for e in entries {
                        match e.op.as_deref() {
                            Some("read") | Some("Read") => {
                                blk_r = blk_r.saturating_add(e.value.unwrap_or(0));
                            }
                            Some("write") | Some("Write") => {
                                blk_w = blk_w.saturating_add(e.value.unwrap_or(0));
                            }
                            _ => {}
                        }
                    }
                }

                let (net_rx_s, net_tx_s, blk_r_s, blk_w_s) = {
                    let mut guard = prev_counters.lock().ok()?;
                    compute_rates(&mut guard, &cid, net_rx, net_tx, blk_r, blk_w, Instant::now())
                };

                Some(ContainerStatPoint {
                    id: cid,
                    cpu_percent,
                    mem_used_bytes,
                    mem_limit_bytes,
                    net_rx_bytes_per_sec: net_rx_s,
                    net_tx_bytes_per_sec: net_tx_s,
                    block_read_bytes_per_sec: blk_r_s,
                    block_write_bytes_per_sec: blk_w_s,
                })
            }));
        }

        let mut results = Vec::new();
        for h in handles {
            if let Ok(Some(pt)) = h.await {
                results.push(pt);
            }
        }
        Ok(results)
    }

    async fn container_logs(&self, id: &str, tail: usize, timestamps: bool) -> Result<String> {
        validate_container_id(id)?;
        let mut stream = self.client.logs(
            id,
            Some(LogsOptions {
                stdout: true,
                stderr: true,
                timestamps,
                tail: tail.min(2000).to_string(),
                ..Default::default()
            }),
        );
        let mut out = String::new();
        while let Some(item) = stream.next().await {
            if let Ok(log) = item {
                out.push_str(&log.to_string());
            }
        }
        Ok(out)
    }

    async fn stream_container_logs(
        &self,
        id: &str,
        tail: usize,
        timestamps: bool,
    ) -> Result<mpsc::Receiver<LogFrame>> {
        validate_container_id(id)?;
        let client = self.client.clone();
        let id = id.to_string();
        let (tx, rx) = mpsc::channel(256);

        tokio::spawn(async move {
            let mut stream = client.logs(
                &id,
                Some(LogsOptions {
                    stdout: true,
                    stderr: true,
                    follow: true,
                    timestamps,
                    tail: tail.min(1000).to_string(),
                    ..Default::default()
                }),
            );
            while let Some(item) = stream.next().await {
                let frame = match item {
                    Ok(bollard::container::LogOutput::StdOut { message }) => LogFrame {
                        stream: LogStream::Stdout,
                        text: String::from_utf8_lossy(&message).into_owned(),
                    },
                    Ok(bollard::container::LogOutput::StdErr { message }) => LogFrame {
                        stream: LogStream::Stderr,
                        text: String::from_utf8_lossy(&message).into_owned(),
                    },
                    Ok(bollard::container::LogOutput::Console { message }) => LogFrame {
                        stream: LogStream::Raw,
                        text: String::from_utf8_lossy(&message).into_owned(),
                    },
                    Ok(bollard::container::LogOutput::StdIn { message }) => LogFrame {
                        stream: LogStream::Stdin,
                        text: String::from_utf8_lossy(&message).into_owned(),
                    },
                    Err(_) => break,
                };
                if tx.send(frame).await.is_err() {
                    break;
                }
            }
        });

        Ok(rx)
    }

    async fn start_exec(&self, id: &str, shell: Option<String>) -> Result<ExecHandle> {
        validate_container_id(id)?;
        let cmd = match shell.as_deref() {
            Some(s) if !s.trim().is_empty() => vec![s.to_string()],
            _ => vec![
                "/bin/sh".into(),
                "-c".into(),
                "if command -v bash >/dev/null 2>&1; then exec bash; else exec sh; fi".into(),
            ],
        };

        let created = self
            .client
            .create_exec(
                id,
                CreateExecOptions {
                    attach_stdin: Some(true),
                    attach_stdout: Some(true),
                    attach_stderr: Some(true),
                    tty: Some(true),
                    cmd: Some(cmd),
                    ..Default::default()
                },
            )
            .await
            .map_err(map_bollard)?;

        let started = self
            .client
            .start_exec(
                &created.id,
                Some(StartExecOptions {
                    tty: true,
                    ..Default::default()
                }),
            )
            .await
            .map_err(map_bollard)?;

        let StartExecResults::Attached {
            mut output,
            mut input,
        } = started
        else {
            return Err(DockhandError::DockerUnavailable("exec did not attach".into()));
        };

        let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>(128);
        let (in_tx, mut in_rx) = mpsc::channel::<Vec<u8>>(128);

        tokio::spawn(async move {
            while let Some(item) = output.next().await {
                match item {
                    Ok(chunk) => {
                        if out_tx.send(chunk.into_bytes().to_vec()).await.is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        tokio::spawn(async move {
            while let Some(bytes) = in_rx.recv().await {
                if input.write_all(&bytes).await.is_err() {
                    break;
                }
                let _ = input.flush().await;
            }
        });

        Ok(ExecHandle {
            exec_id: created.id,
            output_rx: out_rx,
            input_tx: in_tx,
        })
    }

    async fn resize_exec(&self, exec_id: &str, cols: u16, rows: u16) -> Result<()> {
        self.client
            .resize_exec(
                exec_id,
                ResizeExecOptions {
                    height: rows.max(1),
                    width: cols.max(1),
                },
            )
            .await
            .map_err(map_bollard)
    }

    async fn list_images(&self) -> Result<Vec<ImageSummary>> {
        let raw = self
            .client
            .list_images(Some(ListImagesOptions {
                all: false,
                ..Default::default()
            }))
            .await
            .map_err(map_bollard)?;
        Ok(raw
            .into_iter()
            .map(|img| {
                let short_id = img
                    .id
                    .trim_start_matches("sha256:")
                    .chars()
                    .take(12)
                    .collect();
                ImageSummary {
                    id: img.id,
                    short_id,
                    repo_tags: img.repo_tags,
                    size_bytes: img.size,
                    created: img.created,
                    containers: img.containers,
                }
            })
            .collect())
    }

    async fn search_images(&self, term: &str, limit: i32) -> Result<Vec<ImageSearchResult>> {
        let q = term.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let opts = bollard::query_parameters::SearchImagesOptionsBuilder::new()
            .term(q)
            .limit(limit.clamp(1, 50))
            .build();
        let items = self.client.search_images(opts).await.map_err(map_bollard)?;
        Ok(items
            .into_iter()
            .map(|it| ImageSearchResult {
                name: it.name.unwrap_or_default(),
                description: it.description.unwrap_or_default(),
                star_count: it.star_count.unwrap_or(0),
                is_official: it.is_official.unwrap_or(false),
            })
            .collect())
    }

    async fn pull_image(&self, image: &str) -> Result<String> {
        validate_image_ref(image)?;
        let (from_image, tag) = split_image_ref(image);
        let mut stream = self.client.create_image(
            Some(CreateImageOptions {
                from_image: Some(from_image),
                tag: Some(tag),
                ..Default::default()
            }),
            None,
            None,
        );
        let mut last_status = format!("Pulled {image}");
        while let Some(res) = stream.try_next().await.map_err(map_bollard)? {
            if let Some(status) = res.status {
                last_status = status;
            }
        }
        Ok(last_status)
    }

    async fn pull_image_stream(
        &self,
        image: &str,
        platform: Option<String>,
    ) -> Result<mpsc::Receiver<ImagePullEvent>> {
        validate_image_ref(image)?;
        let (from_image, tag) = split_image_ref(image);
        let client = self.client.clone();
        let image_owned = image.to_string();
        let (tx, rx) = mpsc::channel(256);

        tokio::spawn(async move {
            let mut stream = client.create_image(
                Some(CreateImageOptions {
                    from_image: Some(from_image),
                    tag: Some(tag),
                    platform: platform.filter(|p| !p.trim().is_empty()).unwrap_or_default(),
                    ..Default::default()
                }),
                None,
                None,
            );
            let mut had_error = false;
            while let Some(item) = stream.next().await {
                match item {
                    Ok(info) => {
                        let (current, total) = info
                            .progress_detail
                            .as_ref()
                            .map(|p| (p.current, p.total))
                            .unwrap_or((None, None));
                        let error = info.error_detail.and_then(|e| e.message);
                        if error.is_some() {
                            had_error = true;
                        }
                        let ev = ImagePullEvent {
                            id: info.id,
                            status: info.status.unwrap_or_default(),
                            current,
                            total,
                            done: false,
                            error,
                        };
                        if tx.send(ev).await.is_err() {
                            return; // client cancelled pull
                        }
                    }
                    Err(e) => {
                        let _ = tx
                            .send(ImagePullEvent {
                                id: None,
                                status: "Error".into(),
                                current: None,
                                total: None,
                                done: true,
                                error: Some(e.to_string()),
                            })
                            .await;
                        return;
                    }
                }
            }
            if !had_error {
                let _ = tx
                    .send(ImagePullEvent {
                        id: None,
                        status: format!("Successfully pulled {image_owned}"),
                        current: None,
                        total: None,
                        done: true,
                        error: None,
                    })
                    .await;
            }
        });

        Ok(rx)
    }

    async fn remove_image(&self, id: &str, force: bool) -> Result<()> {
        self.client
            .remove_image(
                id,
                Some(RemoveImageOptions {
                    force,
                    ..Default::default()
                }),
                None,
            )
            .await
            .map_err(map_bollard)?;
        Ok(())
    }

    async fn list_volumes(&self) -> Result<Vec<VolumeSummary>> {
        let raw = self
            .client
            .list_volumes(None::<ListVolumesOptions>)
            .await
            .map_err(map_bollard)?;
        Ok(raw
            .volumes
            .unwrap_or_default()
            .into_iter()
            .map(|v| VolumeSummary {
                name: v.name,
                driver: v.driver,
                mountpoint: v.mountpoint,
                scope: v
                    .scope
                    .map(|s| format!("{s:?}").to_lowercase())
                    .unwrap_or_else(|| "local".into()),
                created_at: v.created_at,
                labels: v.labels,
            })
            .collect())
    }

    async fn create_volume(&self, name: &str) -> Result<VolumeSummary> {
        validate_resource_name(name)?;
        let v = self
            .client
            .create_volume(VolumeCreateRequest {
                name: Some(name.to_string()),
                ..Default::default()
            })
            .await
            .map_err(map_bollard)?;
        Ok(VolumeSummary {
            name: v.name,
            driver: v.driver,
            mountpoint: v.mountpoint,
            scope: v
                .scope
                .map(|s| format!("{s:?}").to_lowercase())
                .unwrap_or_else(|| "local".into()),
            created_at: v.created_at,
            labels: v.labels,
        })
    }

    async fn remove_volume(&self, name: &str, force: bool) -> Result<()> {
        validate_resource_name(name)?;
        self.client
            .remove_volume(name, Some(RemoveVolumeOptions { force }))
            .await
            .map_err(map_bollard)
    }

    async fn list_networks(&self) -> Result<Vec<NetworkSummary>> {
        let raw = self
            .client
            .list_networks(None::<ListNetworksOptions>)
            .await
            .map_err(map_bollard)?;
        let mut counts_by_net: HashMap<String, usize> = HashMap::new();
        if let Ok(conts) = self
            .client
            .list_containers(Some(ListContainersOptions {
                all: true,
                ..Default::default()
            }))
            .await
        {
            for c in conts {
                if let Some(nets) = c.network_settings.and_then(|ns| ns.networks) {
                    for net_name in nets.keys() {
                        *counts_by_net.entry(net_name.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        Ok(raw
            .into_iter()
            .map(|n| {
                let id = n.id.unwrap_or_default();
                let short_id = id.chars().take(12).collect();
                let name = n.name.unwrap_or_default();
                let subnet = n
                    .ipam
                    .and_then(|ipam| ipam.config)
                    .and_then(|cfgs| cfgs.into_iter().next())
                    .and_then(|c| c.subnet);
                let container_count = counts_by_net.get(&name).copied().unwrap_or(0);
                NetworkSummary {
                    id,
                    short_id,
                    name,
                    driver: n.driver.unwrap_or_default(),
                    scope: n.scope.unwrap_or_default(),
                    internal: n.internal.unwrap_or(false),
                    attachable: n.attachable.unwrap_or(false),
                    subnet,
                    container_count,
                }
            })
            .collect())
    }

    async fn create_network(&self, name: &str, driver: &str) -> Result<NetworkSummary> {
        self.create_network_full(name, driver, None, None, false, true)
            .await
    }

    async fn create_network_full(
        &self,
        name: &str,
        driver: &str,
        subnet: Option<String>,
        gateway: Option<String>,
        internal: bool,
        attachable: bool,
    ) -> Result<NetworkSummary> {
        validate_resource_name(name)?;
        let ipam = if subnet.is_some() || gateway.is_some() {
            Some(Ipam {
                driver: Some("default".into()),
                config: Some(vec![IpamConfig {
                    subnet: subnet.clone(),
                    gateway,
                    ..Default::default()
                }]),
                ..Default::default()
            })
        } else {
            None
        };
        let res = self
            .client
            .create_network(NetworkCreateRequest {
                name: name.to_string(),
                driver: Some(driver.to_string()),
                internal: Some(internal),
                attachable: Some(attachable),
                ipam,
                ..Default::default()
            })
            .await
            .map_err(map_bollard)?;
        Ok(NetworkSummary {
            short_id: res.id.chars().take(12).collect(),
            id: res.id,
            name: name.to_string(),
            driver: driver.to_string(),
            scope: "local".into(),
            internal,
            attachable,
            subnet,
            container_count: 0,
        })
    }

    async fn connect_container_network(&self, network_id: &str, container_id: &str) -> Result<()> {
        validate_container_id(container_id)?;
        self.client
            .connect_network(
                network_id,
                NetworkConnectRequest {
                    container: container_id.to_string(),
                    endpoint_config: None,
                },
            )
            .await
            .map_err(map_bollard)
    }

    async fn disconnect_container_network(
        &self,
        network_id: &str,
        container_id: &str,
    ) -> Result<()> {
        validate_container_id(container_id)?;
        self.client
            .disconnect_network(
                network_id,
                NetworkDisconnectRequest {
                    container: container_id.to_string(),
                    force: Some(true),
                },
            )
            .await
            .map_err(map_bollard)
    }

    async fn remove_network(&self, id: &str) -> Result<()> {
        self.client.remove_network(id).await.map_err(map_bollard)
    }

    async fn list_compose_stacks(&self) -> Result<Vec<ComposeStackSummary>> {
        let containers = self.list_containers(true).await?;
        let mut grouped: BTreeMap<String, ComposeStackSummary> = BTreeMap::new();
        for c in containers {
            let Some(project) = c.compose_project.clone() else {
                continue;
            };
            let entry = grouped.entry(project.clone()).or_insert_with(|| ComposeStackSummary {
                project,
                working_dir: c.labels.get("com.docker.compose.project.working_dir").cloned(),
                config_files: c
                    .labels
                    .get("com.docker.compose.project.config_files")
                    .map(|s| s.split(',').map(|p| p.trim().to_string()).collect())
                    .unwrap_or_default(),
                service_count: 0,
                running_count: 0,
                stopped_count: 0,
                containers: Vec::new(),
                editable: self.host_metrics_native,
            });
            entry.service_count += 1;
            if c.state == "running" {
                entry.running_count += 1;
            } else {
                entry.stopped_count += 1;
            }
            entry.containers.push(c.name);
        }
        Ok(grouped.into_values().collect())
    }

    async fn system_df(&self) -> Result<SystemDfSummary> {
        let df = self
            .client
            .df(None::<bollard::query_parameters::DataUsageOptions>)
            .await
            .map_err(map_bollard)?;
        let iu = df.image_usage.as_ref();
        let cu = df.container_usage.as_ref();
        let vu = df.volume_usage.as_ref();
        let bu = df.build_cache_usage.as_ref();
        Ok(SystemDfSummary {
            images_count: iu.and_then(|x| x.total_count).unwrap_or(0).max(0) as usize,
            images_size_bytes: iu.and_then(|x| x.total_size).unwrap_or(0).max(0) as u64,
            images_reclaimable_bytes: iu.and_then(|x| x.reclaimable).unwrap_or(0).max(0) as u64,
            containers_count: cu.and_then(|x| x.total_count).unwrap_or(0).max(0) as usize,
            containers_rw_bytes: cu.and_then(|x| x.total_size).unwrap_or(0).max(0) as u64,
            volumes_count: vu.and_then(|x| x.total_count).unwrap_or(0).max(0) as usize,
            volumes_size_bytes: vu.and_then(|x| x.total_size).unwrap_or(0).max(0) as u64,
            build_cache_bytes: bu.and_then(|x| x.total_size).unwrap_or(0).max(0) as u64,
        })
    }

    async fn system_prune(&self) -> Result<PruneResult> {
        self.granular_prune(GranularPruneRequest {
            containers: true,
            images: true,
            images_unused_only: false,
            volumes: true,
            networks: true,
        })
        .await
    }

    async fn granular_prune(&self, req: GranularPruneRequest) -> Result<PruneResult> {
        let mut out = PruneResult {
            containers_deleted: 0,
            images_deleted: 0,
            volumes_deleted: 0,
            networks_deleted: 0,
            space_reclaimed_bytes: 0,
        };
        if req.containers {
            let c = self
                .client
                .prune_containers(None::<bollard::query_parameters::PruneContainersOptions>)
                .await
                .map_err(map_bollard)?;
            out.containers_deleted = c.containers_deleted.map(|x| x.len()).unwrap_or(0);
            out.space_reclaimed_bytes += c.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        if req.images {
            let opts = if req.images_unused_only {
                let mut filters = HashMap::new();
                filters.insert("dangling".to_string(), vec!["false".to_string()]);
                Some(bollard::query_parameters::PruneImagesOptions {
                    filters: Some(filters),
                })
            } else {
                None
            };
            let i = self.client.prune_images(opts).await.map_err(map_bollard)?;
            out.images_deleted = i.images_deleted.map(|x| x.len()).unwrap_or(0);
            out.space_reclaimed_bytes += i.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        if req.volumes {
            let v = self
                .client
                .prune_volumes(None::<bollard::query_parameters::PruneVolumesOptions>)
                .await
                .map_err(map_bollard)?;
            out.volumes_deleted = v.volumes_deleted.map(|x| x.len()).unwrap_or(0);
            out.space_reclaimed_bytes += v.space_reclaimed.unwrap_or(0).max(0) as u64;
        }
        if req.networks {
            let n = self
                .client
                .prune_networks(None::<bollard::query_parameters::PruneNetworksOptions>)
                .await
                .map_err(map_bollard)?;
            out.networks_deleted = n.networks_deleted.map(|x| x.len()).unwrap_or(0);
        }
        Ok(out)
    }

    async fn stream_events(&self) -> Result<mpsc::Receiver<DaemonEvent>> {
        let client = self.client.clone();
        let (tx, rx) = mpsc::channel(128);
        tokio::spawn(async move {
            let mut stream = client.events(None::<EventsOptions>);
            while let Some(item) = stream.next().await {
                let Ok(ev) = item else {
                    break;
                };
                let attributes = ev
                    .actor
                    .as_ref()
                    .and_then(|a| a.attributes.clone())
                    .unwrap_or_default();
                let actor_name = attributes.get("name").cloned();
                let event = DaemonEvent {
                    timestamp: ev.time.unwrap_or(0),
                    event_type: ev
                        .typ
                        .map(|t| format!("{t:?}").to_lowercase())
                        .unwrap_or_else(|| "unknown".into()),
                    action: ev.action.unwrap_or_default(),
                    actor_id: ev.actor.and_then(|a| a.id),
                    actor_name,
                    attributes,
                };
                if tx.send(event).await.is_err() {
                    break;
                }
            }
        });
        Ok(rx)
    }
}

fn split_image_ref(image: &str) -> (String, String) {
    // Handle digest refs (`repo@sha256:...`) and registry ports (`localhost:5000/app:v1`)
    if image.contains('@') {
        return (image.to_string(), String::new());
    }
    match image.rsplit_once(':') {
        Some((repo, t)) if !t.contains('/') => (repo.to_string(), t.to_string()),
        _ => (image.to_string(), "latest".to_string()),
    }
}

fn detect_local_compose_version() -> Option<String> {
    let out = std::process::Command::new("docker")
        .args(["compose", "version", "--short"])
        .output()
        .ok()?;
    if out.status.success() {
        let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !v.is_empty() {
            return Some(v);
        }
    }
    None
}
