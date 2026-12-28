import {
  Bell,
  Check,
  Copy,
  FileCode2,
  FolderPlus,
  KeyRound,
  Play,
  Plus,
  Save,
  Shield,
  Trash2,
  Users,
} from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import type {
  AlertEvent,
  AlertRule,
  ApiTokenInfo,
  AuditLogEntry,
  ComposeFileEntry,
  ComposeStackSummary,
  SessionInfo,
  SystemInfo,
  UserInfo,
} from "../lib/types";

export function ManagedComposeView({
  hostId,
  stacks,
  onNotify,
}: {
  hostId: string;
  stacks: ComposeStackSummary[];
  onNotify: (kind: "ok" | "error" | "info", text: string) => void;
}) {
  const [roots, setRoots] = useState<string[]>([]);
  const [newRoot, setNewRoot] = useState("");
  const [files, setFiles] = useState<ComposeFileEntry[]>([]);
  const [selectedFile, setSelectedFile] = useState<ComposeFileEntry | null>(null);
  const [content, setContent] = useState("");
  const [masked, setMasked] = useState(false);
  const [output, setOutput] = useState("");
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [r, f] = await Promise.all([
        api.listComposeRoots(hostId),
        api.listComposeFiles(hostId),
      ]);
      setRoots(r);
      setFiles(f);
    } catch (e) {
      onNotify("error", e instanceof Error ? e.message : "Failed loading Compose roots");
    }
  }, [hostId, onNotify]);

  useEffect(() => {
    load();
  }, [load]);

  const openFile = async (f: ComposeFileEntry, reveal = false) => {
    try {
      const res = await api.readComposeFile(hostId, f.abs_path, reveal);
      setSelectedFile(f);
      setContent(res.content);
      setMasked(res.masked);
      setOutput("");
    } catch (e) {
      onNotify("error", e instanceof Error ? e.message : "Failed to read file");
    }
  };

  const runAction = async (action: string) => {
    if (!selectedFile) return;
    setBusy(true);
    setOutput(`Running docker compose ${action}…`);
    try {
      const res = await api.runComposeAction(hostId, selectedFile.abs_path, action);
      setOutput(res.output);
      onNotify("ok", `Compose ${action} completed`);
    } catch (e) {
      const msg = e instanceof Error ? e.message : "Compose action failed";
      setOutput(msg);
      onNotify("error", msg);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold">Docker Compose Studio</h2>
        <div className="flex items-center gap-2">
          <input
            value={newRoot}
            onChange={(e) => setNewRoot(e.target.value)}
            placeholder="/srv/stacks (allowlisted root)"
            className="bg-card border border-hairline rounded px-2.5 py-1.5 text-xs font-mono w-64 outline-none focus:border-ubuntu"
          />
          <button
            disabled={!newRoot.trim()}
            onClick={async () => {
              try {
                await api.addComposeRoot(hostId, newRoot.trim());
                setNewRoot("");
                onNotify("ok", "Compose root added");
                load();
              } catch (e) {
                onNotify("error", e instanceof Error ? e.message : "Failed adding root");
              }
            }}
            className="flex items-center gap-1 px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white text-xs disabled:opacity-50"
          >
            <FolderPlus className="w-3.5 h-3.5" /> Add Root
          </button>
        </div>
      </div>

      {/* Label-discovered running stacks */}
      <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2.5">
        {stacks.map((s) => (
          <div key={s.project} className="bg-card border border-hairline rounded-lg p-3 space-y-1">
            <div className="flex items-center justify-between">
              <span className="text-sm font-semibold">{s.project}</span>
              <span className="text-[10px] px-2 py-0.5 rounded-full bg-ok/15 text-ok">
                {s.running_count}/{s.service_count} up
              </span>
            </div>
            {s.working_dir && (
              <p className="text-[10px] font-mono text-muted truncate">{s.working_dir}</p>
            )}
          </div>
        ))}
      </div>

      {/* Allowlisted Roots & File Editor */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-3 min-h-[380px]">
        <div className="lg:col-span-4 bg-card border border-hairline rounded-lg p-3 space-y-3 overflow-y-auto">
          <div>
            <p className="text-[11px] uppercase tracking-wider text-muted mb-1.5">
              Allowlisted Roots ({roots.length})
            </p>
            {roots.length === 0 && (
              <p className="text-xs text-muted">Add a directory above to manage Compose YAML files safely.</p>
            )}
            <div className="space-y-1">
              {roots.map((r) => (
                <div
                  key={r}
                  className="flex items-center justify-between gap-2 text-[11px] font-mono bg-[#221f1f] px-2 py-1 rounded border border-hairline"
                >
                  <span className="truncate">{r}</span>
                  <button
                    onClick={async () => {
                      await api.deleteComposeRoot(hostId, r);
                      load();
                    }}
                    className="text-muted hover:text-danger shrink-0"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              ))}
            </div>
          </div>

          <div>
            <p className="text-[11px] uppercase tracking-wider text-muted mb-1.5">
              Files ({files.length})
            </p>
            <div className="space-y-1">
              {files.map((f) => (
                <button
                  key={f.abs_path}
                  onClick={() => openFile(f)}
                  className={`w-full text-left flex items-center gap-2 px-2 py-1.5 rounded text-xs font-mono truncate ${
                    selectedFile?.abs_path === f.abs_path
                      ? "bg-ubuntu/20 border border-ubuntu/50 text-ink"
                      : "hover:bg-[#363131] text-muted"
                  }`}
                >
                  <FileCode2 className="w-3.5 h-3.5 shrink-0 text-ubuntu" />
                  <span className="truncate">{f.rel_path}</span>
                </button>
              ))}
            </div>
          </div>
        </div>

        <div className="lg:col-span-8 bg-card border border-hairline rounded-lg flex flex-col overflow-hidden">
          {selectedFile ? (
            <>
              <div className="px-3 py-2 bg-[#252222] border-b border-hairline flex flex-wrap items-center justify-between gap-2 text-xs">
                <span className="font-mono truncate">{selectedFile.abs_path}</span>
                <div className="flex items-center gap-1.5">
                  {masked && (
                    <button
                      onClick={() => openFile(selectedFile, true)}
                      className="px-2 py-1 rounded bg-[#3a3434] hover:bg-[#494242]"
                    >
                      Reveal .env
                    </button>
                  )}
                  <button
                    disabled={masked}
                    onClick={async () => {
                      try {
                        await api.writeComposeFile(hostId, selectedFile.abs_path, content);
                        onNotify("ok", "Saved atomically");
                      } catch (e) {
                        onNotify("error", e instanceof Error ? e.message : "Save failed");
                      }
                    }}
                    className="flex items-center gap-1 px-2.5 py-1 rounded bg-ubuntu hover:bg-ubuntuHover text-white disabled:opacity-40"
                  >
                    <Save className="w-3 h-3" /> Save
                  </button>
                  {selectedFile.kind === "yaml" && (
                    <>
                      <button
                        disabled={busy}
                        onClick={() => runAction("config")}
                        className="px-2 py-1 rounded bg-[#363131] hover:bg-[#453f3f] border border-hairline"
                      >
                        Validate
                      </button>
                      <button
                        disabled={busy}
                        onClick={() => runAction("up")}
                        className="flex items-center gap-1 px-2 py-1 rounded bg-ok/20 border border-ok/40 text-ok hover:bg-ok/30"
                      >
                        <Play className="w-3 h-3" /> Up
                      </button>
                      <button
                        disabled={busy}
                        onClick={() => runAction("restart")}
                        className="px-2 py-1 rounded bg-[#363131] hover:bg-[#453f3f] border border-hairline"
                      >
                        Restart
                      </button>
                      <button
                        disabled={busy}
                        onClick={() => runAction("down")}
                        className="px-2 py-1 rounded bg-danger/20 border border-danger/40 text-danger"
                      >
                        Down
                      </button>
                    </>
                  )}
                </div>
              </div>
              <textarea
                value={content}
                onChange={(e) => setContent(e.target.value)}
                readOnly={masked}
                spellCheck={false}
                className="flex-1 min-h-[240px] bg-[#181616] text-[#e8e3e0] font-mono text-xs p-3 outline-none resize-none leading-relaxed"
              />
              {output && (
                <pre className="max-h-36 overflow-auto bg-[#121010] border-t border-hairline p-2.5 text-[11px] font-mono text-[#c9c2be] whitespace-pre-wrap">
                  {output}
                </pre>
              )}
            </>
          ) : (
            <div className="flex-1 flex items-center justify-center text-xs text-muted p-6">
              Select a Compose YAML or `.env` file from an allowlisted root to edit or deploy.
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

export function AlertsView({
  hostId,
  onNotify,
}: {
  hostId: string;
  onNotify: (kind: "ok" | "error" | "info", text: string) => void;
}) {
  const [rules, setRules] = useState<AlertRule[]>([]);
  const [history, setHistory] = useState<AlertEvent[]>([]);
  const [name, setName] = useState("");
  const [kind, setKind] = useState("host_cpu_gt");
  const [threshold, setThreshold] = useState(85);
  const [webhookUrl, setWebhookUrl] = useState("");

  const load = useCallback(async () => {
    try {
      const [r, h] = await Promise.all([api.listAlertRules(), api.listAlertHistory()]);
      setRules(r);
      setHistory(h);
    } catch (e) {
      onNotify("error", e instanceof Error ? e.message : "Failed loading alerts");
    }
  }, [onNotify]);

  useEffect(() => {
    load();
  }, [load]);

  return (
    <div className="space-y-4">
      <h2 className="text-lg font-semibold flex items-center gap-2">
        <Bell className="w-5 h-5 text-ubuntu" /> Alerting & Webhooks
      </h2>

      <div className="bg-card border border-hairline rounded-lg p-4 grid grid-cols-1 md:grid-cols-5 gap-2.5 items-end text-xs">
        <div>
          <label className="block text-muted mb-1">Rule Name</label>
          <input
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="High CPU Warning"
            className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 outline-none focus:border-ubuntu"
          />
        </div>
        <div>
          <label className="block text-muted mb-1">Condition</label>
          <select
            value={kind}
            onChange={(e) => setKind(e.target.value)}
            className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
          >
            <option value="host_cpu_gt">Host CPU &gt; %</option>
            <option value="host_mem_gt">Host RAM &gt; %</option>
            <option value="host_disk_gt">Host Disk &gt; %</option>
            <option value="container_down">Stopped Containers &gt;= N</option>
          </select>
        </div>
        <div>
          <label className="block text-muted mb-1">Threshold</label>
          <input
            type="number"
            value={threshold}
            onChange={(e) => setThreshold(Number(e.target.value))}
            className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono"
          />
        </div>
        <div>
          <label className="block text-muted mb-1">Webhook URL (encrypted, optional)</label>
          <input
            value={webhookUrl}
            onChange={(e) => setWebhookUrl(e.target.value)}
            placeholder="https://hooks.slack.com/..."
            className="w-full bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5 font-mono"
          />
        </div>
        <button
          disabled={!name.trim()}
          onClick={async () => {
            try {
              await api.createAlertRule({
                host_id: hostId,
                name: name.trim(),
                kind,
                threshold,
                webhook_url: webhookUrl.trim() || null,
              });
              setName("");
              setWebhookUrl("");
              onNotify("ok", "Alert rule created");
              load();
            } catch (e) {
              onNotify("error", e instanceof Error ? e.message : "Create failed");
            }
          }}
          className="flex items-center justify-center gap-1 px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white font-medium disabled:opacity-50"
        >
          <Plus className="w-3.5 h-3.5" /> Add Rule
        </button>
      </div>

      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <div className="px-3 py-2 border-b border-hairline text-xs font-semibold">
          Active Rules ({rules.length})
        </div>
        <table className="w-full text-xs">
          <tbody className="divide-y divide-hairline">
            {rules.map((r) => (
              <tr key={r.id} className="hover:bg-cardHover">
                <td className="px-3 py-2 font-medium">{r.name}</td>
                <td className="px-3 py-2 font-mono text-muted">
                  {r.kind} ({r.threshold}) · {r.host_id}
                </td>
                <td className="px-3 py-2">
                  {r.webhook_configured ? (
                    <span className="text-[10px] px-1.5 py-0.5 rounded bg-ok/15 text-ok">
                      Webhook set
                    </span>
                  ) : (
                    <span className="text-[10px] text-muted">In-app only</span>
                  )}
                </td>
                <td className="px-3 py-2 text-right space-x-2">
                  <button
                    onClick={async () => {
                      await api.toggleAlertRule(r.id, !r.enabled);
                      load();
                    }}
                    className={`px-2 py-0.5 rounded text-[11px] border ${
                      r.enabled ? "border-ok/40 text-ok" : "border-hairline text-muted"
                    }`}
                  >
                    {r.enabled ? "Enabled" : "Paused"}
                  </button>
                  <button
                    onClick={async () => {
                      await api.deleteAlertRule(r.id);
                      load();
                    }}
                    className="p-1 text-muted hover:text-danger"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </td>
              </tr>
            ))}
            {rules.length === 0 && (
              <tr>
                <td colSpan={4} className="px-4 py-6 text-center text-muted">
                  No alert rules configured yet.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>

      <div className="bg-card border border-hairline rounded-lg overflow-hidden">
        <div className="px-3 py-2 border-b border-hairline text-xs font-semibold">
          Alert History ({history.length})
        </div>
        <table className="w-full text-xs">
          <tbody className="divide-y divide-hairline font-mono text-[11px]">
            {history.map((ev) => (
              <tr key={ev.id}>
                <td className="px-3 py-1.5 text-muted">
                  {new Date(ev.created_at * 1000).toLocaleString()}
                </td>
                <td className="px-3 py-1.5 text-ubuntu">{ev.title}</td>
                <td className="px-3 py-1.5 text-muted">{ev.detail}</td>
                <td className="px-3 py-1.5 text-right">
                  {ev.acknowledged ? (
                    <span className="text-ok">Acked</span>
                  ) : (
                    <button
                      onClick={async () => {
                        await api.ackAlert(ev.id);
                        load();
                      }}
                      className="px-2 py-0.5 rounded bg-[#363131] hover:bg-[#463f3f] text-ink font-sans"
                    >
                      Acknowledge
                    </button>
                  )}
                </td>
              </tr>
            ))}
            {history.length === 0 && (
              <tr>
                <td colSpan={4} className="px-4 py-6 text-center font-sans text-muted">
                  No triggered alerts.
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </div>
  );
}

export function SecuritySettingsView({
  currentUser,
  systemInfo,
  onNotify,
}: {
  currentUser: UserInfo;
  systemInfo: SystemInfo | null;
  onNotify: (kind: "ok" | "error" | "info", text: string) => void;
}) {
  const [subTab, setSubTab] = useState<"security" | "users" | "sessions" | "tokens" | "audit">(
    "security",
  );
  const [users, setUsers] = useState<UserInfo[]>([]);
  const [sessions, setSessions] = useState<SessionInfo[]>([]);
  const [tokens, setTokens] = useState<ApiTokenInfo[]>([]);
  const [audits, setAudits] = useState<AuditLogEntry[]>([]);

  const [totpSetup, setTotpSetup] = useState<{
    secret: string;
    otpauth_uri: string;
    recovery_codes: string[];
  } | null>(null);
  const [totpCode, setTotpCode] = useState("");
  const [newTokName, setNewTokName] = useState("");
  const [newTokScope, setNewTokScope] = useState("read");
  const [createdPlaintext, setCreatedPlaintext] = useState<string | null>(null);

  const [newUserName, setNewUserName] = useState("");
  const [newUserPass, setNewUserPass] = useState("");
  const [newUserRole, setNewUserRole] = useState("viewer");

  const loadAll = useCallback(async () => {
    api.listSessions().then(setSessions).catch(() => {});
    api.listTokens().then(setTokens).catch(() => {});
    api.listAudit().then(setAudits).catch(() => {});
    if (currentUser.role === "admin") {
      api.listUsers().then(setUsers).catch(() => {});
    }
  }, [currentUser.role]);

  useEffect(() => {
    loadAll();
  }, [loadAll]);

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold flex items-center gap-2">
          <Shield className="w-5 h-5 text-ubuntu" /> Security, Access & Audit
        </h2>
        <div className="flex gap-1 bg-[#262323] border border-hairline rounded p-0.5 text-xs">
          {(
            [
              ["security", "2FA & Engine"],
              ["users", "Users (RBAC)"],
              ["sessions", "Sessions"],
              ["tokens", "API Tokens"],
              ["audit", "Audit Log"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              onClick={() => setSubTab(id)}
              className={`px-2.5 py-1 rounded ${
                subTab === id ? "bg-[#3c3636] text-ink font-medium" : "text-muted hover:text-ink"
              }`}
            >
              {label}
            </button>
          ))}
        </div>
      </div>

      {subTab === "security" && (
        <div className="space-y-3">
          {systemInfo && (
            <div className="bg-card border border-hairline rounded-lg p-4 grid grid-cols-2 md:grid-cols-4 gap-3 text-xs">
              <div>
                <p className="text-muted">Engine</p>
                <p className="font-mono">{systemInfo.daemon_version}</p>
              </div>
              <div>
                <p className="text-muted">Negotiated API</p>
                <p className="font-mono">
                  {systemInfo.api_version} ({systemInfo.negotiated_api_version ?? "—"})
                </p>
              </div>
              <div>
                <p className="text-muted">OS / Arch</p>
                <p className="font-mono">
                  {systemInfo.operating_system} ({systemInfo.architecture})
                </p>
              </div>
              <div>
                <p className="text-muted">Docker Root</p>
                <p className="font-mono truncate">{systemInfo.docker_root_dir}</p>
              </div>
            </div>
          )}

          <div className="bg-card border border-hairline rounded-lg p-4 space-y-3 text-xs">
            <div className="flex items-center justify-between">
              <div>
                <h3 className="text-sm font-semibold">Two-Factor Authentication (TOTP)</h3>
                <p className="text-muted mt-0.5">
                  Compatible with Google Authenticator, Authy, 1Password, and Bitwarden.
                </p>
              </div>
              <span
                className={`px-2 py-0.5 rounded-full text-[11px] ${
                  currentUser.totp_enabled
                    ? "bg-ok/15 text-ok"
                    : "bg-[#3a3434] text-muted"
                }`}
              >
                {currentUser.totp_enabled ? "Enabled" : "Disabled"}
              </span>
            </div>

            {!totpSetup ? (
              <div className="flex gap-2">
                <button
                  onClick={async () => {
                    try {
                      const res = await api.totpSetup();
                      setTotpSetup(res);
                    } catch (e) {
                      onNotify("error", e instanceof Error ? e.message : "TOTP setup failed");
                    }
                  }}
                  className="px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white font-medium"
                >
                  {currentUser.totp_enabled ? "Rotate 2FA Secret" : "Enable TOTP 2FA"}
                </button>
                {currentUser.totp_enabled && (
                  <button
                    onClick={async () => {
                      await api.totpDisable();
                      onNotify("info", "2FA disabled — sign in again to refresh status");
                    }}
                    className="px-3 py-1.5 rounded bg-danger/20 text-danger border border-danger/40"
                  >
                    Disable 2FA
                  </button>
                )}
              </div>
            ) : (
              <div className="bg-[#1e1b1b] border border-hairline rounded p-3 space-y-2">
                <p className="text-muted">1. Add this Base32 secret to your authenticator app:</p>
                <p className="font-mono text-ok text-sm select-all">{totpSetup.secret}</p>
                <p className="text-[10px] font-mono text-muted break-all">
                  {totpSetup.otpauth_uri}
                </p>
                <p className="text-muted pt-1">2. Save these one-time recovery codes:</p>
                <div className="grid grid-cols-4 gap-1 font-mono text-[11px]">
                  {totpSetup.recovery_codes.map((c) => (
                    <span key={c} className="bg-card px-2 py-1 rounded border border-hairline">
                      {c}
                    </span>
                  ))}
                </div>
                <div className="flex items-center gap-2 pt-2">
                  <input
                    value={totpCode}
                    onChange={(e) => setTotpCode(e.target.value)}
                    placeholder="Enter 6-digit code"
                    className="bg-card border border-hairline rounded px-2.5 py-1.5 font-mono w-40 outline-none focus:border-ubuntu"
                  />
                  <button
                    onClick={async () => {
                      try {
                        await api.totpEnable(totpCode.trim());
                        setTotpSetup(null);
                        setTotpCode("");
                        onNotify("ok", "TOTP 2FA enabled!");
                      } catch (e) {
                        onNotify("error", e instanceof Error ? e.message : "Invalid code");
                      }
                    }}
                    className="px-3 py-1.5 rounded bg-ok text-black font-medium"
                  >
                    Verify & Activate
                  </button>
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {subTab === "users" && (
        <div className="space-y-3">
          {currentUser.role !== "admin" ? (
            <p className="text-xs text-muted">Admin role required to manage users.</p>
          ) : (
            <>
              <div className="bg-card border border-hairline rounded-lg p-3 flex flex-wrap gap-2 items-end text-xs">
                <input
                  value={newUserName}
                  onChange={(e) => setNewUserName(e.target.value)}
                  placeholder="username"
                  className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
                />
                <input
                  type="password"
                  value={newUserPass}
                  onChange={(e) => setNewUserPass(e.target.value)}
                  placeholder="password (8+ chars)"
                  className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
                />
                <select
                  value={newUserRole}
                  onChange={(e) => setNewUserRole(e.target.value)}
                  className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
                >
                  <option value="viewer">Viewer (read-only)</option>
                  <option value="operator">Operator (deploy/control)</option>
                  <option value="admin">Admin (full access)</option>
                </select>
                <button
                  onClick={async () => {
                    try {
                      await api.createUser(newUserName, newUserPass, newUserRole);
                      setNewUserName("");
                      setNewUserPass("");
                      onNotify("ok", "User created");
                      loadAll();
                    } catch (e) {
                      onNotify("error", e instanceof Error ? e.message : "Failed creating user");
                    }
                  }}
                  className="flex items-center gap-1 px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white"
                >
                  <Users className="w-3.5 h-3.5" /> Add User
                </button>
              </div>
              <div className="bg-card border border-hairline rounded-lg overflow-hidden">
                <table className="w-full text-xs">
                  <tbody className="divide-y divide-hairline">
                    {users.map((u) => (
                      <tr key={u.id}>
                        <td className="px-3 py-2 font-medium">{u.username}</td>
                        <td className="px-3 py-2">
                          <select
                            value={u.role}
                            onChange={async (e) => {
                              await api.updateUserRole(u.id, e.target.value);
                              loadAll();
                            }}
                            className="bg-[#221f1f] border border-hairline rounded px-2 py-0.5 text-[11px]"
                          >
                            <option value="viewer">viewer</option>
                            <option value="operator">operator</option>
                            <option value="admin">admin</option>
                          </select>
                        </td>
                        <td className="px-3 py-2 text-muted">
                          {u.totp_enabled ? "2FA on" : "2FA off"}
                        </td>
                        <td className="px-3 py-2 text-right">
                          {u.id !== currentUser.id && (
                            <button
                              onClick={async () => {
                                await api.deleteUser(u.id);
                                loadAll();
                              }}
                              className="p-1 text-muted hover:text-danger"
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                            </button>
                          )}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>
      )}

      {subTab === "sessions" && (
        <div className="bg-card border border-hairline rounded-lg overflow-hidden">
          <div className="px-3 py-2 border-b border-hairline flex items-center justify-between text-xs">
            <span className="font-semibold">Active Sessions ({sessions.length})</span>
            <button
              onClick={async () => {
                const res = await api.revokeAllSessions();
                onNotify("info", `Revoked ${res.revoked} other session(s)`);
                loadAll();
              }}
              className="px-2 py-1 rounded bg-danger/20 text-danger border border-danger/40"
            >
              Sign out other devices
            </button>
          </div>
          <table className="w-full text-xs">
            <tbody className="divide-y divide-hairline font-mono text-[11px]">
              {sessions.map((s) => (
                <tr key={s.id_prefix}>
                  <td className="px-3 py-2">
                    {s.ip_addr ?? "direct"}{" "}
                    {s.is_current && (
                      <span className="ml-1 text-[10px] text-ok font-sans">(this device)</span>
                    )}
                  </td>
                  <td className="px-3 py-2 text-muted truncate max-w-xs">
                    {s.user_agent ?? "unknown"}
                  </td>
                  <td className="px-3 py-2 text-muted">
                    {new Date(s.last_seen_at * 1000).toLocaleString()}
                  </td>
                  <td className="px-3 py-2 text-right">
                    {!s.is_current && (
                      <button
                        onClick={async () => {
                          await api.revokeSession(s.id_prefix);
                          loadAll();
                        }}
                        className="text-danger hover:underline font-sans"
                      >
                        Revoke
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {subTab === "tokens" && (
        <div className="space-y-3">
          <div className="bg-card border border-hairline rounded-lg p-3 flex flex-wrap gap-2 items-end text-xs">
            <input
              value={newTokName}
              onChange={(e) => setNewTokName(e.target.value)}
              placeholder="ci-deploy-bot"
              className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
            />
            <select
              value={newTokScope}
              onChange={(e) => setNewTokScope(e.target.value)}
              className="bg-[#221f1f] border border-hairline rounded px-2.5 py-1.5"
            >
              <option value="read">read</option>
              <option value="operate">operate</option>
              {currentUser.role === "admin" && <option value="admin">admin</option>}
            </select>
            <button
              disabled={!newTokName.trim()}
              onClick={async () => {
                try {
                  const res = await api.createToken(newTokName.trim(), newTokScope, 90);
                  setCreatedPlaintext(res.plaintext);
                  setNewTokName("");
                  loadAll();
                } catch (e) {
                  onNotify("error", e instanceof Error ? e.message : "Failed creating token");
                }
              }}
              className="flex items-center gap-1 px-3 py-1.5 rounded bg-ubuntu hover:bg-ubuntuHover text-white disabled:opacity-50"
            >
              <KeyRound className="w-3.5 h-3.5" /> Mint Token
            </button>
          </div>
          {createdPlaintext && (
            <div className="bg-ok/10 border border-ok/40 rounded-lg p-3 flex items-center justify-between gap-2 text-xs">
              <span className="font-mono break-all text-ok">
                Copy once: {createdPlaintext}
              </span>
              <button
                onClick={() => {
                  navigator.clipboard.writeText(createdPlaintext);
                  onNotify("ok", "Copied token");
                }}
                className="flex items-center gap-1 px-2 py-1 rounded bg-[#2c2828] border border-hairline shrink-0"
              >
                <Copy className="w-3 h-3" /> Copy
              </button>
            </div>
          )}
          <div className="bg-card border border-hairline rounded-lg overflow-hidden">
            <table className="w-full text-xs">
              <tbody className="divide-y divide-hairline">
                {tokens.map((t) => (
                  <tr key={t.id}>
                    <td className="px-3 py-2 font-medium">{t.name}</td>
                    <td className="px-3 py-2 font-mono text-ubuntu">{t.scope}</td>
                    <td className="px-3 py-2 text-muted font-mono text-[11px]">
                      {t.last_used_at
                        ? `Used ${new Date(t.last_used_at * 1000).toLocaleString()}`
                        : "Never used"}
                    </td>
                    <td className="px-3 py-2 text-right">
                      <button
                        onClick={async () => {
                          await api.revokeToken(t.id);
                          loadAll();
                        }}
                        className="text-danger hover:underline"
                      >
                        Revoke
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {subTab === "audit" && (
        <div className="bg-card border border-hairline rounded-lg overflow-hidden">
          <table className="w-full text-xs">
            <thead className="bg-[#262323] text-muted border-b border-hairline">
              <tr>
                <th className="text-left px-3 py-2">Time</th>
                <th className="text-left px-3 py-2">Action</th>
                <th className="text-left px-3 py-2">Target</th>
                <th className="text-left px-3 py-2">Host</th>
                <th className="text-left px-3 py-2">Outcome</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-hairline font-mono text-[11px]">
              {audits.map((l) => (
                <tr key={l.id}>
                  <td className="px-3 py-1.5 text-muted">
                    {new Date(l.created_at * 1000).toLocaleString()}
                  </td>
                  <td className="px-3 py-1.5">{l.action}</td>
                  <td className="px-3 py-1.5">{l.target ?? "-"}</td>
                  <td className="px-3 py-1.5 text-muted">{l.host_id ?? "-"}</td>
                  <td className={`px-3 py-1.5 ${l.outcome === "ok" ? "text-ok" : "text-danger"}`}>
                    <Check className="w-3 h-3 inline mr-1" />
                    {l.outcome}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
