import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { I18nContext, getDict } from "./i18n";
import type { AppRelease, Config, DiagCheck, QuickCheck, Release, Snapshot, UpdateScan } from "./types";
import { Icon } from "./components/Icon";
import { Spinner, formatUptime } from "./components/Ui";
import { Onboarding } from "./components/Onboarding";
import { StatusView } from "./views/Status";
import { StrategiesView } from "./views/Strategies";
import { TuneView, type TuneState } from "./views/Tune";
import { DiagnosticsView } from "./views/Diagnostics";
import { AssistantView } from "./views/Assistant";
import { TelegramView } from "./views/Telegram";
import { LogsView } from "./views/Logs";
import { SettingsView } from "./views/Settings";
import { UpdatesView } from "./views/Updates";

type Tab =
  | "status"
  | "strategies"
  | "tune"
  | "diagnostics"
  | "assistant"
  | "telegram"
  | "logs"
  | "updates"
  | "settings";

type Toast = { id: number; kind: "ok" | "err"; text: string };

const emptyTune: TuneState = {
  running: false,
  phase: "idle",
  index: 0,
  total: 0,
  currentId: null,
  partial: [],
  report: null,
  startedAt: null,
};

const TABS: Tab[] = [
  "status",
  "strategies",
  "tune",
  "diagnostics",
  "telegram",
  "logs",
  "updates",
  "settings",
];

function initialTab(): Tab {
  const wanted = new URLSearchParams(window.location.search).get("tab");
  return TABS.includes(wanted as Tab) ? (wanted as Tab) : "status";
}

export default function App() {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [tab, setTab] = useState<Tab>(initialTab);
  const [logs, setLogs] = useState<string[]>([]);
  const [latest, setLatest] = useState<Release | null>(null);
  const [checking, setChecking] = useState(false);
  const [installing, setInstalling] = useState(false);
  const [engineStage, setEngineStage] = useState<{ stage: string; detail: string } | null>(null);
  const [toggling, setToggling] = useState(false);
  const [applying, setApplying] = useState<string | null>(null);
  const [hostLost, setHostLost] = useState(false);
  const [tune, setTune] = useState<TuneState>(emptyTune);
  const [checks, setChecks] = useState<DiagCheck[] | null>(null);
  const [diagRunning, setDiagRunning] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [appRelease, setAppRelease] = useState<AppRelease | null>(null);
  const [appChecking, setAppChecking] = useState(false);
  const [appUpdating, setAppUpdating] = useState(false);
  const [updateScan, setUpdateScan] = useState<UpdateScan | null>(null);
  const [scanBusy, setScanBusy] = useState(false);
  const [updatingAll, setUpdatingAll] = useState(false);
  const [updateStage, setUpdateStage] = useState<{ component: string; stage: string } | null>(null);
  const [tgBusy, setTgBusy] = useState(false);
  const [rollbackBusy, setRollbackBusy] = useState(false);
  const [adminBusy, setAdminBusy] = useState(false);
  const [adminHidden, setAdminHidden] = useState(false);
  const [quick, setQuick] = useState<QuickCheck | null>(null);
  const [quickBusy, setQuickBusy] = useState(false);
  const [systemDark, setSystemDark] = useState(
    () => window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true,
  );
  const toastId = useRef(1);

  const toast = useCallback((kind: "ok" | "err", text: string) => {
    const id = toastId.current++;
    setToasts((t) => [...t, { id, kind, text }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), 4200);
  }, []);

  const locale = snap?.config.locale ?? "ru";
  const t = useMemo(() => getDict(locale), [locale]);
  const theme = snap?.config.theme ?? "dark";
  const effectiveTheme = theme === "system" ? (systemDark ? "dark" : "light") : theme;

  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    if (!mq) return;
    const onChange = () => setSystemDark(mq.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = effectiveTheme;
  }, [effectiveTheme]);

  const refresh = useCallback(async () => {
    try {
      const next = await api.snapshot();
      setSnap(next);
      setLogs(next.logs);
      // The app closed to install an update; say how it ended.
      if (next.updatedTo) {
        toast("ok", getDict(next.config.locale).updates.updated.replace("{v}", next.updatedTo));
        setAppRelease(null);
      } else if (next.updateFailed) {
        toast(
          "err",
          getDict(next.config.locale).updates.updateFailed.replace("{v}", next.updateFailed),
        );
      }
    } catch {
      /* transient during startup */
    }
  }, [toast]);

  useEffect(() => {
    refresh();
    const id = setInterval(refresh, 5000);
    return () => clearInterval(id);
  }, [refresh]);

  const checkAppUpdate = useCallback(
    async (silent: boolean) => {
      setAppChecking(true);
      try {
        const rel = await api.updateCheck();
        setAppRelease(rel.available ? rel : null);
        if (!silent) {
          toast(
            "ok",
            rel.available
              ? getDict(locale).updates.available.replace("{v}", rel.version)
              : getDict(locale).updates.latest,
          );
        }
      } catch (e) {
        if (!silent) toast("err", String(e));
      } finally {
        setAppChecking(false);
      }
    },
    [locale, toast],
  );

  const refreshUpdates = useCallback(
    async (silent = true) => {
      setScanBusy(true);
      try {
        const scan = await api.updatesScan();
        setUpdateScan(scan);
        setAppRelease(scan.app?.available ? scan.app : null);
        setLatest(scan.engineLatest);
        if (!silent) {
          const any = !!scan.app?.available || scan.engineAvailable || scan.tgAvailable;
          toast("ok", any ? t.center.found : t.center.upToDate);
        }
      } catch (e) {
        if (!silent) toast("err", String(e));
      } finally {
        setScanBusy(false);
      }
    },
    [t.center.found, t.center.upToDate, toast],
  );

  useEffect(() => {
    refreshUpdates(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    const setup = async () => {
      unlisteners.push(
        await listen<string>("engine-log", (ev) => {
          setLogs((prev) => {
            const next = [...prev, ev.payload];
            return next.length > 1500 ? next.slice(-1200) : next;
          });
        }),
      );
      unlisteners.push(
        await listen<{ stage: string; detail: string }>("engine-progress", (ev) => {
          setEngineStage(ev.payload);
        }),
      );
      unlisteners.push(
        await listen<any>("tune-progress", (ev) => {
          const p = ev.payload;
          setTune((prev) => {
            if (p.phase === "baseline") {
              return { ...prev, running: true, phase: "baseline", partial: [], startedAt: Date.now() };
            }
            if (p.phase === "testing") {
              return {
                ...prev,
                running: true,
                phase: "testing",
                index: p.index ?? 0,
                total: p.total ?? prev.total,
                currentId: p.id ?? null,
              };
            }
            if (p.phase === "result" && p.result) {
              return { ...prev, partial: [...prev.partial, p.result] };
            }
            if (p.phase === "confirm") {
              return { ...prev, running: true, phase: "confirm", currentId: p.id ?? null };
            }
            if (p.phase === "done") {
              return {
                ...prev,
                running: false,
                phase: "done",
                report: p.report ?? null,
                partial: p.report?.results ?? prev.partial,
              };
            }
            return prev;
          });
        }),
      );
      unlisteners.push(
        await listen("runtime-changed", () => {
          refresh();
        }),
      );
      unlisteners.push(
        await listen<{ ok: boolean; error?: string }>("tg-health", (ev) => {
          if (ev.payload.ok) {
            toast("ok", t.toasts.tgRestarted);
          } else if (ev.payload.error) {
            toast("err", ev.payload.error);
          }
          refresh();
        }),
      );
      unlisteners.push(
        await listen<number>("ipset-refreshed", () => {
          toast("ok", t.toasts.ipsetRefreshed);
        }),
      );
      unlisteners.push(
        await listen("host-lost", () => {
          setHostLost(true);
        }),
      );
      unlisteners.push(
        await listen<boolean>("compact-changed", (ev) => {
          setSnap((s) => (s ? { ...s, compact: ev.payload } : s));
        }),
      );
      unlisteners.push(
        await listen<string>("goto-tab", (ev) => {
          if (TABS.includes(ev.payload as Tab)) setTab(ev.payload as Tab);
        }),
      );
      unlisteners.push(
        await listen("updates-found", () => {
          refreshUpdates(true);
        }),
      );
      unlisteners.push(
        await listen<{ component: string; stage: string }>("update-progress", (ev) => {
          setUpdateStage(ev.payload);
        }),
      );
      unlisteners.push(
        await listen<QuickCheck>("quick-check-done", (ev) => {
          setQuick(ev.payload);
        }),
      );
    };
    setup();
    return () => unlisteners.forEach((fn) => fn());
  }, [refresh, refreshUpdates]);

  useEffect(() => {
    if (snap?.runtime.running) setHostLost(false);
  }, [snap?.runtime.running]);

  const patch = async (delta: Partial<Config>) => {
    try {
      const engineChanged =
        delta.engine !== undefined && !!snap && delta.engine !== snap.config.engine;
      const cfg = await api.setConfig(delta);
      setSnap((s) => (s ? { ...s, config: cfg } : s));
      if (engineChanged) {
        // Strategies, the engine card and any known update belong to the old
        // engine, so reload the whole snapshot instead of patching one field.
        setLatest(null);
        // Auto-tune results are engine-specific; drop them so classic results
        // are not mistaken for zapret2 ones (and vice versa).
        setTune(emptyTune);
        await refresh();
      }
    } catch (e) {
      toast("err", String(e));
    }
  };

  const toggle = async () => {
    if (!snap) return;
    if (snap.runtime.running) {
      setToggling(true);
      try {
        await api.stop();
        toast("ok", t.toasts.stopped);
      } catch (e) {
        toast("err", String(e));
      } finally {
        // Refresh either way: on failure the window must show the real state
        // instead of pretending the bypass went off.
        await refresh();
        setToggling(false);
      }
      return;
    }
    const id = snap.config.selectedStrategy ?? snap.strategies[0]?.id;
    if (!id) {
      toast("err", t.status.noStrategy);
      return;
    }
    setToggling(true);
    try {
      await api.start(id, snap.config.mode);
      await refresh();
      toast("ok", t.toasts.started);
    } catch (e) {
      toast("err", String(e));
    } finally {
      setToggling(false);
    }
  };

  const applyStrategy = async (id: string) => {
    if (!snap) return;
    setApplying(id);
    try {
      const outcome = await api.applySafe(id, snap.config.mode);
      await refresh();
      if (outcome.reverted) {
        toast("err", t.toasts.strategyReverted);
      } else if (!outcome.reachable) {
        toast("err", t.toasts.strategyNoConn);
      } else if (outcome.videoOk === false) {
        toast("err", t.toasts.strategyNoVideo);
      } else {
        toast("ok", t.toasts.started);
      }
    } catch (e) {
      toast("err", String(e));
      await refresh();
    } finally {
      setApplying(null);
    }
  };

  const installEngine = async () => {
    setInstalling(true);
    setEngineStage({ stage: "download", detail: "" });
    try {
      const next = await api.engineInstall(null);
      setSnap(next);
      setLogs(next.logs);
      toast("ok", t.toasts.engineInstalled);
      setLatest(null);
      await refreshUpdates(true);
    } catch (e) {
      toast("err", String(e));
    } finally {
      setInstalling(false);
      setEngineStage(null);
    }
  };

  const checkUpdate = async () => {
    setChecking(true);
    try {
      const rel = await api.engineCheck();
      setLatest(rel);
      if (snap?.engine.version && rel.version === snap.engine.version) {
        toast("ok", `${t.status.latest} · ${rel.version}`);
      }
    } catch (e) {
      toast("err", String(e));
    } finally {
      setChecking(false);
    }
  };

  const startTune = async () => {
    setTune({ ...emptyTune, running: true, phase: "baseline", startedAt: Date.now() });
    try {
      const report = await api.tune([]);
      setTune((prev) => ({ ...prev, running: false, phase: "done", report }));
      await refresh();
    } catch (e) {
      setTune((prev) => ({ ...prev, running: false, phase: "idle" }));
      toast("err", String(e));
    }
  };

  const cancelTune = async () => {
    await api.cancelTune();
    toast("ok", t.toasts.tuneCancelled);
  };

  const runDiag = async () => {
    setDiagRunning(true);
    try {
      setChecks(await api.diagnostics());
    } catch (e) {
      toast("err", String(e));
    } finally {
      setDiagRunning(false);
    }
  };

  const runQuickCheck = useCallback(async () => {
    setQuickBusy(true);
    try {
      setQuick(await api.quickCheck());
    } catch (e) {
      toast("err", String(e));
    } finally {
      setQuickBusy(false);
    }
  }, [toast]);

  const setCompact = async (on: boolean) => {
    try {
      await api.setCompact(on);
      setSnap((s) => (s ? { ...s, compact: on } : s));
    } catch (e) {
      toast("err", String(e));
    }
  };

  const installAppUpdate = async () => {
    if (!appRelease) return;
    setAppUpdating(true);
    try {
      await api.updateInstall(appRelease.url, appRelease.name, appRelease.version, appRelease.digest);
    } catch (e) {
      toast("err", String(e));
      setAppUpdating(false);
    }
  };

  const restartAsAdmin = async () => {
    setAdminBusy(true);
    try {
      await api.restartAdmin();
    } catch (e) {
      toast("err", String(e));
      setAdminBusy(false);
    }
  };

  const updateEverything = async () => {
    setUpdatingAll(true);
    setUpdateStage(null);
    try {
      await api.updateAll();
      toast("ok", t.center.done);
      await refreshUpdates(true);
      await refresh();
    } catch (e) {
      toast("err", String(e));
    } finally {
      setUpdatingAll(false);
      setUpdateStage(null);
    }
  };

  const installTg = async () => {
    setTgBusy(true);
    try {
      const next = await api.tgInstall();
      setSnap(next);
      toast("ok", t.toasts.tgInstalled);
      await refreshUpdates(true);
    } catch (e) {
      toast("err", String(e));
    } finally {
      setTgBusy(false);
    }
  };

  const rollbackEngine = async () => {
    setRollbackBusy(true);
    try {
      const next = await api.engineRollback();
      setSnap(next);
      setLogs(next.logs);
      toast("ok", t.center.done);
      await refreshUpdates(true);
    } catch (e) {
      toast("err", String(e));
    } finally {
      setRollbackBusy(false);
    }
  };

  const rollbackTg = async () => {
    setRollbackBusy(true);
    try {
      const next = await api.tgRollback();
      setSnap(next);
      toast("ok", t.center.done);
      await refreshUpdates(true);
    } catch (e) {
      toast("err", String(e));
    } finally {
      setRollbackBusy(false);
    }
  };

  const rollbackApp = async () => {
    const prev = updateScan?.appPrevious;
    if (!prev) return;
    setRollbackBusy(true);
    try {
      await api.updateInstall(prev.url, prev.name, prev.version, prev.digest);
    } catch (e) {
      toast("err", String(e));
      setRollbackBusy(false);
    }
  };

  if (!snap) {
    return (
      <div style={{ display: "grid", placeItems: "center", height: "100vh" }}>
        <div style={{ display: "flex", gap: 12, alignItems: "center", color: "var(--muted)" }}>
          <Spinner dark />
          {t.common.loading}
        </div>
      </div>
    );
  }

  if (snap.compact) {
    return (
      <I18nContext.Provider value={{ t, locale }}>
        <CompactBar
          snap={snap}
          t={t}
          toggling={toggling}
          onToggle={toggle}
          onExpand={() => setCompact(false)}
        />
      </I18nContext.Provider>
    );
  }

  const engineOutdated = updateScan
    ? updateScan.engineAvailable
    : !!(latest && snap.engine.version && latest.version !== snap.engine.version);
  const updateChip = appRelease
    ? { label: `v${appRelease.version}`, title: t.updates.chipApp, app: true }
    : engineOutdated && latest
      ? { label: latest.version, title: t.updates.chipEngine, app: false }
      : null;

  const nav: Array<{ id: Tab; label: string; icon: string; badge?: number }> = [
    { id: "status", label: t.nav.status, icon: "power" },
    { id: "strategies", label: t.nav.strategies, icon: "layers", badge: snap.strategies.length },
    { id: "tune", label: t.nav.tune, icon: "wand" },
    { id: "diagnostics", label: t.nav.diagnostics, icon: "stethoscope" },
    { id: "assistant", label: t.nav.assistant, icon: "wand" },
    { id: "telegram", label: t.nav.telegram, icon: "send" },
    { id: "logs", label: t.nav.logs, icon: "terminal" },
    { id: "updates", label: t.nav.updates, icon: "download" },
    { id: "settings", label: t.nav.settings, icon: "settings" },
  ];

  const headings: Record<Tab, { title: string; sub: string }> = {
    status: { title: t.nav.status, sub: t.tagline },
    strategies: { title: t.strategies.title, sub: t.strategies.subtitle },
    tune: { title: t.tune.title, sub: t.tune.subtitle },
    diagnostics: { title: t.diag.title, sub: t.diag.subtitle },
    assistant: { title: t.assistant.title, sub: t.assistant.subtitle },
    telegram: { title: t.telegram.title, sub: t.telegram.subtitle },
    logs: { title: t.logs.title, sub: t.logs.subtitle },
    updates: { title: t.center.title, sub: t.center.subtitle },
    settings: { title: t.settings.title, sub: "" },
  };

  return (
    <I18nContext.Provider value={{ t, locale }}>
      <div className="app">
        <aside className="sidebar">
          <div className="brand">
            <div className="brand-mark">
              <Icon name="bolt" size={20} />
            </div>
            <div>
              <div className="brand-title">{t.appName}</div>
              <div className="brand-sub">DPI bypass</div>
            </div>
          </div>

          <nav className="nav">
            {nav.map((n) => (
              <button
                key={n.id}
                className={`nav-item${tab === n.id ? " active" : ""}`}
                onClick={() => setTab(n.id)}
              >
                <Icon name={n.icon} size={17} />
                {n.label}
                {n.badge != null && n.badge > 0 && <span className="nav-badge">{n.badge}</span>}
                {n.id === "status" && snap.runtime.running && <span className="dot ok" />}
                {(n.id === "settings" || n.id === "updates") && updateChip && (
                  <span className="dot warn" />
                )}
              </button>
            ))}
          </nav>

          <div className="sidebar-footer">
            <div className="engine-chip">
              <span
                className={`dot ${snap.engine.installed ? (snap.runtime.running ? "ok live" : "ok") : "err"}`}
              />
              <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis" }}>
                {t.footer.engine} {snap.engine.version ?? "—"}
              </span>
            </div>
            <div className="lang-switch">
              <button className={locale === "ru" ? "on" : ""} onClick={() => patch({ locale: "ru" })}>
                RU
              </button>
              <button className={locale === "en" ? "on" : ""} onClick={() => patch({ locale: "en" })}>
                EN
              </button>
            </div>
          </div>
        </aside>

        <main className="main">
          <div className="page-head">
            <div>
              <h1 className="page-title">{headings[tab].title}</h1>
              {headings[tab].sub && <p className="page-sub">{headings[tab].sub}</p>}
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
              {updateChip && (
                <button
                  className="btn sm"
                  onClick={() => setTab("settings")}
                  title={updateChip.title}
                >
                  <Icon name="download" size={14} />
                  {updateChip.label}
                </button>
              )}
              {snap.runtime.running && (
                <span className="pill ok">
                  <span className="dot ok" />
                  {t.common.running}
                </span>
              )}
              <button
                className="btn sm ghost"
                onClick={() => setCompact(true)}
                title={t.compact.expand}
              >
                <Icon name="minimize" size={15} />
              </button>
            </div>
          </div>

          {!snap.elevated && !adminHidden && (
            <div className="banner warn" style={{ marginBottom: 16 }}>
              <Icon name="shield" size={18} />
              <div style={{ flex: 1 }}>
                <b>{t.admin.title}</b>
                <div>{t.admin.hint}</div>
                <div className="banner-actions">
                  <button className="btn sm" onClick={restartAsAdmin} disabled={adminBusy}>
                    {adminBusy ? <Spinner /> : <Icon name="power" size={14} />}
                    {t.admin.restart}
                  </button>
                  <button className="btn ghost sm" onClick={() => setAdminHidden(true)}>
                    {t.common.close}
                  </button>
                </div>
              </div>
            </div>
          )}

          {tab === "status" && (
            <StatusView
              snap={snap}
              t={t}
              latest={latest}
              checking={checking}
              engineStage={engineStage}
              installing={installing}
              toggling={toggling}
              hostLost={hostLost}
              conflicts={snap.conflicts ?? []}
              appRelease={appRelease}
              appUpdating={appUpdating}
              quick={quick}
              quickBusy={quickBusy}
              onQuickCheck={runQuickCheck}
              onToggle={toggle}
              onInstall={installEngine}
              onCheckUpdate={checkUpdate}
              onFileDiag={() => setTab("diagnostics")}
              onAppUpdate={installAppUpdate}
              onReconnect={async () => {
                try {
                  await api.reconnect();
                  setHostLost(false);
                  await refresh();
                } catch (e) {
                  toast("err", String(e));
                }
              }}
              onGo={(next) => setTab(next as Tab)}
            />
          )}

          {tab === "strategies" && (
            <StrategiesView
              snap={snap}
              t={t}
              applying={applying}
              onApply={applyStrategy}
              onToast={toast}
              onRefresh={refresh}
            />
          )}

          {tab === "tune" && (
            <TuneView
              snap={snap}
              t={t}
              tune={tune}
              applying={applying}
              onStart={startTune}
              onCancel={cancelTune}
              onApply={applyStrategy}
              onPatch={patch}
            />
          )}

          {tab === "diagnostics" && (
            <DiagnosticsView
              t={t}
              checks={checks}
              running={diagRunning}
              onRun={runDiag}
              onToast={toast}
            />
          )}

          {tab === "assistant" && (
            <AssistantView
              snap={snap}
              t={t}
              onToast={toast}
              onOpenSettings={() => setTab("settings")}
            />
          )}

          {tab === "telegram" && (
            <TelegramView
              snap={snap}
              t={t}
              onPatch={patch}
              onToast={toast}
              onRefresh={refresh}
            />
          )}

          {tab === "logs" && (
            <LogsView
              t={t}
              logs={logs}
              onClear={async () => {
                await api.clearLogs();
                setLogs([]);
              }}
            />
          )}

          {tab === "settings" && (
            <SettingsView
              snap={snap}
              t={t}
              onPatch={patch}
              onInstall={installEngine}
              onCheckUpdate={checkUpdate}
              installing={installing}
              onToast={toast}
              appRelease={appRelease}
              appChecking={appChecking}
              appUpdating={appUpdating}
              onCheckAppUpdate={() => checkAppUpdate(false)}
              onInstallAppUpdate={installAppUpdate}
              onConfigReplaced={(cfg) =>
                setSnap((s) => (s ? { ...s, config: cfg } : s))
              }
            />
          )}

          {tab === "updates" && (
            <UpdatesView
              snap={snap}
              t={t}
              scan={updateScan}
              scanBusy={scanBusy}
              updateStage={updateStage}
              updatingAll={updatingAll || rollbackBusy}
              appUpdating={appUpdating}
              engineInstalling={installing}
              tgBusy={tgBusy}
              onPatch={patch}
              onScan={() => refreshUpdates(false)}
              onUpdateAll={updateEverything}
              onUpdateApp={installAppUpdate}
              onUpdateEngine={installEngine}
              onUpdateTg={installTg}
              onRollbackApp={rollbackApp}
              onRollbackEngine={rollbackEngine}
              onRollbackTg={rollbackTg}
            />
          )}
        </main>

        {snap.config.onboarded === false && (
          <Onboarding
            snap={snap}
            t={t}
            quick={quick}
            quickBusy={quickBusy}
            installing={installing}
            onInstallEngine={installEngine}
            onStart={applyStrategy}
            onQuickCheck={runQuickCheck}
            onPatch={patch}
            onFinish={() => patch({ onboarded: true })}
          />
        )}

        <div className="toasts">
          {toasts.map((x) => (
            <div key={x.id} className={`toast ${x.kind}`}>
              <Icon name={x.kind === "ok" ? "check" : "alert"} size={16} />
              <span>{x.text}</span>
            </div>
          ))}
        </div>
      </div>
    </I18nContext.Provider>
  );
}

function CompactBar({
  snap,
  t,
  toggling,
  onToggle,
  onExpand,
}: {
  snap: Snapshot;
  t: ReturnType<typeof getDict>;
  toggling: boolean;
  onToggle: () => void;
  onExpand: () => void;
}) {
  const [now, setNow] = useState(Date.now() / 1000);
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now() / 1000), 1000);
    return () => clearInterval(id);
  }, []);

  const active = snap.strategies.find(
    (s) => s.id === (snap.runtime.strategy ?? snap.config.selectedStrategy),
  );
  const uptime = snap.runtime.since ? Math.max(0, Math.floor(now - snap.runtime.since)) : 0;

  return (
    <div className="compact" data-tauri-drag-region>
      <div className="compact-head" data-tauri-drag-region>
        <div className="status-line" style={{ fontSize: 15 }}>
          <span className={`dot ${snap.runtime.running ? "ok live" : "warn"}`} />
          {toggling ? t.status.starting : snap.runtime.running ? t.status.on : t.status.off}
        </div>
        <button className="btn ghost sm" onClick={onExpand} title={t.compact.expand}>
          <Icon name="maximize" size={15} />
        </button>
      </div>
      <div className="compact-body" data-tauri-drag-region>
        <div className="compact-strategy">{active ? active.name : t.status.noStrategy}</div>
        <div className="compact-uptime">
          {snap.runtime.running ? `${t.status.uptime} ${formatUptime(uptime)}` : snap.network.label}
        </div>
      </div>
      <div className="compact-actions">
        <button
          className={`btn sm ${snap.runtime.running ? "danger" : "primary"}`}
          onClick={onToggle}
          disabled={toggling}
        >
          {toggling ? <Spinner /> : <Icon name={snap.runtime.running ? "stop" : "power"} size={15} />}
          {snap.runtime.running ? t.common.stop : t.common.start}
        </button>
        <button className="btn sm" onClick={onExpand}>
          <Icon name="maximize" size={14} />
          {t.compact.expand}
        </button>
      </div>
    </div>
  );
}