import { useState } from "react";
import type { Dict } from "../i18n";
import type { Config, QuickCheck, Snapshot } from "../types";
import { Icon } from "./Icon";
import { Spinner, Switch } from "./Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  quick: QuickCheck | null;
  quickBusy: boolean;
  installing: boolean;
  onInstallEngine: () => void;
  onStart: (id: string) => Promise<void>;
  onQuickCheck: () => void;
  onPatch: (patch: Partial<Config>) => void;
  onFinish: () => void;
};

const STEPS = 3;

export function Onboarding({
  snap,
  t,
  quick,
  quickBusy,
  installing,
  onInstallEngine,
  onStart,
  onQuickCheck,
  onPatch,
  onFinish,
}: Props) {
  const [step, setStep] = useState(0);
  const [chosen, setChosen] = useState(
    snap.config.selectedStrategy ?? snap.strategies[0]?.id ?? "",
  );
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const startAndCheck = async () => {
    if (!chosen) return;
    setStarting(true);
    setError(null);
    try {
      await onStart(chosen);
      onQuickCheck();
    } catch (e) {
      setError(String(e));
    } finally {
      setStarting(false);
    }
  };

  const title =
    step === 0
      ? t.onboarding.stepStrategy
      : step === 1
        ? t.onboarding.stepCheck
        : t.onboarding.stepReady;

  return (
    <div className="overlay">
      <div className="modal" role="dialog" aria-modal="true">
        <div className="modal-head">
          <div style={{ flex: 1 }}>
            <div className="modal-kicker">
              {t.onboarding.step.replace("{n}", String(step + 1)).replace("{m}", String(STEPS))}
            </div>
            <h2 className="modal-title">{title}</h2>
          </div>
          <button className="btn ghost sm" onClick={onFinish} title={t.onboarding.skip}>
            <Icon name="x" size={16} />
          </button>
        </div>

        <div className="modal-body">
          {step === 0 && (
            <>
              <p className="page-sub" style={{ marginBottom: 14 }}>
                {t.onboarding.welcomeText}
              </p>
              {!snap.engine.installed ? (
                <div className="banner info">
                  <Icon name="download" />
                  <div style={{ flex: 1 }}>
                    <b>{t.status.engineMissingTitle}</b>
                    {t.status.engineMissingText}
                    <div className="banner-actions">
                      <button
                        className="btn primary sm"
                        onClick={onInstallEngine}
                        disabled={installing}
                      >
                        {installing ? <Spinner /> : <Icon name="download" size={15} />}
                        {installing ? t.status.checking : t.status.download}
                      </button>
                    </div>
                  </div>
                </div>
              ) : (
                <>
                  <p className="field-hint" style={{ marginBottom: 10 }}>
                    {t.onboarding.stepStrategyHint}
                  </p>
                  <div className="ob-list">
                    {snap.strategies.map((s) => (
                      <button
                        key={s.id}
                        className={`ob-item${chosen === s.id ? " on" : ""}`}
                        onClick={() => setChosen(s.id)}
                      >
                        <span className={`ob-radio${chosen === s.id ? " on" : ""}`} />
                        <span className="ob-name">
                          <b>{s.name}</b>
                          <span className="ob-group">{s.group}</span>
                        </span>
                        {s.features.slice(0, 2).map((f) => (
                          <span className="pill" key={f}>
                            {f}
                          </span>
                        ))}
                      </button>
                    ))}
                  </div>
                </>
              )}
            </>
          )}

          {step === 1 && (
            <>
              <p className="page-sub" style={{ marginBottom: 14 }}>
                {t.onboarding.stepCheckHint}
              </p>
              {!quick && (
                <button
                  className="btn primary"
                  onClick={startAndCheck}
                  disabled={starting || quickBusy || !chosen}
                >
                  {starting || quickBusy ? <Spinner /> : <Icon name="power" size={15} />}
                  {starting ? t.status.starting : t.onboarding.startAndCheck}
                </button>
              )}
              {error && (
                <div className="banner err" style={{ marginTop: 12 }}>
                  <Icon name="alert" />
                  <div>{error}</div>
                </div>
              )}
              {quick && (
                <div className="quick-list" style={{ marginTop: 4 }}>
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
                  <div
                    className={`banner ${
                      quick.summary.ok === quick.summary.total &&
                      quick.summary.videoOk !== false
                        ? "info"
                        : "warn"
                    }`}
                    style={{ marginTop: 10 }}
                  >
                    <Icon
                      name={
                        quick.summary.ok === quick.summary.total &&
                        quick.summary.videoOk !== false
                          ? "check"
                          : "alert"
                      }
                      size={16}
                    />
                    <div>
                      <b>
                        {quick.summary.videoOk === false
                          ? t.quick.videoFail
                          : quick.summary.ok === quick.summary.total
                            ? t.quick.okAll
                            : quick.summary.ok === 0
                              ? t.quick.failed
                              : t.quick.partial}
                      </b>
                      {quick.summary.ok < quick.summary.total && <div>{t.quick.suggest}</div>}
                    </div>
                  </div>
                </div>
              )}
            </>
          )}

          {step === 2 && (
            <>
              <p className="page-sub" style={{ marginBottom: 14 }}>
                {t.onboarding.stepReadyHint}
              </p>
              <div className="setting-row" style={{ padding: "0 0 4px" }}>
                <div className="setting-text">
                  <b>{t.settings.runAtLogin}</b>
                  <p>{t.settings.runAtLoginHint}</p>
                </div>
                <Switch
                  on={snap.config.runAtLogin}
                  onChange={(v) => onPatch({ runAtLogin: v })}
                />
              </div>
            </>
          )}
        </div>

        <div className="modal-foot">
          {step > 0 && (
            <button className="btn sm" onClick={() => setStep(step - 1)}>
              {t.onboarding.back}
            </button>
          )}
          <span style={{ flex: 1 }} />
          {step === 0 && (
            <button className="btn ghost sm" onClick={onFinish}>
              {t.onboarding.skip}
            </button>
          )}
          {step < 2 ? (
            <button
              className="btn primary sm"
              onClick={() => setStep(step + 1)}
              disabled={step === 0 && (!chosen || !snap.engine.installed)}
            >
              {t.onboarding.next}
              <Icon name="play" size={13} />
            </button>
          ) : (
            <button className="btn primary sm" onClick={onFinish}>
              <Icon name="check" size={15} />
              {t.onboarding.finish}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
