import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import type { Release, Snapshot } from "../types";
import { Icon } from "../components/Icon";
import { Pill, Spinner, formatUptime } from "../components/Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  latest: Release | null;
  checking: boolean;
  engineStage: { stage: string; detail: string } | null;
  installing: boolean;
  toggling: boolean;
  hostLost: boolean;
  conflicts: string[];
  onToggle: () => void;
  onInstall: () => void;
  onCheckUpdate: () => void;
  onReconnect: () => void;
  onGo: (tab: string) => void;
};

export function StatusView({
  snap,
  t,
  latest,
  checking,
  engineStage,
  installing,
  toggling,
  hostLost,
  conflicts,
  onToggle,
  onInstall,
  onCheckUpdate,
  onReconnect,
  onGo,
}: Props) {
  const { runtime, engine, config, strategies } = snap;
  const [now, setNow] = useState(Date.now() / 1000);

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(id);
  }, []);

  const uptime = runtime.since ? Math.max(0, Math.floor(now - runtime.since)) : 0;
  const active = strategies.find((s) => s.id === (runtime.strategy ?? config.selectedStrategy));
  const outdated = !!(engine.version && latest && latest.version !== engine.version);
  const canStart = engine.installed && strategies.length > 0;

  return (
    <div className="status-grid">
      <section className={`card hero${runtime.running ? "" : " off"}`}>
        <div className="hero-top">
          <div>
            <div className="status-line">
              <span className={`dot ${runtime.running ? "ok live" : "warn"}`} />
              {toggling ? t.status.starting : runtime.running ? t.status.on : t.status.off}
            </div>
            <div className="status-sub">
              {active ? active.name : t.status.noStrategy}
              {runtime.running && (
                <>
                  {" · "}
                  {runtime.mode === "service"
                    ? t.status.modeService
                    : runtime.mode === "host"
                      ? t.status.modeHost
                      : t.status.mode}
                </>
              )}
            </div>
          </div>
          {runtime.running && (
            <Pill kind="ok" mono>
              PID {runtime.pid}
            </Pill>
          )}
        </div>

        {hostLost && (
          <div className="banner err" style={{ marginTop: 14 }}>
            <Icon name="alert" />
            <div>
              <b>{t.status.hostLost}</b>
              <div className="banner-actions">
                <button className="btn sm" onClick={onReconnect}>
                  {t.status.reconnect}
                </button>
              </div>
            </div>
          </div>
        )}

        <div className="power-wrap">
          <button
            className={`power${runtime.running ? " on" : ""}${toggling ? " busy" : ""}`}
            onClick={canStart ? onToggle : () => onGo("status")}
            disabled={toggling || (!canStart && !runtime.running)}
            title={runtime.running ? t.common.stop : t.common.start}
          >
            {toggling ? <Spinner /> : <Icon name="power" size={52} />}
          </button>
        </div>

        {!engine.installed ? (
          <div className="banner info">
            <Icon name="download" />
            <div>
              <b>{t.status.engineMissingTitle}</b>
              {t.status.engineMissingText}
              <div className="banner-actions">
                <button className="btn primary sm" onClick={onInstall} disabled={installing}>
                  {installing ? <Spinner /> : <Icon name="download" size={15} />}
                  {installing ? t.status.checking : t.status.download}
                </button>
              </div>
              {installing && engineStage && (
                <div className="result-meta">
                  {engineStage.stage} · {engineStage.detail}
                </div>
              )}
            </div>
          </div>
        ) : (
          <div className="metric-row">
            <div className="metric">
              <div className="metric-label">{t.status.strategy}</div>
              <div className="metric-value">
                {active ? active.name : "—"}
              </div>
            </div>
            <div className="metric">
              <div className="metric-label">{t.status.mode}</div>
              <div className="metric-value">
                {config.mode === "service" ? t.status.modeService : t.status.modeHost}
              </div>
            </div>
            <div className="metric">
              <div className="metric-label">{t.status.uptime}</div>
              <div className="metric-value uptime">
                {runtime.running ? formatUptime(uptime) : "—"}
              </div>
            </div>
            <div className="metric">
              <div className="metric-label">{t.status.engine}</div>
              <div className="metric-value">{engine.version ?? "—"}</div>
            </div>
          </div>
        )}
      </section>

      <div className="side-col">
        {conflicts.length > 0 && (
          <div className="banner warn">
            <Icon name="alert" />
            <div>
              <b>{t.status.conflict}</b>
              {t.status.conflictText}
              <div className="result-meta">{conflicts.join(", ")}</div>
              <div className="banner-actions">
                <button className="btn sm" onClick={() => onGo("diagnostics")}>
                  {t.status.fixConflicts}
                </button>
              </div>
            </div>
          </div>
        )}

        <div className="card engine-card">
          <div className="card-title">
            <Icon name="shield" size={16} />
            {t.status.engineCard}
            <span style={{ marginLeft: "auto" }}>
              <Pill kind={engine.installed ? "ok" : "warn"}>
                {engine.installed ? t.status.installed : t.status.notInstalled}
              </Pill>
            </span>
          </div>
          <div className="engine-version">{engine.version ?? "—"}</div>
          {latest && (
            <div style={{ marginTop: 6 }}>
              <Pill kind={outdated ? "warn" : "ok"}>
                {outdated ? `${t.status.updateAvailable}: ${latest.version}` : t.status.latest}
              </Pill>
            </div>
          )}
          <div className="engine-actions">
            <button className="btn sm" onClick={onCheckUpdate} disabled={checking}>
              {checking ? <Spinner dark /> : <Icon name="refresh" size={15} />}
              {t.settings.engineUpdate}
            </button>
            {engine.installed && (outdated || !latest) && (
              <button className="btn sm primary" onClick={onInstall} disabled={installing}>
                {installing ? <Spinner /> : <Icon name="download" size={15} />}
                {outdated ? t.status.update : t.settings.engineReinstall}
              </button>
            )}
          </div>
          {engine.installed && strategies.length > 0 && (
            <div className="field-hint" style={{ marginTop: 12 }}>
              {t.status.strategiesCount.replace("{n}", String(strategies.length))}
            </div>
          )}
        </div>

        <div className="card">
          <div className="card-title">
            <Icon name="wand" size={16} />
            {t.tune.title}
          </div>
          <p className="page-sub" style={{ marginBottom: 12 }}>
            {t.tune.subtitle}
          </p>
          <button className="btn block" onClick={() => onGo("tune")} disabled={!engine.installed}>
            {t.tune.start}
          </button>
        </div>
      </div>
    </div>
  );
}