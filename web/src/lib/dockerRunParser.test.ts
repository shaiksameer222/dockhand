import { describe, expect, it } from "vitest";
import { parseDockerRun, suggestContainerName } from "./dockerRunParser";

describe("dockerRunParser", () => {
  it("parses complex docker run command with continuations and quotes", () => {
    const cmd = `docker run -d --name my-db \\
      -p 5432:5432 -p 8080:80/udp \\
      -v pgdata:/var/lib/postgresql/data:ro \\
      -e "POSTGRES_PASSWORD=my secret" \\
      --network app-net --restart unless-stopped \\
      -m 1g --cpus 1.5 --read-only --cap-drop ALL --cap-add NET_BIND_SERVICE \\
      postgres:16-alpine -c max_connections=100`;
    const p = parseDockerRun(cmd);
    expect(p.name).toBe("my-db");
    expect(p.image).toBe("postgres:16-alpine");
    expect(p.ports).toEqual([
      { host: "5432", container: "5432", protocol: "tcp" },
      { host: "8080", container: "80", protocol: "udp" },
    ]);
    expect(p.volumes).toEqual([
      { source: "pgdata", target: "/var/lib/postgresql/data", mode: "ro" },
    ]);
    expect(p.env).toEqual([{ key: "POSTGRES_PASSWORD", value: "my secret" }]);
    expect(p.network).toBe("app-net");
    expect(p.restartPolicy).toBe("unless-stopped");
    expect(p.memoryLimitMb).toBe("1024");
    expect(p.cpuLimitCores).toBe("1.5");
    expect(p.readOnlyRootfs).toBe(true);
    expect(p.capDrop).toEqual(["ALL"]);
    expect(p.capAdd).toEqual(["NET_BIND_SERVICE"]);
    expect(p.cmd).toBe("-c max_connections=100");
  });

  it("suggests clean container names from image refs", () => {
    expect(suggestContainerName("ghcr.io/org/web_app:v2.1")).toBe("web_app");
    expect(suggestContainerName("postgres:16-alpine")).toBe("postgres");
  });
});
