import type { Dict } from "../i18n";
import type { Config, Snapshot, UpdateScan } from "../types";
import { Icon } from "../components/Icon";
import { Spinner, Switch } from "../components/Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  scan: UpdateScan | null;
  scanBusy: boolean;
  updateStage: { component: string; stage: string } | null;
  updatingAll: boolean;
  appUpdating: boolean;
  engineInstalling: boolean;
  tgBusy: boolean;
  onPatch: (patch: Partial<Config>) => void;
  onScan: () => void;
  onUpdateAll: () => void;
  onUpdateApp: () => void;
  onUpdateEngine: () => void;
  onUpdateTg: () => void;
  onRollbackApp: () => void;
  onRollbackEngine: () => void;
  onRollbackTg: () => void;
};

function formatStamp(value: number | null): string | null {
  if (!value) return null;
  const date = new Date(value * 1000);
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleString();
}

function Row({
  t,
  icon,
  name,
  hint,
  current,
  latest,
  available,
  installed,
  error,
  children,
}: {
  t: Dict;
  icon: string;
  name: string;
  hint: string;
  current: string | null;
  latest: string | null;
  available: boolean;
  installed: boolean;
  error: string | null;
  children: React.ReactNode;
}) {
  return (
    <div className="setting-row">
      <div className="setting-text">
        <b>
          <Icon name={icon} size={14} /> {name}
        </b>
        <p>{hint}</p>
        <p className="mono" style={{ fontFamily: "var(--mono)" }}>
          {current ?? "—"}
          {available && latest ? ` → ${latest}` : ""}
        </p>
        {error && (
          <p className="field-hint" style={{ color: "var(--danger)", margin: 0 }}>
            {t.center.scanError.replace("{e}", error)}
          </p>
        )}
      </div>
      <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
        <span className={`pill${available ? " warn" : installed ? " ok" : ""}`}>
          {available && latest
            ? t.center.available.replace("{v}", latest)
            : installed
              ? t.center.actual
              : t.center.notInstalled}
        </span>
        {children}
      </div>
    </div>
  );
}

export function UpdatesView({
  snap,
  t,
  scan,
  scanBusy,
  updateStage,
  updatingAll,
  appUpdating,
  engineInstalling,
  tgBusy,
  onPatch,
  onScan,
  onUpdateAll,
  onUpdateApp,
  onUpdateEngine,
  onUpdateTg,
  onRollbackApp,
  onRollbackEngine,
  onRollbackTg,
}: Props) {
  const appCurrent = scan?.app?.current ?? snap.appVersion;
  const appLatest = scan?.app?.version ?? null;
  const appAvailable = !!scan?.app?.available;
  const engineCurrent = scan?.engineCurrent ?? snap.engine.version;
  const engineLatest = scan?.engineLatest?.version ?? null;
  const engineAvailable = !!scan?.engineAvailable;
  const tgInstalled = scan?.tgInstalled ?? snap.tg.installed;
  const tgCurrent = scan?.tgCurrent ?? snap.tg.version;
  const tgLatest = scan?.tgLatest?.version ?? null;
  const tgAvailable = !!scan?.tgAvailable;

  const anyAvailable = appAvailable || engineAvailable || tgAvailable;
  const busy = updatingAll || appUpdating || engineInstalling || tgBusy;
  const lastCheck = formatStamp(snap.config.lastUpdateCheck);
  const stageName =
    updateStage?.component === "engine"
      ? t.center.engine
      : updateStage?.component === "tg"
        ? t.center.tg
        : t.center.app;

  const prevApp = scan?.appPrevious ?? null;
  const prevEngine = scan?.enginePrev ?? null;
  const prevTg = scan?.tgPrev ?? null;
  const anyRollback = !!(prevApp || prevEngine || prevTg);

  return (
    <>
      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="download" size={16} />
          {t.center.title}
          <span style={{ marginLeft: "auto", display: "flex", gap: 8 }}>
            <button className="btn ghost sm" onClick={onScan} disabled={scanBusy}>
              {scanBusy ? <Spinner /> : <Icon name="refresh" size={14} />}
              {scanBusy ? t.center.checking : t.center.check}
            </button>
          </span>
        </div>
        <p className="field-hint" style={{ marginBottom: 8 }}>
          {t.center.subtitle}
        </p>

        <Row
          t={t}
          icon="bolt"
          name={t.center.app}
          hint={t.center.appHint}
          current={`v${appCurrent}`}
          latest={appLatest ? `v${appLatest}` : null}
          available={appAvailable}
          installed
          error={scan?.appError ?? null}
        >
          {appAvailable && (
            <button className="btn sm primary" onClick={onUpdateApp} disabled={busy}>
              {t.center.update}
            </button>
          )}
        </Row>

        <Row
          t={t}
          icon="layers"
          name={t.center.engine}
          hint={t.center.engineHint}
          current={engineCurrent}
          latest={engineLatest}
          available={engineAvailable}
          installed={snap.engine.installed}
          error={scan?.engineError ?? null}
        >
          {engineAvailable && (
            <button className="btn sm primary" onClick={onUpdateEngine} disabled={busy}>
              {t.center.update}
            </button>
          )}
        </Row>

        <Row
          t={t}
          icon="send"
          name={t.center.tg}
          hint={t.center.tgHint}
          current={tgCurrent}
          latest={tgLatest}
          available={tgAvailable}
          installed={tgInstalled}
          error={scan?.tgError ?? null}
        >
          {tgAvailable && tgInstalled && (
            <button className="btn sm primary" onClick={onUpdateTg} disabled={busy}>
              {t.center.update}
            </button>
          )}
        </Row>

        <div
          style={{
            display: "flex",
            gap: 12,
            alignItems: "center",
            paddingTop: 16,
            flexWrap: "wrap",
          }}
        >
          <button
            className="btn primary"
            onClick={onUpdateAll}
            disabled={!anyAvailable || busy || scanBusy}
          >
            {updatingAll ? <Spinner /> : <Icon name="download" size={15} />}
            {updatingAll ? t.center.updatingAll : t.center.updateAll}
          </button>
          {updateStage && (
            <span className="result-meta" style={{ margin: 0 }}>
              {t.center.working.replace("{v}", stageName)}
            </span>
          )}
          {!anyAvailable && !scanBusy && (
            <span className="result-meta" style={{ margin: 0 }}>
              {t.center.upToDate}
            </span>
          )}
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="clock" size={16} />
          {t.center.autoTitle}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.center.autoEnable}</b>
            <p>{t.center.autoHint}</p>
          </div>
          <Switch
            on={snap.config.updateCheckEnabled}
            onChange={(v) => onPatch({ updateCheckEnabled: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.center.autoInterval}</b>
            <p>
              {t.center.lastCheck}: {lastCheck ?? t.center.never}
            </p>
          </div>
          <div className="segmented">
            {[6, 12, 24].map((hours) => (
              <button
                key={hours}
                className={snap.config.updateCheckInterval === hours ? "on" : ""}
                disabled={!snap.config.updateCheckEnabled}
                onClick={() => onPatch({ updateCheckInterval: hours })}
              >
                {hours} {t.center.hours}
              </button>
            ))}
          </div>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="history" size={16} />
          {t.center.rollback}
        </div>
        <p className="field-hint" style={{ marginBottom: 8 }}>
          {t.center.rollbackHint}
        </p>
        {anyRollback ? (
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            {prevApp && (
              <button className="btn sm" onClick={onRollbackApp} disabled={busy}>
                <Icon name="arrow-left" size={14} />
                {t.center.rollbackApp.replace("{v}", prevApp.version)}
              </button>
            )}
            {prevEngine && (
              <button className="btn sm" onClick={onRollbackEngine} disabled={busy}>
                <Icon name="arrow-left" size={14} />
                {t.center.rollbackEngine.replace("{v}", prevEngine)}
              </button>
            )}
            {prevTg && (
              <button className="btn sm" onClick={onRollbackTg} disabled={busy}>
                <Icon name="arrow-left" size={14} />
                {t.center.rollbackTg.replace("{v}", prevTg)}
              </button>
            )}
          </div>
        ) : (
          <span className="field-hint">{t.center.noRollback}</span>
        )}
      </div>
    </>
  );
}
