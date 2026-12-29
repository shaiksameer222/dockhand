use chrono::Utc;
use dockhand_core::{
    ContainerStatPoint, DockerBackend, DockhandError, HostKind, HostMetrics, HostRecord,
    HostStatusView, Result, RingBuffer, TelemetrySnapshot,
};
use dockhand_docker::BollardBackend;
use dockhand_host::HostCollector;
use dockhand_ssh::SshTunnelHandle;
use dockhand_store::Store;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, RwLock};
use tracing::{info, warn};

const HISTORY_LEN: usize = 60;
const IDLE_GRACE: Duration = Duration::from_secs(30);

pub struct HostConnection {
    pub record: HostRecord,
    pub backend: Option<Arc<dyn DockerBackend>>,
    /// Keeps SSH bridge & session alive when `record.kind == HostKind::Ssh`.
    pub ssh_tunnel: Option<Arc<SshTunnelHandle>>,
    pub last_error: Option<String>,
    pub tx: broadcast::Sender<TelemetrySnapshot>,
    pub subscribers: Arc<AtomicUsize>,
    pub state: Arc<Mutex<TelemetryHistory>>,
    collector_running: Arc<std::sync::atomic::AtomicBool>,
}

pub struct TelemetryHistory {
    pub cpu_history: RingBuffer<f64>,
    pub mem_history: RingBuffer<f64>,
    pub net_rx_history: RingBuffer<f64>,
    pub net_tx_history: RingBuffer<f64>,
    pub container_cpu: HashMap<String, RingBuffer<f64>>,
    pub container_net: HashMap<String, RingBuffer<f64>>,
    pub latest_stats: HashMap<String, ContainerStatPoint>,
    pub latest_snapshot: Option<TelemetrySnapshot>,
}

impl Default for TelemetryHistory {
    fn default() -> Self {
        Self {
            cpu_history: RingBuffer::new(HISTORY_LEN),
            mem_history: RingBuffer::new(HISTORY_LEN),
            net_rx_history: RingBuffer::new(HISTORY_LEN),
            net_tx_history: RingBuffer::new(HISTORY_LEN),
            container_cpu: HashMap::new(),
            container_net: HashMap::new(),
            latest_stats: HashMap::new(),
            latest_snapshot: None,
        }
    }
}

#[derive(Clone)]
pub struct HostRegistry {
    store: Store,
    entries: Arc<RwLock<HashMap<String, Arc<HostConnection>>>>,
}

impl HostRegistry {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            entries: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Loads saved hosts and attempts non-fatal initial connection for local host.
    pub async fn bootstrap(&self) {
        let Ok(hosts) = self.store.list_hosts() else {
            return;
        };
        for h in hosts {
            let (tx, _) = broadcast::channel(32);
            let conn = Arc::new(HostConnection {
                record: h.clone(),
                backend: None,
                ssh_tunnel: None,
                last_error: None,
                tx,
                subscribers: Arc::new(AtomicUsize::new(0)),
                state: Arc::new(Mutex::new(TelemetryHistory::default())),
                collector_running: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            });
            self.entries.write().await.insert(h.id.clone(), conn);
            if h.kind == HostKind::Local {
                if let Err(e) = self.connect_host(&h.id, false).await {
                    warn!(host = %h.id, error = %e, "initial local Docker connection deferred");
                }
            }
        }
    }

    pub async fn connect_host(&self, host_id: &str, trust_ssh_key: bool) -> Result<()> {
        let (record, secrets) = self.store.get_host_with_secrets(host_id)?;
        let (backend_opt, tunnel_opt, err_opt): (
            Option<Arc<dyn DockerBackend>>,
            Option<Arc<SshTunnelHandle>>,
            Option<String>,
        ) = match record.kind {
            HostKind::Local => match BollardBackend::connect_local(Some(&record.endpoint)).await {
                Ok(b) => (Some(Arc::new(b)), None, None),
                Err(e) => (None, None, Some(e.to_string())),
            },
            HostKind::Ssh => {
                let auth = secrets
                    .as_ref()
                    .and_then(|s| s.ssh.as_ref())
                    .ok_or_else(|| DockhandError::BadRequest("missing SSH credentials".into()))?;
                let sock = secrets
                    .as_ref()
                    .and_then(|s| s.ssh_socket_path.as_deref());
                match SshTunnelHandle::connect(
                    &record.endpoint,
                    auth,
                    sock,
                    self.store.clone(),
                    trust_ssh_key,
                )
                .await
                {
                    Ok(t) => {
                        let b: Arc<dyn DockerBackend> = t.backend.clone();
                        (Some(b), Some(Arc::new(t)), None)
                    }
                    Err(e @ DockhandError::HostKeyUntrusted { .. }) => return Err(e),
                    Err(e) => (None, None, Some(e.to_string())),
                }
            }
            HostKind::Tcp => match BollardBackend::connect_http(&record.endpoint).await {
                Ok(b) => (Some(Arc::new(b)), None, None),
                Err(e) => (None, None, Some(e.to_string())),
            },
            HostKind::Agent => (
                None,
                None,
                Some("Remote agent client transport is scheduled in Phase 4; use SSH or local socket for now.".into()),
            ),
        };

        let (tx, subscribers, state, running) = {
            let guard = self.entries.read().await;
            if let Some(existing) = guard.get(host_id) {
                (
                    existing.tx.clone(),
                    existing.subscribers.clone(),
                    existing.state.clone(),
                    existing.collector_running.clone(),
                )
            } else {
                let (tx, _) = broadcast::channel(32);
                (
                    tx,
                    Arc::new(AtomicUsize::new(0)),
                    Arc::new(Mutex::new(TelemetryHistory::default())),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                )
            }
        };

        let conn = Arc::new(HostConnection {
            record: record.clone(),
            backend: backend_opt,
            ssh_tunnel: tunnel_opt,
            last_error: err_opt.clone(),
            tx,
            subscribers,
            state,
            collector_running: running,
        });
        self.entries.write().await.insert(record.id.clone(), conn);

        if let Some(msg) = err_opt {
            return Err(DockhandError::DockerUnavailable(msg));
        }
        info!(host = %record.id, kind = %record.kind.as_str(), "connected to docker host");
        Ok(())
    }

    pub async fn remove_host(&self, host_id: &str) {
        self.entries.write().await.remove(host_id);
    }

    pub async fn backend_for(&self, host_id: &str) -> Result<Arc<dyn DockerBackend>> {
        let entry = {
            let guard = self.entries.read().await;
            guard.get(host_id).cloned()
        };
        if let Some(conn) = entry {
            if let Some(b) = &conn.backend {
                return Ok(b.clone());
            }
            if conn.record.kind == HostKind::Local {
                let _ = self.connect_host(host_id, false).await;
                let guard = self.entries.read().await;
                if let Some(c) = guard.get(host_id) {
                    if let Some(b) = &c.backend {
                        return Ok(b.clone());
                    }
                }
            }
            return Err(DockhandError::DockerUnavailable(
                conn.last_error
                    .clone()
                    .unwrap_or_else(|| "host not connected".into()),
            ));
        }
        // Check if host exists in DB but not yet cached
        if self.store.get_host_with_secrets(host_id).is_ok() {
            self.connect_host(host_id, false).await?;
            let guard = self.entries.read().await;
            if let Some(c) = guard.get(host_id) {
                if let Some(b) = &c.backend {
                    return Ok(b.clone());
                }
            }
        }
        Err(DockhandError::NotFound(format!(
            "host '{host_id}' not found"
        )))
    }

    pub async fn list_host_statuses(&self) -> Result<Vec<HostStatusView>> {
        let records = self.store.list_hosts()?;
        let guard = self.entries.read().await;
        let mut out = Vec::with_capacity(records.len());
        for r in records {
            let entry = guard.get(&r.id).cloned();
            let (backend, last_error) = match entry {
                Some(c) => (c.backend.clone(), c.last_error.clone()),
                None => (None, None),
            };
            let (
                connected,
                daemon_version,
                api_version,
                neg_api,
                mismatch,
                compose_version,
                transport,
                host_metrics,
            ) = if let Some(b) = backend {
                match b.system_info().await {
                    Ok(info) => (
                        true,
                        Some(info.daemon_version),
                        Some(info.api_version),
                        info.negotiated_api_version,
                        info.api_mismatch,
                        info.compose_version,
                        Some(b.transport_mode()),
                        b.supports_host_metrics(),
                    ),
                    Err(_) => (
                        false,
                        None,
                        None,
                        None,
                        false,
                        None,
                        Some(b.transport_mode()),
                        b.supports_host_metrics(),
                    ),
                }
            } else {
                (
                    false,
                    None,
                    None,
                    None,
                    false,
                    None,
                    None,
                    r.kind == HostKind::Local,
                )
            };

            out.push(HostStatusView {
                id: r.id,
                name: r.name,
                kind: r.kind,
                endpoint: r.endpoint,
                poll_interval_ms: r.poll_interval_ms,
                connected,
                daemon_version,
                api_version,
                negotiated_api_version: neg_api,
                api_mismatch: mismatch,
                compose_version,
                transport_mode: transport,
                host_metrics_available: host_metrics,
                last_error,
            });
        }
        Ok(out)
    }

    pub async fn history_for(&self, host_id: &str) -> Option<Arc<Mutex<TelemetryHistory>>> {
        self.entries
            .read()
            .await
            .get(host_id)
            .map(|c| c.state.clone())
    }

    /// Subscribes a WebSocket client to a host's telemetry feed, starting the collector
    /// on demand and auto-stopping after `IDLE_GRACE` (30s) when subscribers drop to zero.
    pub async fn subscribe_telemetry(
        &self,
        host_id: &str,
    ) -> Result<(
        broadcast::Receiver<TelemetrySnapshot>,
        Option<TelemetrySnapshot>,
        SubscriberGuard,
    )> {
        let conn = {
            let guard = self.entries.read().await;
            guard.get(host_id).cloned()
        }
        .ok_or_else(|| DockhandError::NotFound(format!("host '{host_id}' not found")))?;

        conn.subscribers.fetch_add(1, Ordering::Relaxed);
        let rx = conn.tx.subscribe();
        let initial = conn
            .state
            .lock()
            .ok()
            .and_then(|s| s.latest_snapshot.clone());

        self.ensure_collector(host_id.to_string(), conn.clone());

        Ok((
            rx,
            initial,
            SubscriberGuard {
                subscribers: conn.subscribers.clone(),
            },
        ))
    }

    pub async fn has_connected_host(&self) -> bool {
        self.entries
            .read()
            .await
            .values()
            .any(|c| c.backend.is_some())
    }

    pub async fn latest_snapshot(&self, host_id: &str) -> Option<TelemetrySnapshot> {
        let conn = self.entries.read().await.get(host_id)?.clone();
        let snap = conn.state.lock().ok()?.latest_snapshot.clone();
        snap
    }

    fn ensure_collector(&self, host_id: String, conn: Arc<HostConnection>) {
        if conn
            .collector_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let registry = self.clone();
        let store = self.store.clone();
        tokio::spawn(async move {
            let mut host_collector = HostCollector::new();
            let mut idle_since: Option<Instant> = None;
            let mut last_rollup = Instant::now();
            let mut last_remote_proc: Option<Instant> = None;
            let mut cached_remote_metrics: Option<HostMetrics> = None;
            let interval_ms = conn.record.poll_interval_ms.clamp(1000, 10_000);
            let mut ticker = tokio::time::interval(Duration::from_millis(interval_ms));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                ticker.tick().await;
                let subs = conn.subscribers.load(Ordering::Relaxed);
                if subs == 0 {
                    let since = idle_since.get_or_insert_with(Instant::now);
                    if since.elapsed() >= IDLE_GRACE {
                        info!(host = %host_id, "telemetry collector idling after 30s grace period");
                        break;
                    }
                    continue;
                } else {
                    idle_since = None;
                }

                let is_local = conn.record.kind == HostKind::Local;
                let backend_opt = registry.backend_for(&host_id).await.ok();

                let mut host_metrics = if is_local {
                    host_collector.sample(Some("/var/lib/docker"))
                } else {
                    // Agentless SSH /proc probe every 10s so sidebar RAM/Disk meters work without an agent.
                    if let Some(ssh) = &conn.ssh_tunnel {
                        let should_probe = last_remote_proc
                            .map(|t| t.elapsed() >= Duration::from_secs(10))
                            .unwrap_or(true);
                        if should_probe {
                            last_remote_proc = Some(Instant::now());
                            if let Some(rm) = ssh.sample_remote_os_metrics().await {
                                cached_remote_metrics = Some(rm);
                            }
                        }
                    }
                    cached_remote_metrics
                        .clone()
                        .unwrap_or_else(|| HostMetrics {
                            available: false,
                            source: "agent-required".into(),
                            ..Default::default()
                        })
                };

                let (mut total, mut running, mut stopped) = (0usize, 0usize, 0usize);
                let mut container_stats = Vec::new();
                if let Some(backend) = backend_opt {
                    if let Ok(containers) = backend.list_containers(true).await {
                        total = containers.len();
                        let running_ids: Vec<String> = containers
                            .iter()
                            .filter(|c| c.state == "running")
                            .map(|c| c.id.clone())
                            .collect();
                        running = running_ids.len();
                        stopped = total.saturating_sub(running);
                        if !running_ids.is_empty() {
                            if let Ok(pts) = backend.collect_container_stats(&running_ids).await {
                                container_stats = pts;
                            }
                        }
                    }
                }

                // Aggregate container disk/net I/O rates for dashboard KPI cards.
                let agg_net_rx: f64 = container_stats.iter().map(|s| s.net_rx_bytes_per_sec).sum();
                let agg_net_tx: f64 = container_stats.iter().map(|s| s.net_tx_bytes_per_sec).sum();
                let agg_blk_r: f64 = container_stats
                    .iter()
                    .map(|s| s.block_read_bytes_per_sec)
                    .sum();
                let agg_blk_w: f64 = container_stats
                    .iter()
                    .map(|s| s.block_write_bytes_per_sec)
                    .sum();

                host_metrics.disk_read_bytes_per_sec = agg_blk_r;
                host_metrics.disk_write_bytes_per_sec = agg_blk_w;
                if !is_local {
                    host_metrics.net_rx_bytes_per_sec = agg_net_rx;
                    host_metrics.net_tx_bytes_per_sec = agg_net_tx;
                    let total_cpu: f64 = container_stats.iter().map(|s| s.cpu_percent).sum();
                    host_metrics.cpu_percent = total_cpu;
                    if host_metrics.mem_total_bytes == 0 {
                        let total_mem: u64 = container_stats.iter().map(|s| s.mem_used_bytes).sum();
                        host_metrics.mem_used_bytes = total_mem;
                    }
                }

                // Persist 1-minute metric rollup into SQLite for historical charts.
                if last_rollup.elapsed() >= Duration::from_secs(60) {
                    last_rollup = Instant::now();
                    store.insert_metric_rollup(
                        &host_id,
                        Utc::now().timestamp(),
                        host_metrics.cpu_percent,
                        host_metrics.mem_used_bytes,
                        host_metrics.mem_total_bytes,
                        host_metrics.disk_used_bytes,
                        host_metrics.disk_total_bytes,
                        host_metrics.net_rx_bytes_per_sec,
                        host_metrics.net_tx_bytes_per_sec,
                        running,
                        total,
                    );
                }

                // Evaluate alert rules with 5-minute cooldown deduplication.
                evaluate_alerts(&store, &host_id, &host_metrics, stopped);

                let snapshot = {
                    let Ok(mut hist) = conn.state.lock() else {
                        continue;
                    };
                    hist.cpu_history.push(host_metrics.cpu_percent);
                    let mem_pct = if host_metrics.mem_total_bytes > 0 {
                        (host_metrics.mem_used_bytes as f64 / host_metrics.mem_total_bytes as f64)
                            * 100.0
                    } else {
                        0.0
                    };
                    hist.mem_history.push(mem_pct);
                    hist.net_rx_history.push(host_metrics.net_rx_bytes_per_sec);
                    hist.net_tx_history.push(host_metrics.net_tx_bytes_per_sec);

                    for pt in &container_stats {
                        hist.container_cpu
                            .entry(pt.id.clone())
                            .or_insert_with(|| RingBuffer::new(HISTORY_LEN))
                            .push(pt.cpu_percent);
                        hist.container_net
                            .entry(pt.id.clone())
                            .or_insert_with(|| RingBuffer::new(HISTORY_LEN))
                            .push(pt.net_rx_bytes_per_sec + pt.net_tx_bytes_per_sec);
                        hist.latest_stats.insert(pt.id.clone(), pt.clone());
                    }

                    let snap = TelemetrySnapshot {
                        host_id: host_id.clone(),
                        timestamp_ms: Utc::now().timestamp_millis(),
                        host_metrics,
                        cpu_history: hist.cpu_history.to_vec(),
                        mem_history: hist.mem_history.to_vec(),
                        net_rx_history: hist.net_rx_history.to_vec(),
                        net_tx_history: hist.net_tx_history.to_vec(),
                        containers_total: total,
                        containers_running: running,
                        containers_stopped: stopped,
                        container_stats,
                    };
                    hist.latest_snapshot = Some(snap.clone());
                    snap
                };

                let _ = conn.tx.send(snapshot);
            }

            conn.collector_running.store(false, Ordering::SeqCst);
        });
    }
}

fn evaluate_alerts(store: &Store, host_id: &str, m: &HostMetrics, stopped_count: usize) {
    let Ok(rules) = store.list_alert_rules(Some(host_id)) else {
        return;
    };
    let now = Utc::now().timestamp();
    let mem_pct = if m.mem_total_bytes > 0 {
        (m.mem_used_bytes as f64 / m.mem_total_bytes as f64) * 100.0
    } else {
        0.0
    };
    let disk_pct = if m.disk_total_bytes > 0 {
        (m.disk_used_bytes as f64 / m.disk_total_bytes as f64) * 100.0
    } else {
        0.0
    };

    for rule in rules {
        if !rule.enabled {
            continue;
        }
        if let Some(last) = rule.last_fired_at {
            if now - last < 300 {
                continue; // 5-minute dedup cooldown
            }
        }
        let triggered = match rule.kind.as_str() {
            "host_cpu_gt" if m.available && m.cpu_percent > rule.threshold => Some(format!(
                "CPU {:.1}% > {:.1}%",
                m.cpu_percent, rule.threshold
            )),
            "host_mem_gt" if m.available && mem_pct > rule.threshold => {
                Some(format!("RAM {:.1}% > {:.1}%", mem_pct, rule.threshold))
            }
            "host_disk_gt" if m.available && disk_pct > rule.threshold => {
                Some(format!("Disk {:.1}% > {:.1}%", disk_pct, rule.threshold))
            }
            "container_down" if stopped_count as f64 >= rule.threshold.max(1.0) => {
                Some(format!("{stopped_count} container(s) stopped"))
            }
            _ => None,
        };
        if let Some(detail) = triggered {
            store.mark_alert_fired(&rule.id, now);
            store.record_alert_event(
                Some(&rule.id),
                host_id,
                "warning",
                &rule.name,
                Some(&detail),
            );
            if let Ok(Some(webhook)) = store.get_alert_webhook(&rule.id) {
                let title = rule.name.clone();
                tokio::spawn(crate::security::dispatch_webhook(
                    webhook,
                    title,
                    detail,
                    "warning".into(),
                ));
            }
        }
    }
}

pub struct SubscriberGuard {
    subscribers: Arc<AtomicUsize>,
}

impl Drop for SubscriberGuard {
    fn drop(&mut self) {
        self.subscribers.fetch_sub(1, Ordering::Relaxed);
    }
}
