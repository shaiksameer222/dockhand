import { AlertTriangle, Eye, EyeOff, KeyRound, Search, Server, ShieldAlert, X } from "lucide-react";
import { FormEvent, useEffect, useState } from "react";
import { ApiError, api } from "../lib/api";
import type { ContainerSummary, NavSection, UserInfo } from "../lib/types";

export function AuthScreen({
  needsSetup,
  bootstrapRequired,
  statusError,
  onRetryStatus,
  onAuthenticated,
}: {
  needsSetup: boolean;
  bootstrapRequired?: boolean;
  statusError?: string | null;
  onRetryStatus?: () => void;
  onAuthenticated: (u: UserInfo) => void;
}) {
  const [mode, setMode] = useState<"login" | "setup">(needsSetup ? "setup" : "login");
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [totpCode, setTotpCode] = useState("");
  const [totpRequired, setTotpRequired] = useState(false);
  const [bootstrapToken, setBootstrapToken] = useState("");
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [info, setInfo] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    setMode(needsSetup ? "setup" : "login");
  }, [needsSetup]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError(null);
    setInfo(null);
    if (mode === "setup" && password !== confirmPassword) {
      setError("Passwords do not match.");
      return;
    }
    setLoading(true);
    try {
      const res =
        mode === "setup"
          ? await api.setup(username, password, bootstrapToken || undefined)
          : await api.login(username, password, totpCode || undefined);
      onAuthenticated(res.user);
    } catch (err) {
      if (err instanceof ApiError && err.status === 409 && mode === "setup") {
        setMode("login");
        setInfo("An admin account already exists. Please sign in with your credentials.");
        setError(null);
      } else if (err instanceof ApiError && err.data?.totp_required) {
        setTotpRequired(true);
        setInfo("Enter your 6-digit authenticator code (or a one-time recovery code).");
      } else {
        setError(err instanceof Error ? err.message : "Authentication failed");
      }
    } finally {
      setLoading(false);
    }
  };

  return (
    <div className="h-screen bg-canvas flex items-center justify-center p-6">
      <div className="w-full max-w-sm bg-card border border-hairline rounded-xl p-6 shadow-2xl">
        <div className="flex items-center gap-2.5 mb-5">
          <div className="w-8 h-8 rounded-lg bg-ubuntu/20 border border-ubuntu/50 flex items-center justify-center">
            <Server className="w-4 h-4 text-ubuntu" />
          </div>
          <div>
            <h1 className="text-base font-semibold text-ink">Dockhand</h1>
            <p className="text-xs text-muted">
              {mode === "setup" ? "Create initial admin account" : "Sign in to Docker Control Center"}
            </p>
          </div>
        </div>

        {/* Mode Toggle */}
        <div className="grid grid-cols-2 gap-1 bg-[#221f1f] border border-hairline rounded-md p-0.5 mb-4 text-xs">
          <button
            type="button"
            onClick={() => {
              setMode("login");
              setError(null);
              setInfo(null);
            }}
            className={`py-1.5 rounded transition-colors ${
              mode === "login" ? "bg-[#3c3636] text-ink font-medium" : "text-muted hover:text-ink"
            }`}
          >
            Sign In
          </button>
          <button
            type="button"
            onClick={() => {
              setMode("setup");
              setError(null);
              setInfo(null);
            }}
            className={`py-1.5 rounded transition-colors ${
              mode === "setup" ? "bg-[#3c3636] text-ink font-medium" : "text-muted hover:text-ink"
            }`}
          >
            Initial Setup
          </button>
        </div>

        {statusError && (
          <div className="mb-3 bg-danger/10 border border-danger/40 rounded-md px-3 py-2 text-[11px] text-[#f5b4ad] flex items-center justify-between gap-2">
            <span>API check failed: {statusError}</span>
            {onRetryStatus && (
              <button
                type="button"
                onClick={onRetryStatus}
                className="underline text-white shrink-0"
              >
                Retry
              </button>
            )}
          </div>
        )}

        <form onSubmit={submit} className="space-y-3">
          <div>
            <label className="block text-xs text-muted mb-1">Username</label>
            <input
              value={username}
              onChange={(e) => setUsername(e.target.value)}
              autoComplete="username"
              className="w-full bg-[#221f1f] border border-hairline rounded-md px-3 py-2 text-sm text-ink outline-none focus:border-ubuntu"
              required
            />
          </div>
          <div>
            <label className="block text-xs text-muted mb-1">
              Password {mode === "setup" && "(min 8 chars)"}
            </label>
            <div className="relative">
              <input
                type={showPassword ? "text" : "password"}
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                autoComplete={mode === "setup" ? "new-password" : "current-password"}
                className="w-full bg-[#221f1f] border border-hairline rounded-md pl-3 pr-9 py-2 text-sm text-ink outline-none focus:border-ubuntu"
                required
                minLength={mode === "setup" ? 8 : 1}
              />
              <button
                type="button"
                onClick={() => setShowPassword((v) => !v)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-muted hover:text-ink"
                aria-label={showPassword ? "Hide password" : "Show password"}
              >
                {showPassword ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
              </button>
            </div>
          </div>
          {mode === "setup" && (
            <div>
              <label className="block text-xs text-muted mb-1">Confirm Password</label>
              <input
                type={showPassword ? "text" : "password"}
                value={confirmPassword}
                onChange={(e) => setConfirmPassword(e.target.value)}
                autoComplete="new-password"
                className="w-full bg-[#221f1f] border border-hairline rounded-md px-3 py-2 text-sm text-ink outline-none focus:border-ubuntu"
                required
                minLength={8}
              />
            </div>
          )}
          {mode === "setup" && bootstrapRequired && (
            <div>
              <label className="block text-xs text-ubuntu mb-1">
                Bootstrap Setup Token (check server log)
              </label>
              <input
                value={bootstrapToken}
                onChange={(e) => setBootstrapToken(e.target.value)}
                className="w-full bg-[#221f1f] border border-ubuntu/60 rounded-md px-3 py-2 text-xs font-mono text-ink outline-none"
                required
              />
            </div>
          )}
          {mode === "login" && totpRequired && (
            <div>
              <label className="block text-xs text-muted mb-1">2FA Code / Recovery Code</label>
              <input
                value={totpCode}
                onChange={(e) => setTotpCode(e.target.value)}
                placeholder="123456"
                autoComplete="one-time-code"
                autoFocus
                className="w-full bg-[#221f1f] border border-ubuntu/60 rounded-md px-3 py-2 text-sm font-mono tracking-widest text-ink outline-none"
                required
              />
            </div>
          )}
          {info && <p className="text-xs text-ok">{info}</p>}
          {error && <p className="text-xs text-danger">{error}</p>}
          <button
            type="submit"
            disabled={loading}
            className="w-full py-2 rounded-md bg-ubuntu hover:bg-ubuntuHover text-white text-sm font-medium disabled:opacity-60"
          >
            {loading
              ? "Working…"
              : mode === "setup"
                ? "Initialize & Sign In"
                : "Sign In"}
          </button>
        </form>
        <p className="text-[11px] text-muted mt-4 text-center">
          Offline-first · Zero telemetry · Argon2id + AES-256-GCM vault
        </p>
      </div>
    </div>
  );
}

export function AddHostModal({
  onClose,
  onAdded,
}: {
  onClose: () => void;
  onAdded: () => void;
}) {
  const [name, setName] = useState("");
  const [kind, setKind] = useState<"ssh" | "tcp" | "local">("ssh");
  const [endpoint, setEndpoint] = useState("ubuntu@");
  const [authMethod, setAuthMethod] = useState<"private_key" | "password">("private_key");
  const [privateKey, setPrivateKey] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [password, setPassword] = useState("");
  const [pollMs, setPollMs] = useState(2000);
  const [error, setError] = useState<string | null>(null);
  const [untrusted, setUntrusted] = useState<{
    host_port: string;
    key_type: string;
    fingerprint_sha256: string;
    previous_fingerprint?: string | null;
  } | null>(null);
  const [saving, setSaving] = useState(false);

  const submit = async (trustHostKey = false) => {
    setError(null);
    setSaving(true);
    try {
      const payload: Record<string, unknown> = {
        name: name.trim(),
        kind,
        endpoint: endpoint.trim(),
        poll_interval_ms: pollMs,
        trust_host_key: trustHostKey,
      };
      if (kind === "ssh") {
        payload.ssh_auth =
          authMethod === "private_key"
            ? {
                method: "private_key",
                private_key_pem: privateKey,
                passphrase: passphrase || null,
              }
            : { method: "password", password };
      }
      await api.addHost(payload);
      onAdded();
      onClose();
    } catch (err) {
      if (err instanceof ApiError && err.status === 428) {
        setUntrusted(err.data as typeof untrusted);
      } else {
        setError(err instanceof Error ? err.message : "Failed to add host");
      }
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4">
      <div className="w-full max-w-lg bg-card border border-hairline rounded-xl overflow-hidden shadow-2xl">
        <div className="px-4 py-3 bg-chrome border-b border-hairline flex items-center justify-between">
          <span className="text-sm font-semibold flex items-center gap-2">
            <KeyRound className="w-4 h-4 text-ubuntu" /> Add Remote Docker Host
          </span>
          <button onClick={onClose} className="text-muted hover:text-ink">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-4 space-y-3 text-sm">
          {untrusted ? (
            <div className="bg-[#231f1e] border border-ubuntu/60 rounded-lg p-3 space-y-2">
              <p className="text-xs font-semibold text-ubuntu flex items-center gap-1.5">
                <ShieldAlert className="w-4 h-4" />
                {untrusted.previous_fingerprint
                  ? "WARNING: SSH Host Key Changed!"
                  : "Trust SSH Host Fingerprint (TOFU)"}
              </p>
              <p className="text-xs text-muted">
                Host: <span className="font-mono text-ink">{untrusted.host_port}</span> (
                {untrusted.key_type})
              </p>
              <p className="text-xs font-mono bg-[#191717] p-2 rounded border border-hairline break-all text-ok">
                {untrusted.fingerprint_sha256}
              </p>
              <div className="flex justify-end gap-2 pt-1">
                <button
                  onClick={() => setUntrusted(null)}
                  className="px-3 py-1.5 rounded bg-[#3a3434] text-xs"
                >
                  Cancel
                </button>
                <button
                  onClick={() => submit(true)}
                  className="px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium"
                >
                  Trust & Connect
                </button>
              </div>
            </div>
          ) : (
            <>
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="block text-xs text-muted mb-1">Display Name</label>
                  <input
                    value={name}
                    onChange={(e) => setName(e.target.value)}
                    placeholder="prod-eu-1"
                    className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs outline-none focus:border-ubuntu"
                  />
                </div>
                <div>
                  <label className="block text-xs text-muted mb-1">Connection Type</label>
                  <select
                    value={kind}
                    onChange={(e) => setKind(e.target.value as "ssh" | "tcp" | "local")}
                    className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs outline-none"
                  >
                    <option value="ssh">SSH Client (Agentless)</option>
                    <option value="tcp">Docker TCP / HTTP</option>
                    <option value="local">Local Unix Socket</option>
                  </select>
                </div>
              </div>

              <div>
                <label className="block text-xs text-muted mb-1">
                  {kind === "ssh"
                    ? "SSH Endpoint (user@host:port)"
                    : kind === "tcp"
                      ? "Docker HTTP Endpoint"
                      : "Socket Path"}
                </label>
                <input
                  value={endpoint}
                  onChange={(e) => setEndpoint(e.target.value)}
                  placeholder={
                    kind === "ssh"
                      ? "ubuntu@192.168.1.50:22"
                      : kind === "tcp"
                        ? "http://192.168.1.50:2375"
                        : "unix:///var/run/docker.sock"
                  }
                  className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs font-mono outline-none focus:border-ubuntu"
                />
              </div>

              {kind === "ssh" && (
                <>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() => setAuthMethod("private_key")}
                      className={`px-2.5 py-1 rounded text-xs border ${
                        authMethod === "private_key"
                          ? "bg-ubuntu/20 border-ubuntu text-ink"
                          : "border-hairline text-muted"
                      }`}
                    >
                      Private Key (AES-GCM encrypted)
                    </button>
                    <button
                      type="button"
                      onClick={() => setAuthMethod("password")}
                      className={`px-2.5 py-1 rounded text-xs border ${
                        authMethod === "password"
                          ? "bg-ubuntu/20 border-ubuntu text-ink"
                          : "border-hairline text-muted"
                      }`}
                    >
                      Password
                    </button>
                  </div>
                  {authMethod === "private_key" ? (
                    <>
                      <textarea
                        rows={4}
                        value={privateKey}
                        onChange={(e) => setPrivateKey(e.target.value)}
                        placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                        className="w-full bg-[#1d1a1a] border border-hairline rounded px-2.5 py-1.5 text-[11px] font-mono outline-none focus:border-ubuntu"
                      />
                      <input
                        type="password"
                        value={passphrase}
                        onChange={(e) => setPassphrase(e.target.value)}
                        placeholder="Key passphrase (optional)"
                        className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs outline-none focus:border-ubuntu"
                      />
                    </>
                  ) : (
                    <input
                      type="password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      placeholder="SSH password"
                      className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs outline-none focus:border-ubuntu"
                    />
                  )}
                  <p className="text-[11px] text-muted">
                    Uses `direct-streamlocal` tunneling with a max 8-channel budget (safe under
                    OpenSSH `MaxSessions 10`).
                  </p>
                </>
              )}

              <div>
                <label className="block text-xs text-muted mb-1">Telemetry Poll Interval</label>
                <select
                  value={pollMs}
                  onChange={(e) => setPollMs(Number(e.target.value))}
                  className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 text-xs"
                >
                  <option value={1000}>1s (local recommended)</option>
                  <option value={2000}>2s (SSH recommended)</option>
                  <option value={5000}>5s (low bandwidth)</option>
                </select>
              </div>
              {error && <p className="text-xs text-danger">{error}</p>}
              <div className="flex justify-end gap-2 pt-2">
                <button onClick={onClose} className="px-3 py-1.5 rounded bg-[#3a3434] text-xs">
                  Cancel
                </button>
                <button
                  disabled={saving || !name.trim() || !endpoint.trim()}
                  onClick={() => submit(false)}
                  className="px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white text-xs font-medium disabled:opacity-50"
                >
                  {saving ? "Connecting…" : "Save & Connect"}
                </button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

export function CreateContainerModal({
  hostId,
  onClose,
  onCreated,
}: {
  hostId: string;
  onClose: () => void;
  onCreated: () => void;
}) {
  const [name, setName] = useState("");
  const [image, setImage] = useState("nginx:alpine");
  const [ports, setPorts] = useState("8081:80");
  const [volumes, setVolumes] = useState("");
  const [network, setNetwork] = useState("");
  const [memLimitMb, setMemLimitMb] = useState("");
  const [cpuCores, setCpuCores] = useState("");
  const [env, setEnv] = useState("");
  const [readOnly, setReadOnly] = useState(false);
  const [autoPull, setAutoPull] = useState(true);
  const [restartPolicy, setRestartPolicy] = useState("unless-stopped");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await api.createContainer(hostId, {
        name: name.trim(),
        image: image.trim(),
        ports: ports
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        volumes: volumes
          .split("\n")
          .map((s) => s.trim())
          .filter(Boolean),
        env: env
          .split("\n")
          .map((s) => s.trim())
          .filter(Boolean),
        network: network.trim() || null,
        memory_limit_mb: memLimitMb ? Number(memLimitMb) : null,
        cpu_limit_cores: cpuCores ? Number(cpuCores) : null,
        read_only_rootfs: readOnly,
        auto_pull: autoPull,
        restart_policy: restartPolicy,
      });
      onCreated();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Failed to create container");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4">
      <form
        onSubmit={submit}
        className="w-full max-w-lg max-h-[90vh] overflow-y-auto bg-card border border-hairline rounded-xl shadow-2xl"
      >
        <div className="px-4 py-3 bg-chrome border-b border-hairline flex items-center justify-between sticky top-0">
          <span className="text-sm font-semibold">New Container</span>
          <button type="button" onClick={onClose} className="text-muted hover:text-ink">
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-4 space-y-3 text-xs">
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-muted mb-1">Container Name</label>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="my-web-app"
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 outline-none focus:border-ubuntu"
                required
              />
            </div>
            <div>
              <label className="block text-muted mb-1">Image</label>
              <input
                value={image}
                onChange={(e) => setImage(e.target.value)}
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono outline-none focus:border-ubuntu"
                required
              />
            </div>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <div>
              <label className="block text-muted mb-1">Ports (comma-separated)</label>
              <input
                value={ports}
                onChange={(e) => setPorts(e.target.value)}
                placeholder="8081:80, 8443:443"
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono outline-none focus:border-ubuntu"
              />
            </div>
            <div>
              <label className="block text-muted mb-1">Network (optional)</label>
              <input
                value={network}
                onChange={(e) => setNetwork(e.target.value)}
                placeholder="bridge"
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono outline-none focus:border-ubuntu"
              />
            </div>
          </div>
          <div className="grid grid-cols-3 gap-3">
            <div>
              <label className="block text-muted mb-1">RAM Limit (MB)</label>
              <input
                type="number"
                value={memLimitMb}
                onChange={(e) => setMemLimitMb(e.target.value)}
                placeholder="512"
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono"
              />
            </div>
            <div>
              <label className="block text-muted mb-1">CPU Limit (cores)</label>
              <input
                type="number"
                step="0.25"
                value={cpuCores}
                onChange={(e) => setCpuCores(e.target.value)}
                placeholder="1.0"
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono"
              />
            </div>
            <div>
              <label className="block text-muted mb-1">Restart Policy</label>
              <select
                value={restartPolicy}
                onChange={(e) => setRestartPolicy(e.target.value)}
                className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
              >
                <option value="unless-stopped">unless-stopped</option>
                <option value="always">always</option>
                <option value="on-failure">on-failure</option>
                <option value="no">no</option>
              </select>
            </div>
          </div>
          <div>
            <label className="block text-muted mb-1">Volumes / Binds (one per line)</label>
            <textarea
              rows={2}
              value={volumes}
              onChange={(e) => setVolumes(e.target.value)}
              placeholder="/host/path:/container/path:ro"
              className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono outline-none focus:border-ubuntu"
            />
          </div>
          <div>
            <label className="block text-muted mb-1">Environment Variables (KEY=VAL per line)</label>
            <textarea
              rows={3}
              value={env}
              onChange={(e) => setEnv(e.target.value)}
              className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono outline-none focus:border-ubuntu"
            />
          </div>
          <div className="flex items-center gap-4 text-[11px] text-muted">
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={autoPull}
                onChange={(e) => setAutoPull(e.target.checked)}
              />
              Auto-pull missing image
            </label>
            <label className="flex items-center gap-1.5 cursor-pointer">
              <input
                type="checkbox"
                checked={readOnly}
                onChange={(e) => setReadOnly(e.target.checked)}
              />
              Read-only root filesystem
            </label>
          </div>
          {error && <p className="text-danger">{error}</p>}
          <div className="flex justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded bg-[#3a3434]"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={busy}
              className="px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white font-medium disabled:opacity-50"
            >
              {busy ? "Creating…" : "Create & Start"}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}

export function InspectModal({
  hostId,
  container,
  isAdmin,
  onClose,
}: {
  hostId: string;
  container: ContainerSummary;
  isAdmin?: boolean;
  onClose: () => void;
}) {
  const [tab, setTab] = useState<"json" | "top" | "diff">("json");
  const [reveal, setReveal] = useState(false);
  const [json, setJson] = useState("Loading…");
  const [topData, setTopData] = useState<{ titles: string[]; processes: string[][] } | null>(null);
  const [diffData, setDiffData] = useState<{ path: string; kind: string }[] | null>(null);

  useEffect(() => {
    if (tab === "json") {
      api
        .inspectContainer(hostId, container.id, reveal)
        .then((d) => setJson(JSON.stringify(d, null, 2)))
        .catch((e) => setJson(String(e)));
    } else if (tab === "top") {
      api.containerTop(hostId, container.id).then(setTopData).catch(() => setTopData(null));
    } else {
      api.containerDiff(hostId, container.id).then(setDiffData).catch(() => setDiffData([]));
    }
  }, [hostId, container.id, tab, reveal]);

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-6">
      <div className="w-full max-w-4xl h-[78vh] bg-card border border-hairline rounded-xl flex flex-col overflow-hidden">
        <div className="px-4 py-2.5 bg-chrome border-b border-hairline flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-3">
            <span className="text-sm font-semibold">{container.name}</span>
            <div className="flex gap-1 bg-[#221f1f] border border-hairline rounded p-0.5 text-[11px]">
              {(["json", "top", "diff"] as const).map((t) => (
                <button
                  key={t}
                  onClick={() => setTab(t)}
                  className={`px-2 py-0.5 rounded ${
                    tab === t ? "bg-[#3d3636] text-ink" : "text-muted"
                  }`}
                >
                  {t === "json" ? "Inspect JSON" : t === "top" ? "Processes (top)" : "FS Diff"}
                </button>
              ))}
            </div>
          </div>
          <div className="flex items-center gap-2">
            {tab === "json" && isAdmin && (
              <button
                onClick={() => setReveal((v) => !v)}
                className="text-[11px] px-2 py-1 rounded border border-hairline bg-[#322d2d] text-muted hover:text-ink"
              >
                {reveal ? "Hide Secrets" : "Reveal Secrets (Audited)"}
              </button>
            )}
            <button onClick={onClose} className="text-muted hover:text-ink">
              <X className="w-4 h-4" />
            </button>
          </div>
        </div>

        {tab === "json" && (
          <pre className="flex-1 overflow-auto p-4 text-[11px] font-mono bg-[#1a1818] text-[#ddd8d6]">
            {json}
          </pre>
        )}
        {tab === "top" && (
          <div className="flex-1 overflow-auto bg-[#1a1818] p-3 text-[11px] font-mono">
            {topData && topData.processes.length > 0 ? (
              <table className="w-full">
                <thead className="text-muted border-b border-hairline">
                  <tr>
                    {topData.titles.map((t, i) => (
                      <th key={i} className="text-left px-2 py-1.5">
                        {t}
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody className="divide-y divide-hairline/40">
                  {topData.processes.map((row, r) => (
                    <tr key={r}>
                      {row.map((cell, c) => (
                        <td key={c} className="px-2 py-1 whitespace-nowrap">
                          {cell}
                        </td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            ) : (
              <p className="text-muted p-4">No running process info available.</p>
            )}
          </div>
        )}
        {tab === "diff" && (
          <div className="flex-1 overflow-auto bg-[#1a1818] p-3 text-[11px] font-mono space-y-0.5">
            {diffData && diffData.length > 0 ? (
              diffData.map((d, i) => (
                <div key={i} className="flex gap-3">
                  <span
                    className={
                      d.kind.includes("add")
                        ? "text-ok"
                        : d.kind.includes("del")
                          ? "text-danger"
                          : "text-ubuntu"
                    }
                  >
                    [{d.kind}]
                  </span>
                  <span>{d.path}</span>
                </div>
              ))
            ) : (
              <p className="text-muted p-4">No filesystem changes from base image.</p>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

export function PullImageModal({
  hostId,
  onClose,
  onPulled,
}: {
  hostId: string;
  onClose: () => void;
  onPulled: () => void;
}) {
  const [image, setImage] = useState("alpine:latest");
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setStatus("Pulling image…");
    try {
      const res = await api.pullImage(hostId, image.trim());
      setStatus(res.status);
      onPulled();
    } catch (err) {
      setStatus(err instanceof Error ? err.message : "Pull failed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4">
      <form
        onSubmit={submit}
        className="w-full max-w-sm bg-card border border-hairline rounded-xl overflow-hidden"
      >
        <div className="px-4 py-3 bg-chrome border-b border-hairline flex items-center justify-between">
          <span className="text-sm font-semibold">Pull Image</span>
          <button type="button" onClick={onClose} className="text-muted hover:text-ink">
            <X className="w-4 h-4" />
          </button>
        </div>
        <div className="p-4 space-y-3 text-xs">
          <input
            value={image}
            onChange={(e) => setImage(e.target.value)}
            placeholder="nginx:alpine or ghcr.io/org/app:tag"
            className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-2 font-mono outline-none focus:border-ubuntu"
            required
          />
          {status && <p className="text-muted font-mono break-all">{status}</p>}
          <div className="flex justify-end gap-2">
            <button type="button" onClick={onClose} className="px-3 py-1.5 rounded bg-[#3a3434]">
              Close
            </button>
            <button
              disabled={busy}
              className="px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white font-medium disabled:opacity-50"
            >
              {busy ? "Pulling…" : "Pull"}
            </button>
          </div>
        </div>
      </form>
    </div>
  );
}

export function PruneConfirmModal({
  onClose,
  onConfirm,
}: {
  onClose: () => void;
  onConfirm: (opts: {
    containers: boolean;
    images: boolean;
    images_unused_only: boolean;
    volumes: boolean;
    networks: boolean;
  }) => void;
}) {
  const [containers, setContainers] = useState(true);
  const [images, setImages] = useState(true);
  const [unusedOnly, setUnusedOnly] = useState(false);
  const [networks, setNetworks] = useState(true);
  const [volumes, setVolumes] = useState(false);

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-4">
      <div className="w-full max-w-sm bg-card border border-hairline rounded-xl p-5 space-y-4">
        <div className="flex items-start gap-2.5">
          <AlertTriangle className="w-5 h-5 text-ubuntu shrink-0 mt-0.5" />
          <div>
            <h3 className="text-sm font-semibold">Granular System Prune</h3>
            <p className="text-xs text-muted mt-1">Select which unused resources to remove:</p>
          </div>
        </div>
        <div className="space-y-2 text-xs">
          <label className="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={containers} onChange={(e) => setContainers(e.target.checked)} />
            Stopped containers
          </label>
          <label className="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={images} onChange={(e) => setImages(e.target.checked)} />
            Dangling images
          </label>
          <label className="flex items-center gap-2 cursor-pointer pl-5 text-muted">
            <input
              type="checkbox"
              disabled={!images}
              checked={unusedOnly}
              onChange={(e) => setUnusedOnly(e.target.checked)}
            />
            Also remove all unused images (not just dangling)
          </label>
          <label className="flex items-center gap-2 cursor-pointer">
            <input type="checkbox" checked={networks} onChange={(e) => setNetworks(e.target.checked)} />
            Unused networks
          </label>
          <label className="flex items-center gap-2 cursor-pointer text-danger">
            <input type="checkbox" checked={volumes} onChange={(e) => setVolumes(e.target.checked)} />
            Unused volumes (permanent data loss!)
          </label>
        </div>
        <div className="flex justify-end gap-2">
          <button onClick={onClose} className="px-3 py-1.5 rounded bg-[#3a3434] text-xs">
            Cancel
          </button>
          <button
            onClick={() =>
              onConfirm({
                containers,
                images,
                images_unused_only: unusedOnly,
                volumes,
                networks,
              })
            }
            className="px-3 py-1.5 rounded bg-danger hover:brightness-110 text-white text-xs font-medium"
          >
            Prune Selected
          </button>
        </div>
      </div>
    </div>
  );
}

export function CommandPalette({
  containers,
  onClose,
  onSelectContainer,
  onNavigate,
}: {
  containers: ContainerSummary[];
  onClose: () => void;
  onSelectContainer: (c: ContainerSummary) => void;
  onNavigate: (s: NavSection) => void;
}) {
  const [q, setQ] = useState("");
  const needle = q.trim().toLowerCase();
  const matchedContainers = containers.filter(
    (c) =>
      !needle ||
      c.name.toLowerCase().includes(needle) ||
      c.image.toLowerCase().includes(needle) ||
      c.short_id.toLowerCase().includes(needle),
  );
  const allPages: { id: NavSection; label: string }[] = [
    { id: "dashboard", label: "Dashboard" },
    { id: "metrics", label: "Metrics" },
    { id: "logs", label: "Live Logs" },
    { id: "images", label: "Images" },
    { id: "volumes", label: "Volumes" },
    { id: "networks", label: "Networks" },
    { id: "compose", label: "Docker Compose" },
    { id: "hosts", label: "Hosts & SSH" },
    { id: "events", label: "Events" },
  ];
  const pages = allPages.filter((p) => !needle || p.label.toLowerCase().includes(needle));

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 flex items-start justify-center pt-24 p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-lg bg-card border border-hairline rounded-xl overflow-hidden shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2 px-3 py-2.5 border-b border-hairline">
          <Search className="w-4 h-4 text-muted" />
          <input
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Jump to container, page, or host…"
            className="w-full bg-transparent text-sm outline-none text-ink"
          />
          <kbd className="text-[10px] text-muted border border-hairline rounded px-1.5 py-0.5">
            Esc
          </kbd>
        </div>
        <div className="max-h-72 overflow-y-auto p-2 space-y-2 text-xs">
          {matchedContainers.length > 0 && (
            <div>
              <p className="px-2 py-1 text-[10px] uppercase tracking-wider text-muted">
                Containers
              </p>
              {matchedContainers.slice(0, 8).map((c) => (
                <button
                  key={c.id}
                  onClick={() => {
                    onSelectContainer(c);
                    onClose();
                  }}
                  className="w-full flex items-center justify-between px-2.5 py-1.5 rounded hover:bg-[#3a3434] text-left"
                >
                  <span>
                    <span className="font-medium text-ink">{c.name}</span>{" "}
                    <span className="text-muted font-mono text-[10px]">{c.image}</span>
                  </span>
                  <span className={c.state === "running" ? "text-ok" : "text-muted"}>
                    {c.state}
                  </span>
                </button>
              ))}
            </div>
          )}
          <div>
            <p className="px-2 py-1 text-[10px] uppercase tracking-wider text-muted">Views</p>
            {pages.map((p) => (
              <button
                key={p.id}
                onClick={() => {
                  onNavigate(p.id);
                  onClose();
                }}
                className="w-full text-left px-2.5 py-1.5 rounded hover:bg-[#3a3434] text-ink"
              >
                {p.label}
              </button>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
