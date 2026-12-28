export interface PortRow {
  host: string;
  container: string;
  protocol: "tcp" | "udp";
}

export interface VolumeRow {
  source: string;
  target: string;
  mode: "rw" | "ro";
}

export interface KvRow {
  key: string;
  value: string;
}

export interface ParsedDockerRun {
  name?: string;
  image?: string;
  ports: PortRow[];
  volumes: VolumeRow[];
  env: KvRow[];
  labels: KvRow[];
  network?: string;
  restartPolicy?: string;
  workingDir?: string;
  user?: string;
  memoryLimitMb?: string;
  cpuLimitCores?: string;
  readOnlyRootfs?: boolean;
  capAdd: string[];
  capDrop: string[];
  cmd?: string;
}

/** Splits a shell-like command string respecting single and double quotes. */
export function tokenizeCommand(input: string): string[] {
  const normalized = input.replace(/\\\s*\n/g, " ").trim();
  const tokens: string[] = [];
  let cur = "";
  let quote: "'" | '"' | null = null;
  let escape = false;

  for (const ch of normalized) {
    if (escape) {
      cur += ch;
      escape = false;
      continue;
    }
    if (ch === "\\" && quote !== "'") {
      escape = true;
      continue;
    }
    if ((ch === "'" || ch === '"') && !quote) {
      quote = ch;
      continue;
    }
    if (ch === quote) {
      quote = null;
      continue;
    }
    if (/\s/.test(ch) && !quote) {
      if (cur) {
        tokens.push(cur);
        cur = "";
      }
      continue;
    }
    cur += ch;
  }
  if (cur) tokens.push(cur);
  return tokens;
}

/** Parses a `docker run ...` command into structured New Container wizard fields. */
export function parseDockerRun(raw: string): ParsedDockerRun {
  const tokens = tokenizeCommand(raw);
  const out: ParsedDockerRun = {
    ports: [],
    volumes: [],
    env: [],
    labels: [],
    capAdd: [],
    capDrop: [],
  };

  let i = 0;
  if (tokens[i] === "sudo") i++;
  if (tokens[i] === "docker") i++;
  if (tokens[i] === "run") i++;

  const takeValue = (flag: string, cur: string): string | null => {
    if (cur === flag && i + 1 < tokens.length) {
      return tokens[++i];
    }
    if (cur.startsWith(`${flag}=`)) {
      return cur.slice(flag.length + 1);
    }
    return null;
  };

  while (i < tokens.length) {
    const t = tokens[i];
    if (!t.startsWith("-") || t === "-") {
      out.image = t;
      const rest = tokens.slice(i + 1);
      if (rest.length > 0) out.cmd = rest.join(" ");
      break;
    }
    if (t === "-d" || t === "--detach" || t === "-i" || t === "-t" || t === "-it" || t === "--rm") {
      i++;
      continue;
    }
    if (t === "--read-only") {
      out.readOnlyRootfs = true;
      i++;
      continue;
    }
    const name = takeValue("--name", t);
    if (name !== null) {
      out.name = name;
      i++;
      continue;
    }
    const port = takeValue("-p", t) ?? takeValue("--publish", t);
    if (port !== null) {
      const [mapping, protoRaw] = port.split("/");
      const protocol = protoRaw === "udp" ? "udp" : "tcp";
      const parts = mapping.split(":");
      if (parts.length >= 2) {
        out.ports.push({
          host: parts[parts.length - 2],
          container: parts[parts.length - 1],
          protocol,
        });
      } else if (parts[0]) {
        out.ports.push({ host: parts[0], container: parts[0], protocol });
      }
      i++;
      continue;
    }
    const vol = takeValue("-v", t) ?? takeValue("--volume", t);
    if (vol !== null) {
      const parts = vol.split(":");
      if (parts.length >= 2) {
        out.volumes.push({
          source: parts[0],
          target: parts[1],
          mode: parts[2] === "ro" ? "ro" : "rw",
        });
      }
      i++;
      continue;
    }
    const env = takeValue("-e", t) ?? takeValue("--env", t);
    if (env !== null) {
      const eq = env.indexOf("=");
      if (eq > 0) {
        out.env.push({ key: env.slice(0, eq), value: env.slice(eq + 1) });
      }
      i++;
      continue;
    }
    const label = takeValue("-l", t) ?? takeValue("--label", t);
    if (label !== null) {
      const eq = label.indexOf("=");
      if (eq > 0) {
        out.labels.push({ key: label.slice(0, eq), value: label.slice(eq + 1) });
      }
      i++;
      continue;
    }
    const net = takeValue("--network", t) ?? takeValue("--net", t);
    if (net !== null) {
      out.network = net;
      i++;
      continue;
    }
    const restart = takeValue("--restart", t);
    if (restart !== null) {
      out.restartPolicy = restart.split(":")[0];
      i++;
      continue;
    }
    const wd = takeValue("-w", t) ?? takeValue("--workdir", t);
    if (wd !== null) {
      out.workingDir = wd;
      i++;
      continue;
    }
    const user = takeValue("-u", t) ?? takeValue("--user", t);
    if (user !== null) {
      out.user = user;
      i++;
      continue;
    }
    const mem = takeValue("-m", t) ?? takeValue("--memory", t);
    if (mem !== null) {
      const m = /^(\d+(?:\.\d+)?)([kmg]?)/i.exec(mem);
      if (m) {
        const val = Number(m[1]);
        const unit = m[2].toLowerCase();
        const mb = unit === "g" ? val * 1024 : unit === "k" ? val / 1024 : val;
        out.memoryLimitMb = String(Math.round(mb));
      }
      i++;
      continue;
    }
    const cpus = takeValue("--cpus", t);
    if (cpus !== null) {
      out.cpuLimitCores = cpus;
      i++;
      continue;
    }
    const capAdd = takeValue("--cap-add", t);
    if (capAdd !== null) {
      out.capAdd.push(capAdd.toUpperCase());
      i++;
      continue;
    }
    const capDrop = takeValue("--cap-drop", t);
    if (capDrop !== null) {
      out.capDrop.push(capDrop.toUpperCase());
      i++;
      continue;
    }
    i++;
  }
  return out;
}

/** Suggests a clean container name from an image reference like `ghcr.io/org/my-app:v2`. */
export function suggestContainerName(image: string): string {
  const base = image.split("@")[0].split("/").pop()?.split(":")[0] ?? "container";
  return base.replace(/[^a-zA-Z0-9_-]/g, "-").toLowerCase() || "container";
}
