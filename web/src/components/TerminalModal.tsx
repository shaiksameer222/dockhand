import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal as XTerm } from "@xterm/xterm";
import { Terminal, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { wsUrl } from "../lib/format";
import type { ContainerSummary } from "../lib/types";

interface TerminalModalProps {
  hostId: string;
  container: ContainerSummary;
  onClose: () => void;
}

export function TerminalModal({ hostId, container, onClose }: TerminalModalProps) {
  const elRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = elRef.current;
    if (!el) return;

    const term = new XTerm({
      cursorBlink: true,
      fontSize: 13,
      fontFamily: "JetBrains Mono, Ubuntu Mono, monospace",
      theme: {
        background: "#1b1919",
        foreground: "#f2eeec",
        cursor: "#e95420",
        selectionBackground: "rgba(233, 84, 32, 0.35)",
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(el);
    fit.fit();

    const url = wsUrl(
      `/api/v1/ws/exec/${encodeURIComponent(container.id)}?host=${encodeURIComponent(hostId)}`,
    );
    const ws = new WebSocket(url);
    ws.binaryType = "arraybuffer";

    const sendResize = () => {
      fit.fit();
      if (ws.readyState === WebSocket.OPEN) {
        ws.send(`\u0000${JSON.stringify({ type: "resize", cols: term.cols, rows: term.rows })}`);
      }
    };

    ws.onopen = () => {
      term.writeln(`\x1b[38;2;233;84;32m[dockhand]\x1b[0m Attached to ${container.name} (${container.short_id})`);
      sendResize();
    };
    ws.onmessage = (ev) => {
      if (ev.data instanceof ArrayBuffer) {
        term.write(new Uint8Array(ev.data));
      } else if (typeof ev.data === "string") {
        if (ev.data.startsWith("\u0000")) return;
        term.write(ev.data);
      }
    };
    ws.onerror = () => {
      term.writeln("\r\n\x1b[31m[connection error]\x1b[0m");
    };
    ws.onclose = () => {
      term.writeln("\r\n\x1b[90m[session closed]\x1b[0m");
    };

    const disp = term.onData((d) => {
      if (ws.readyState === WebSocket.OPEN) ws.send(d);
    });
    window.addEventListener("resize", sendResize);

    return () => {
      window.removeEventListener("resize", sendResize);
      disp.dispose();
      ws.close();
      term.dispose();
    };
  }, [hostId, container.id, container.name, container.short_id]);

  return (
    <div className="fixed inset-0 z-50 bg-black/70 flex items-center justify-center p-6">
      <div className="w-full max-w-4xl h-[75vh] bg-card border border-hairline rounded-lg flex flex-col overflow-hidden shadow-2xl">
        <div className="px-4 py-2.5 bg-chrome border-b border-hairline flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-medium">
            <Terminal className="w-4 h-4 text-ubuntu" />
            <span>{container.name}</span>
            <span className="text-xs font-mono text-muted">{container.short_id}</span>
          </div>
          <button
            onClick={onClose}
            className="text-muted hover:text-ink p-1 rounded hover:bg-[#3a3434]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
        <div ref={elRef} className="flex-1 bg-[#1b1919] p-2 overflow-hidden" />
      </div>
    </div>
  );
}
