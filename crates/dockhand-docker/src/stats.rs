use std::collections::HashMap;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Default)]
pub struct PrevNetBlock {
    pub net_rx: u64,
    pub net_tx: u64,
    pub block_read: u64,
    pub block_write: u64,
    pub sampled_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ContainerStatSample {
    pub cpu_percent: f64,
    pub mem_used_bytes: u64,
    pub mem_limit_bytes: u64,
    pub net_rx_bytes_per_sec: f64,
    pub net_tx_bytes_per_sec: f64,
    pub block_read_bytes_per_sec: f64,
    pub block_write_bytes_per_sec: f64,
}

/// Computes container CPU % using Docker's standard formula:
/// `(cpu_delta / system_cpu_delta) * online_cpus * 100.0`.
pub fn compute_cpu_percent(
    total_usage: u64,
    pre_total_usage: u64,
    system_usage: u64,
    pre_system_usage: u64,
    online_cpus: u64,
) -> f64 {
    let cpu_delta = total_usage.saturating_sub(pre_total_usage) as f64;
    let sys_delta = system_usage.saturating_sub(pre_system_usage) as f64;
    if sys_delta <= 0.0 || cpu_delta <= 0.0 {
        return 0.0;
    }
    let cpus = online_cpus.max(1) as f64;
    ((cpu_delta / sys_delta) * cpus * 100.0).clamp(0.0, cpus * 100.0)
}

/// Computes per-second network and block I/O rates from cumulative counters.
pub fn compute_rates(
    prev_map: &mut HashMap<String, PrevNetBlock>,
    id: &str,
    net_rx: u64,
    net_tx: u64,
    block_read: u64,
    block_write: u64,
    now: Instant,
) -> (f64, f64, f64, f64) {
    let entry = prev_map.entry(id.to_string()).or_default();
    let rates = if let Some(prev_at) = entry.sampled_at {
        let elapsed = now.duration_since(prev_at).as_secs_f64();
        if elapsed > 0.05 {
            (
                net_rx.saturating_sub(entry.net_rx) as f64 / elapsed,
                net_tx.saturating_sub(entry.net_tx) as f64 / elapsed,
                block_read.saturating_sub(entry.block_read) as f64 / elapsed,
                block_write.saturating_sub(entry.block_write) as f64 / elapsed,
            )
        } else {
            (0.0, 0.0, 0.0, 0.0)
        }
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };

    entry.net_rx = net_rx;
    entry.net_tx = net_tx;
    entry.block_read = block_read;
    entry.block_write = block_write;
    entry.sampled_at = Some(now);
    rates
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cpu_percent_matches_docker_formula() {
        let pct = compute_cpu_percent(250_000_000, 150_000_000, 2_000_000_000, 1_000_000_000, 4);
        assert!((pct - 40.0).abs() < 0.01);
    }

    #[test]
    fn cpu_percent_handles_zero_delta() {
        assert_eq!(compute_cpu_percent(100, 100, 1000, 1000, 2), 0.0);
    }

    #[test]
    fn rates_compute_delta_per_second() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        let r0 = compute_rates(&mut map, "c1", 1000, 2000, 500, 600, t0);
        assert_eq!(r0, (0.0, 0.0, 0.0, 0.0));
        let r1 = compute_rates(
            &mut map,
            "c1",
            3000,
            6000,
            1500,
            2600,
            t0 + Duration::from_secs(2),
        );
        assert!((r1.0 - 1000.0).abs() < 1.0);
        assert!((r1.1 - 2000.0).abs() < 1.0);
        assert!((r1.2 - 500.0).abs() < 1.0);
        assert!((r1.3 - 1000.0).abs() < 1.0);
    }
}
