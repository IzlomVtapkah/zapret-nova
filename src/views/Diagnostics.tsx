import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import { api } from "../api";
import type { DiagCheck } from "../types";
import { Icon } from "../components/Icon";
import { CheckIcon, Spinner } from "../components/Ui";

type Props = {
  t: Dict;
  checks: DiagCheck[] | null;
  running: boolean;
  onRun: () => void;
  onToast: (kind: "ok" | "err", text: string) => void;
};

function detail(id: string, data: Record<string, any>, t: Dict): string {
  switch (id) {
    case "engine":
      return data.installed
        ? `${t.settings.engineVersion}: ${data.version ?? "?"}${
            data.outdated ? ` · ${t.status.updateAvailable}: ${data.latest}` : ""
          }`
        : t.status.notInstalled;
    case "privileges":
      return data.elevated ? t.common.yes : t.common.no;
    case "runtime":
      return data.running ? `${t.common.running} · PID ${data.pid}` : t.common.stopped;
    case "service":
      return data.installed
        ? `${t.common.running}: ${data.state ?? t.common.unknown}`
        : t.diag.hints.notInstalled;
    case "windivert":
      if (!data.installed) return t.diag.hints.notInstalled;
      return data.state === "RUNNING" ? t.common.running : (data.state ?? t.common.unknown);
    case "bfe":
      return data.state === "RUNNING"
        ? t.common.running
        : data.state === "STOPPED"
          ? t.common.stopped
          : t.common.unknown;
    case "timestamps":
      return data.enabled === true
        ? t.common.yes
        : data.enabled === false
          ? t.common.no
          : t.common.unknown;
    case "proxy":
      return data.enabled ? (data.server ?? t.common.yes) : t.common.no;
    case "dns":
      return data.enabled ? t.common.yes : t.common.no;
    case "dnsIntegrity":
      if (data.spoofed) return t.diag.hints.dnsSpoofed;
      return Array.isArray(data.system) && data.system.length
        ? data.system.slice(0, 2).join(", ")
        : t.common.unknown;
    case "captive":
      return data.page ? String(data.page) : t.diag.noIssues;
    case "vpn":
      return data.items?.length ? data.items.join(", ") : t.diag.noIssues;
    case "path":
      return data.items?.length ? data.items.join(" · ") : t.diag.noIssues;
    case "conflicts":
      return data.items?.length ? data.items.join(", ") : t.diag.noIssues;
    case "connectivity":
      return `${data.summary?.ok}/${data.summary?.total}${
        data.summary?.avgMs ? ` · ${data.summary.avgMs} ${t.common.ms}` : ""
      }`;
    case "hosts":
      return data.entries?.length ? data.entries.join(" · ") : t.diag.noIssues;
    case "lists": {
      if (data.missing?.length) return data.missing.join(", ");
      if (typeof data.ipsetAgeDays === "number") {
        return t.diag.ipsetAge.replace("{d}", String(data.ipsetAgeDays));
      }
      return t.diag.noIssues;
    }
    default:
      return "";
  }
}

function hint(id: string, data: Record<string, any>, t: Dict): string | null {
  switch (id) {
    case "engine":
      if (!data.installed) return t.diag.hints.engineMissing;
      if (data.outdated) return t.diag.hints.engineOutdated;
      return null;
    case "privileges":
      return data.elevated ? null : t.diag.hints.noAdmin;
    case "runtime":
      return data.running ? null : t.diag.hints.notRunning;
    case "service":
      return data.installed ? null : t.diag.hints.noService;
    case "windivert":
      if (data.stuck) return t.diag.hints.windivertStuck;
      if (data.filePresent === false) return t.diag.hints.windivertFileMissing;
      return data.installed ? null : t.diag.hints.windivertMissing;
    case "bfe":
      return data.running ? null : t.diag.hints.bfeDown;
    case "timestamps":
      return data.enabled === false ? t.diag.hints.timestampsOff : null;
    case "proxy":
      return data.enabled ? t.diag.hints.proxyOn : null;
    case "dns":
      return data.enabled ? null : t.diag.hints.dnsOff;
    case "dnsIntegrity":
      if (data.spoofed) return t.diag.hints.dnsSpoofed;
      return Array.isArray(data.system) && data.system.length
        ? null
        : t.diag.hints.noDns;
    case "captive":
      return data.page ? t.diag.hints.captivePortal : null;
    case "vpn":
      return data.items?.length ? t.diag.hints.vpnOn : null;
    case "path":
      return data.items?.length ? t.diag.hints.pathBad : null;
    case "conflicts":
      return data.items?.length ? t.diag.hints.conflicts : null;
    case "connectivity":
      return data.summary?.ok === data.summary?.total ? null : t.diag.hints.connectivity;
    case "hosts":
      return data.entries?.length ? t.diag.hints.hosts : null;
    case "lists":
      if (data.missing?.length) return t.diag.hints.lists;
      if (typeof data.ipsetAgeDays === "number" && data.ipsetAgeDays > 45) {
        return t.diag.hints.ipsetStale;
      }
      return null;
    default:
      return null;
  }
}

export function DiagnosticsView({ t, checks, running, onRun, onToast }: Props) {
  const issues = checks?.filter((c) => c.level === "warn" || c.level === "error").length ?? 0;
  const [exporting, setExporting] = useState(false);

  const exportReport = async () => {
    setExporting(true);
    try {
      const path = await api.exportDiagnostics();
      onToast("ok", `${t.maint.exported} · ${path.split(/[\\/]/).pop() ?? path}`);
      await api.openFolder("exports");
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setExporting(false);
    }
  };

  // First visit: show results straight away instead of an empty screen.
  useEffect(() => {
    if (!checks && !running) onRun();
  }, []);

  return (
    <>
      <div className="toolbar" style={{ marginBottom: 16 }}>
        <button className="btn primary" onClick={onRun} disabled={running}>
          {running ? <Spinner /> : <Icon name="stethoscope" size={15} />}
          {running ? t.diag.running : t.diag.run}
        </button>
        {checks && (
          <button className="btn" onClick={exportReport} disabled={exporting}>
            {exporting ? <Spinner /> : <Icon name="download" size={15} />}
            {t.maint.exportDiag}
          </button>
        )}
        {checks && (
          <span className={`pill ${issues ? "warn" : "ok"}`} style={{ marginLeft: "auto" }}>
            {issues ? t.diag.issuesCount.replace("{n}", String(issues)) : t.diag.noIssues}
          </span>
        )}
      </div>

      {!checks && !running && <div className="empty">{t.diag.subtitle}</div>}

      <div className="list">
        {checks?.map((c) => {
          const h = hint(c.id, c.data, t);
          const title =
            (t.diag.checks as Record<string, string>)[c.id] ?? c.id;
          return (
            <div key={c.id} className={`check ${c.level}`}>
              <div className="check-icon">
                <CheckIcon level={c.level} />
              </div>
              <div style={{ minWidth: 0 }}>
                <div className="check-title">{title}</div>
                <div className="check-detail">{detail(c.id, c.data, t)}</div>
                {c.id === "connectivity" && Array.isArray(c.data.probes) && (
                  <div className="probe-grid">
                    {c.data.probes.map((p: any) => (
                      <span
                        key={p.key}
                        className={`probe ${
                          p.skipped ? "warn" : p.ok ? "ok" : p.kind === "quic" ? "warn" : "fail"
                        }`}
                        title={p.error ?? undefined}
                      >
                        {p.group === "custom" ? "★ " : ""}
                        {p.kind === "video" ? `${t.tune.video}: ` : ""}
                        {p.host}
                        {p.kind === "quic" ? " (QUIC)" : ""}
                        {p.skipped
                          ? ` · ${t.tune.videoUnverified}`
                          : p.ok
                            ? ` · ${p.ms} ${t.common.ms}${p.bytes ? ` · ${Math.round(p.bytes / 1024)} KB` : ""}`
                            : ` · ${p.error ?? "fail"}`}
                      </span>
                    ))}
                  </div>
                )}
                {h && <div className="check-hint">{h}</div>}
              </div>
              <span className={`pill ${c.level === "ok" ? "ok" : c.level === "info" ? "" : c.level === "warn" ? "warn" : "err"}`}>
                {(t.diag as any)[c.level] ?? c.level}
              </span>
            </div>
          );
        })}
      </div>
    </>
  );
}