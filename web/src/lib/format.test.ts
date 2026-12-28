import { describe, expect, it } from "vitest";
import { filterContainers, formatBytes, formatPorts, formatRate } from "./format";
import type { ContainerSummary } from "./types";

const sample: ContainerSummary[] = [
  {
    id: "1",
    short_id: "aaaa1111",
    name: "nginx-reverse-proxy",
    image: "nginx:alpine",
    state: "running",
    status: "Up 2h",
    created: 0,
    ports: [{ ip: "0.0.0.0", private_port: 80, public_port: 80, protocol: "tcp" }],
    mounts: [],
    labels: {},
    compose_project: "edge",
    compose_service: "proxy",
    pinned: true,
    cpu_percent: 1.2,
    mem_used_bytes: 34_000_000,
    mem_limit_bytes: 512_000_000,
    net_rx_bytes_per_sec: 1024,
    net_tx_bytes_per_sec: 2048,
    block_read_bytes_per_sec: 0,
    block_write_bytes_per_sec: 0,
    cpu_history: [],
    net_history: [],
  },
  {
    id: "2",
    short_id: "bbbb2222",
    name: "test-migration-worker",
    image: "python:3.11",
    state: "exited",
    status: "Exited (0)",
    created: 0,
    ports: [],
    mounts: [],
    labels: {},
    compose_project: null,
    compose_service: null,
    pinned: false,
    cpu_percent: 0,
    mem_used_bytes: 0,
    mem_limit_bytes: 0,
    net_rx_bytes_per_sec: 0,
    net_tx_bytes_per_sec: 0,
    block_read_bytes_per_sec: 0,
    block_write_bytes_per_sec: 0,
    cpu_history: [],
    net_history: [],
  },
];

describe("format helpers", () => {
  it("formats bytes and rates", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1024 * 1024 * 34, 0)).toBe("34 MB");
    expect(formatRate(2048)).toBe("2.0 KB/s");
  });

  it("deduplicates port mappings", () => {
    expect(
      formatPorts([
        { ip: "0.0.0.0", private_port: 80, public_port: 80, protocol: "tcp" },
        { ip: "::", private_port: 80, public_port: 80, protocol: "tcp" },
      ]),
    ).toBe("80:80");
  });

  it("filters containers by tab and query", () => {
    expect(filterContainers(sample, "running", "")).toHaveLength(1);
    expect(filterContainers(sample, "stopped", "")).toHaveLength(1);
    expect(filterContainers(sample, "compose", "")).toHaveLength(1);
    expect(filterContainers(sample, "all", "python")).toHaveLength(1);
  });
});
