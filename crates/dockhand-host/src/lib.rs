use dockhand_core::{DiskSummary, HostMetrics};
use std::collections::HashSet;
use std::time::Instant;
use sysinfo::{Disks, Networks, System};

/// Virtual / pseudo / container-overlay filesystems that should be excluded from host disk totals.
const EXCLUDED_FS_TYPES: &[&str] = &[
    "overlay",
    "overlay2",
    "tmpfs",
    "devtmpfs",
    "squashfs",
    "proc",
    "sysfs",
    "cgroup",
    "cgroup2",
    "devpts",
    "mqueue",
    "hugetlbfs",
    "debugfs",
    "tracefs",
    "fusectl",
    "nsfs",
    "autofs",
    "ramfs",
];

/// Host OS telemetry collector using `sysinfo`.
/// Filters and deduplicates `sysinfo::Disks` by underlying device so Docker overlays
/// and bind mounts are never double-counted.
pub struct HostCollector {
    sys: System,
    disks: Disks,
    networks: Networks,
    last_sample: Option<Instant>,
    prev_rx: u64,
    prev_tx: u64,
}

impl Default for HostCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl HostCollector {
    pub fn new() -> Self {
        let mut sys = System::new().expect("failed to initialize sysinfo System");
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        let disks = Disks::new_with_refreshed_list().expect("failed to initialize sysinfo Disks");
        let networks =
            Networks::new_with_refreshed_list().expect("failed to initialize sysinfo Networks");
        let (rx, tx) = sum_net_bytes(&networks);
        Self {
            sys,
            disks,
            networks,
            last_sample: Some(Instant::now()),
            prev_rx: rx,
            prev_tx: tx,
        }
    }

    pub fn sample(&mut self, preferred_mount_hint: Option<&str>) -> HostMetrics {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        self.disks.refresh(true);
        self.networks.refresh(true);

        let now = Instant::now();
        let elapsed_secs = self
            .last_sample
            .map(|prev| now.duration_since(prev).as_secs_f64())
            .unwrap_or(1.0)
            .max(0.05);
        self.last_sample = Some(now);

        let (rx, tx) = sum_net_bytes(&self.networks);
        let net_rx_bytes_per_sec = rx.saturating_sub(self.prev_rx) as f64 / elapsed_secs;
        let net_tx_bytes_per_sec = tx.saturating_sub(self.prev_tx) as f64 / elapsed_secs;
        self.prev_rx = rx;
        self.prev_tx = tx;

        let disks = collect_deduplicated_disks(&self.disks);
        let primary_disk = pick_primary_disk(&disks, preferred_mount_hint);

        HostMetrics {
            available: true,
            source: "sysinfo".into(),
            cpu_percent: self.sys.global_cpu_usage() as f64,
            mem_used_bytes: self.sys.used_memory(),
            mem_total_bytes: self.sys.total_memory(),
            disk_used_bytes: primary_disk.map(|d| d.used_bytes).unwrap_or(0),
            disk_total_bytes: primary_disk.map(|d| d.total_bytes).unwrap_or(0),
            disk_mount: primary_disk
                .map(|d| d.mount_point.clone())
                .unwrap_or_else(|| "/".into()),
            net_rx_bytes_per_sec,
            net_tx_bytes_per_sec,
            disk_read_bytes_per_sec: 0.0,
            disk_write_bytes_per_sec: 0.0,
            disks,
        }
    }
}

fn sum_net_bytes(networks: &Networks) -> (u64, u64) {
    let mut rx = 0u64;
    let mut tx = 0u64;
    for (name, data) in networks {
        let name_str = name.to_string_lossy();
        // Skip loopback to avoid inflating traffic.
        if name_str == "lo" || name_str.starts_with("lo0") {
            continue;
        }
        rx = rx.saturating_add(data.total_received());
        tx = tx.saturating_add(data.total_transmitted());
    }
    (rx, tx)
}

fn collect_deduplicated_disks(disks: &Disks) -> Vec<DiskSummary> {
    let mut seen_devices = HashSet::new();
    let mut out = Vec::new();
    for disk in disks {
        let fs_type = disk.file_system().to_string_lossy().to_lowercase();
        if EXCLUDED_FS_TYPES.iter().any(|ex| *ex == fs_type) {
            continue;
        }
        let total = disk.total_space();
        if total == 0 {
            continue;
        }
        let device = disk.name().to_string_lossy().to_string();
        if !device.is_empty() && !seen_devices.insert(device.clone()) {
            continue;
        }
        let avail = disk.available_space();
        out.push(DiskSummary {
            device,
            mount_point: disk.mount_point().to_string_lossy().to_string(),
            fs_type,
            used_bytes: total.saturating_sub(avail),
            total_bytes: total,
        });
    }
    out
}

/// Picks the filesystem containing `preferred_mount_hint` (e.g., DockerRootDir),
/// falling back to `/`, then the largest real disk.
pub fn pick_primary_disk<'a>(
    disks: &'a [DiskSummary],
    preferred_mount_hint: Option<&str>,
) -> Option<&'a DiskSummary> {
    if let Some(hint) = preferred_mount_hint {
        let best = disks
            .iter()
            .filter(|d| hint.starts_with(&d.mount_point))
            .max_by_key(|d| d.mount_point.len());
        if best.is_some() {
            return best;
        }
    }
    if let Some(root) = disks.iter().find(|d| d.mount_point == "/") {
        return Some(root);
    }
    disks.iter().max_by_key(|d| d.total_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_longest_matching_mount_for_docker_root() {
        let disks = vec![
            DiskSummary {
                device: "/dev/nvme0n1p2".into(),
                mount_point: "/".into(),
                fs_type: "ext4".into(),
                used_bytes: 20,
                total_bytes: 100,
            },
            DiskSummary {
                device: "/dev/sda1".into(),
                mount_point: "/var/lib/docker".into(),
                fs_type: "xfs".into(),
                used_bytes: 40,
                total_bytes: 200,
            },
        ];
        let picked = pick_primary_disk(&disks, Some("/var/lib/docker/overlay2")).unwrap();
        assert_eq!(picked.mount_point, "/var/lib/docker");
    }
}
