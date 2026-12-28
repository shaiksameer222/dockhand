import type { ContainerSummary, PortMapping } from "./types";

export function formatBytes(bytes: number, decimals = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const k = 1024;
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(k)), units.length - 1);
  const val = bytes / Math.pow(k, i);
  return `${val.toFixed(i === 0 ? 0 : decimals)} ${units[i]}`;
}

export function formatRate(bytesPerSec: number): string {
  if (!Number.isFinite(bytesPerSec) || bytesPerSec <= 1) return "0 B/s";
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatPorts(ports: PortMapping[]): string {
  if (!ports.length) return "-";
  const unique = new Set<string>();
  for (const p of ports) {
    if (p.public_port) {
      unique.add(`${p.public_port}:${p.private_port}`);
    } else {
      unique.add(`${p.private_port}/${p.protocol}`);
    }
  }
  return Array.from(unique).slice(0, 3).join(", ");
}

export function filterContainers(
  list: ContainerSummary[],
  tab: "all" | "running" | "stopped" | "compose",
  query: string,
): ContainerSummary[] {
  const q = query.trim().toLowerCase();
  return list.filter((c) => {
    if (tab === "running" && c.state !== "running") return false;
    if (tab === "stopped" && c.state === "running") return false;
    if (tab === "compose" && !c.compose_project) return false;
    if (!q) return true;
    return (
      c.name.toLowerCase().includes(q) ||
      c.image.toLowerCase().includes(q) ||
      c.short_id.toLowerCase().includes(q) ||
      (c.compose_project ?? "").toLowerCase().includes(q)
    );
  });
}

export function wsUrl(path: string): string {
  const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
  return `${proto}//${window.location.host}${path}`;
}
