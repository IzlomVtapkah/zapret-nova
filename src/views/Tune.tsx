import type { Dict } from "../i18n";
import type { Config, Snapshot, TuneReport, TuneResult } from "../types";
import { Icon } from "../components/Icon";
import { Pill, Spinner, Switch } from "../components/Ui";

export type TuneState = {
  running: boolean;
  phase: "idle" | "baseline" | "testing" | "confirm" | "done";
  index: number;
  total: number;
  currentId: string | null;
  partial: TuneResult[];
  report: TuneReport | null;
  startedAt: number | null;
};

type Props = {
  snap: Snapshot;
  t: Dict;
  tune: TuneState;
  applying: string | null;
  onStart: () => void;
  onCancel: () => void;
  onApply: (id: string) => void;
  onPatch: (patch: Partial<Config>) => void;
};

function groupLabel(group: string, t: Dict): string {
  switch (group) {
    case "youtube":
      return "YouTube";
    case "video":
      return t.tune.video;
    case "discord":
      return "Discord";
    case "google":
      return "Google";
    case "cloudflare":
      return "Cloudflare";
    case "custom":
      return "★";
    default:
      return group;
  }
}

function ScoreRow({
  rank,
  result,
  t,
  best,
  onApply,
  applying,
}: {
  rank: number;
  result: TuneResult;
  t: Dict;
  best: boolean;
  onApply: (id: string) => void;
  applying: string | null;
}) {
  const videoProbe = result.probes.find((p) => p.kind === "video");
  const videoSkipped = videoProbe?.skipped === true;
  const videoError = videoProbe?.error ?? null;
  return (
    <div className={`result${best ? " best" : ""}`}>
      <div className="rank">{rank}</div>
      <div style={{ minWidth: 0 }}>
        <div className="strategy-name" style={{ fontSize: 13.5 }}>
          {result.id}
          {best && <span className="pill ok">{t.common.best}</span>}
        </div>
        <div className="bar">
          <i style={{ width: `${Math.max(2, result.score)}%` }} />
        </div>
        <div className="result-meta">
          {result.summary.ok}/{result.summary.total} ·{" "}
          {result.summary.avgMs != null ? `${result.summary.avgMs} ${t.common.ms}` : "—"}
          {result.speedKbps != null ? ` · ${Math.round(result.speedKbps)} ${t.common.kbps}` : ""}
          {result.error ? ` · ${result.error}` : ""}
        </div>
        <div className="probe-groups">
          {result.summary.groups
            ?.filter((g) => g.group !== "custom")
            .map((g) => (
              <Pill key={g.group} kind={g.ok === g.total ? "ok" : g.ok === 0 ? "err" : "warn"}>
                {groupLabel(g.group, t)} {g.ok}/{g.total}
              </Pill>
            ))}
          {result.summary.quicOk != null && (
            <Pill
              kind={result.summary.quicOk ? "ok" : "warn"}
              title={
                result.summary.quicOk
                  ? "UDP/443 (QUIC) проходит"
                  : "UDP/443 (QUIC) блокируется — браузер перейдёт на TCP"
              }
            >
              QUIC: {result.summary.quicOk ? t.tune.quicOk : t.tune.quicBlocked}
            </Pill>
          )}
          {videoSkipped && (
            <Pill kind="warn" title={videoError ?? undefined}>
              {t.tune.video}: {t.tune.videoUnverified}
            </Pill>
          )}
        </div>
      </div>
      <div className="dots">
        {result.probes.map((p) => (
          <i
            key={p.key}
            className={`${
              p.skipped ? "skip" : p.ok ? "ok" : p.kind === "quic" ? "warn" : "fail"
            }${p.kind === "video" ? " wide" : ""}`}
            title={`${p.kind === "video" ? `${t.tune.video}: ` : p.kind === "quic" ? "QUIC: " : ""}${
              p.host
            }${p.ms != null ? ` · ${p.ms} ${t.common.ms}` : ""}${
              p.bytes != null ? ` · ${Math.round(p.bytes / 1024)} KB` : ""
            }${p.error ? ` · ${p.error}` : ""}`}
          />
        ))}
      </div>
      <div style={{ textAlign: "right" }}>
        <div className="result-score">{Math.round(result.score)}</div>
        <button
          className="btn sm ghost"
          style={{ marginTop: 6 }}
          onClick={() => onApply(result.id)}
          disabled={applying !== null || !!result.error}
        >
          {applying === result.id ? <Spinner dark /> : t.common.apply}
        </button>
      </div>
    </div>
  );
}

export function TuneView({ snap, t, tune, applying, onStart, onCancel, onApply, onPatch }: Props) {
  const report = tune.report ?? snap.config.lastTune;
  const results = tune.running ? tune.partial : report?.results ?? [];
  const bestId = report?.best ?? null;
  const progress =
    tune.phase === "baseline"
      ? 3
      : tune.phase === "confirm"
        ? 100
        : tune.total > 0
          ? Math.round(((tune.index + (tune.running ? 0.5 : 1)) / tune.total) * 100)
          : 0;

  return (
    <>
      <div className="card" style={{ marginBottom: 18 }}>
        <div className="tune-hero">
          <div style={{ minWidth: 0 }}>
            <div className="card-title" style={{ marginBottom: 6 }}>
              <Icon name="wand" size={16} />
              {t.tune.start}
            </div>
            <p className="page-sub" style={{ margin: 0 }}>
              {t.tune.note}
            </p>
            <div className="setting-row" style={{ paddingTop: 12 }}>
              <div className="setting-text">
                <b>{t.tune.engine}</b>
                <p>{t.tune.engineHint}</p>
              </div>
              <div
                style={{
                  display: "flex",
                  flexDirection: "column",
                  gap: 6,
                  alignItems: "flex-end",
                }}
              >
                <div className="segmented">
                  <button
                    className={snap.config.engine !== "zapret2" ? "on" : ""}
                    disabled={tune.running}
                    onClick={() => onPatch({ engine: "zapret" })}
                  >
                    {t.settings.engineClassic}
                  </button>
                  <button
                    className={snap.config.engine === "zapret2" ? "on" : ""}
                    disabled={tune.running}
                    onClick={() => onPatch({ engine: "zapret2" })}
                  >
                    {t.settings.engineNext}
                  </button>
                </div>
                <span className="mono" style={{ fontSize: 12, color: "var(--muted)" }}>
                  {snap.config.engine === "zapret2"
                    ? "zapret2 · winws2"
                    : `${t.settings.engineClassic} · winws`}
                  {" · "}
                  {snap.engine.version ?? "—"}
                </span>
              </div>
            </div>
            <div className="setting-row" style={{ paddingTop: 12 }}>
              <div className="setting-text">
                <b>{t.tune.customOnly}</b>
                <p>{t.tune.customOnlyHint}</p>
              </div>
              <Switch
                on={snap.config.tuneCustomOnly}
                onChange={(v) => onPatch({ tuneCustomOnly: v })}
              />
            </div>
            {tune.running && (
              <>
                <div className="progress">
                  <i style={{ width: `${Math.min(100, progress)}%` }} />
                </div>
                <div className="tune-live">
                  <span>
                    {tune.phase === "baseline"
                      ? t.tune.baseline
                      : tune.phase === "confirm"
                        ? t.tune.confirm
                        : `${t.tune.testing} ${tune.currentId ?? ""}`}
                  </span>
                  <span className="uptime">
                    {tune.phase === "baseline" || tune.phase === "confirm"
                      ? "…"
                      : `${Math.min(tune.index + 1, tune.total)} ${t.tune.of} ${tune.total}`}
                  </span>
                </div>
              </>
            )}
            {!tune.running && report && (
              <div className="tune-live">
                <span>
                  {t.tune.noBypass}: {report.baseline.ok}/{report.baseline.total}
                </span>
                <span>
                  {t.tune.done}
                  {report.cancelled ? " · остановлено" : ""}
                </span>
              </div>
            )}
          </div>
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {tune.running ? (
              <button className="btn danger" onClick={onCancel}>
                <Icon name="stop" size={15} />
                {t.tune.cancel}
              </button>
            ) : (
              <button
                className="btn primary"
                onClick={onStart}
                disabled={!snap.engine.installed || snap.strategies.length === 0}
              >
                <Icon name="play" size={15} />
                {t.tune.start}
              </button>
            )}
            {!tune.running && bestId && (
              <button
                className="btn"
                onClick={() => onApply(bestId)}
                disabled={applying !== null}
              >
                {t.common.applyBest}
              </button>
            )}
          </div>
        </div>
      </div>

      {results.length === 0 && !tune.running ? (
        <div className="empty">{t.tune.empty}</div>
      ) : (
        <>
          <div className="toolbar" style={{ marginBottom: 10 }}>
            <div className="card-title" style={{ margin: 0 }}>
              {t.tune.results}
            </div>
            {report?.best && (
              <span className="pill ok" style={{ marginLeft: "auto" }}>
                {t.tune.bestNote}: {report.best}
              </span>
            )}
            {report?.best && report.confirmed != null && (
              <Pill kind={report.confirmed ? "ok" : "warn"}>
                {report.confirmed ? t.tune.confirmed : t.tune.unconfirmed}
              </Pill>
            )}
          </div>
          <div className="list">
            {results.map((r, i) => (
              <ScoreRow
                key={r.id}
                rank={i + 1}
                result={r}
                t={t}
                best={r.id === bestId}
                onApply={onApply}
                applying={applying}
              />
            ))}
          </div>
          {!tune.running && report && report.best == null && (
            <div className="banner warn" style={{ marginTop: 16 }}>
              <Icon name="alert" />
              <div>{t.tune.allFailed}</div>
            </div>
          )}
        </>
      )}
    </>
  );
}