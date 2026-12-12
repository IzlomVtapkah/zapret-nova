import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import type { AppRelease, QuickCheck, Release, Snapshot } from "../types";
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
  appRelease: AppRelease | null;
  appUpdating: boolean;
  quick: QuickCheck | null;
  quickBusy: boolean;
  onToggle: () => void;
  onInstall: () => void;
  onCheckUpdate: () => void;
  onFileDiag: () => void;
  onAppUpdate: () => void;
  onReconnect: () => void;
  onQuickCheck: () => void;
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
  appRelease,
  appUpdating,
  quick,
  quickBusy,
  onToggle,
  onInstall,
  onCheckUpdate,
  onFileDiag,
  onAppUpdate,
  onReconnect,
  onQuickCheck,
  onGo,
}: Props) {
  const { runtime, engine, config, strategies, stats, availability, network } = snap;
  const [now, setNow] = useState(Date.now() / 1000);

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(id);
  }, []);

  const uptime = runtime.since ? Math.max(0, Math.floor(now - runtime.since)) : 0;
  const active = strategies.find((s) => s.id === (runtime.strategy ?? config.selectedStrategy));
  const outdated = !!(engine.version && latest && latest.version !== engine.version);
  const canStart = engine.installed && strategies.length > 0;
  const totalUptime = stats.totalSeconds + (runtime.running ? uptime : 0);
  const hasFailures = stats.outages > 0;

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
        <div className="card">
          <div className="card-title">
            <Icon name="search" size={16} />
            {t.quick.title}
            {quick && (
              <span style={{ marginLeft: "auto" }}>
                <Pill
                  kind={
                    quick.summary.ok === quick.summary.total && quick.summary.videoOk !== false
                      ? "ok"
                      : quick.summary.ok === 0
                        ? "err"
                        : "warn"
                  }
                >
                  {quick.summary.ok}/{quick.summary.total}
                </Pill>
              </span>
            )}
          </div>
          <button
            className="btn sm block"
            onClick={onQuickCheck}
            disabled={quickBusy || !engine.installed}
          >
            {quickBusy ? <Spinner /> : <Icon name="search" size={15} />}
            {quickBusy ? t.quick.running : t.quick.run}
          </button>
          {quick ? (
            <div className="quick-list">
              {quick.probes.map((p) => (
                <div className="quick-row" key={p.key} title={p.error ?? undefined}>
                  <span
                    className={`dot ${
                      p.skipped ? "warn" : p.ok ? "ok" : p.kind === "quic" ? "warn" : "err"
                    }`}
                  />
                  <span className="quick-host">
                    {p.kind === "video" ? `${t.tune.video} · ` : ""}
                    {p.host}
                    {p.kind === "quic" ? " (QUIC)" : ""}
                  </span>
                  <span className="quick-ms mono">
                    {p.skipped
                      ? "—"
                      : p.ok && p.ms != null
                        ? `${p.ms} ms`
                        : p.ok
                          ? "ok"
                          : "fail"}
                  </span>
                </div>
              ))}
              {quick.summary.ok < quick.summary.total || quick.summary.videoOk === false ? (
                <div className="banner warn" style={{ marginTop: 10 }}>
                  <Icon name="alert" size={16} />
                  <div style={{ flex: 1 }}>
                    <b>
                      {quick.summary.videoOk === false
                        ? t.quick.videoFail
                        : quick.summary.ok === 0
                          ? t.quick.failed
                          : t.quick.partial}
                    </b>
                    <div>{t.quick.suggest}</div>
                    <div className="banner-actions">
                      <button className="btn sm" onClick={() => onGo("strategies")}>
                        {t.quick.pick}
                      </button>
                    </div>
                  </div>
                </div>
              ) : (
                <div className="field-hint quick-ok">
                  <Icon name="check" size={13} /> {t.quick.okAll}
                </div>
              )}
            </div>
          ) : (
            <div className="field-hint" style={{ marginTop: 10 }}>
              {t.quick.hint}
            </div>
          )}
        </div>

        {appRelease && (
          <div className="banner info">
            <Icon name="download" />
            <div>
              <b>{t.updates.bannerTitle}</b>
              {t.updates.available.replace("{v}", appRelease.version)}
              <div className="banner-actions">
                <button className="btn primary sm" onClick={onAppUpdate} disabled={appUpdating}>
                  {appUpdating ? <Spinner /> : <Icon name="download" size={15} />}
                  {appUpdating ? t.updates.downloading : t.updates.install}
                </button>
              </div>
            </div>
          </div>
        )}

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

        <div className="card">
          <div className="card-title">
            <Icon name="activity" size={16} />
            {t.stats.title}
            <span style={{ marginLeft: "auto" }}>
              <Pill kind={hasFailures ? "warn" : "ok"}>
                {hasFailures ? `${stats.outages} ${t.stats.outages.toLowerCase()}` : t.stats.noOutages}
              </Pill>
            </span>
          </div>
          <div className="stat-grid">
            <div className="stat">
              <div className="metric-label">{t.stats.total}</div>
              <div className="stat-value">{totalUptime > 0 ? formatUptime(totalUptime) : "—"}</div>
            </div>
            <div className="stat">
              <div className="metric-label">{t.stats.starts}</div>
              <div className="stat-value">{stats.starts}</div>
            </div>
            <div className="stat">
              <div className="metric-label">{t.stats.restarts}</div>
              <div className="stat-value">{stats.restarts}</div>
            </div>
            <div className="stat">
              <div className="metric-label">{t.stats.outages}</div>
              <div className="stat-value">{stats.outages}</div>
            </div>
          </div>
          <div className="spark-head">
            <span>{t.stats.availability}</span>
            <span className="mono">{network.label}</span>
          </div>
          <div className="spark">
            {availability.length === 0 ? (
              <span className="field-hint">{t.common.loading}</span>
            ) : (
              availability.map((ok, i) => (
                <i key={i} className={ok ? "ok" : "fail"} title={ok ? t.common.yes : t.common.no} />
              ))
            )}
          </div>
          {stats.lastOutage && (
            <div className="field-hint" style={{ marginTop: 8 }}>
              {t.stats.lastOutage}:{" "}
              {new Date(stats.lastOutage * 1000).toLocaleString()}
            </div>
          )}
          <button className="btn sm block" style={{ marginTop: 12 }} onClick={onFileDiag}>
            <Icon name="stethoscope" size={14} />
            {t.diag.title}
          </button>
        </div>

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
          <div className="field-hint">
            {snap.config.engine === "zapret2"
              ? t.settings.engineNext
              : t.settings.engineClassic}
          </div>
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