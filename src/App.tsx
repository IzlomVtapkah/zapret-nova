import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { I18nContext, getDict } from "./i18n";
import type { Config, DiagCheck, Release, Snapshot } from "./types";
import { Icon } from "./components/Icon";
import { Spinner } from "./components/Ui";
import { StatusView } from "./views/Status";
import { StrategiesView } from "./views/Strategies";
import { TuneView, type TuneState } from "./views/Tune";
import { DiagnosticsView } from "./views/Diagnostics";
import { TelegramView } from "./views/Telegram";
import { LogsView } from "./views/Logs";
import { SettingsView } from "./views/Settings";

type Tab =
  | "status"
  | "strategies"
  | "tune"
  | "diagnostics"
  | "telegram"
  | "logs"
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
  const toastId = useRef(1);

  const toast = useCallback((kind: "ok" | "err", text: string) => {
    const id = toastId.current++;
    setToasts((t) => [...t, { id, kind, text }]);
    setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), 4200);
  }, []);

  const locale = snap?.config.locale ?? "ru";
  const t = useMemo(() => getDict(locale), [locale]);
  const theme = snap?.config.theme ?? "dark";

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);

  const refresh = useCallback(async () => {
    try {
      const next = await api.snapshot();
      setSnap(next);
      setLogs(next.logs);
    } catch {
      /* transient during startup */
    }
  }, []);

  useEffect(() => {
    refresh();
    const id = setInterval(refresh, 5000);
    return () => clearInterval(id);
  }, [refresh]);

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
        await listen("host-lost", () => {
          setHostLost(true);
        }),
      );
    };
    setup();
    return () => unlisteners.forEach((fn) => fn());
  }, [refresh]);

  useEffect(() => {
    if (snap?.runtime.running) setHostLost(false);
  }, [snap?.runtime.running]);

  const patch = async (delta: Partial<Config>) => {
    try {
      const cfg = await api.setConfig(delta);
      setSnap((s) => (s ? { ...s, config: cfg } : s));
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
        await refresh();
        toast("ok", t.toasts.stopped);
      } catch (e) {
        toast("err", String(e));
      } finally {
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
      await api.start(id, snap.config.mode);
      await refresh();
      toast("ok", t.toasts.started);
    } catch (e) {
      toast("err", String(e));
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

  const nav: Array<{ id: Tab; label: string; icon: string; badge?: number }> = [
    { id: "status", label: t.nav.status, icon: "power" },
    { id: "strategies", label: t.nav.strategies, icon: "layers", badge: snap.strategies.length },
    { id: "tune", label: t.nav.tune, icon: "wand" },
    { id: "diagnostics", label: t.nav.diagnostics, icon: "stethoscope" },
    { id: "telegram", label: t.nav.telegram, icon: "send" },
    { id: "logs", label: t.nav.logs, icon: "terminal" },
    { id: "settings", label: t.nav.settings, icon: "settings" },
  ];

  const headings: Record<Tab, { title: string; sub: string }> = {
    status: { title: t.nav.status, sub: t.tagline },
    strategies: { title: t.strategies.title, sub: t.strategies.subtitle },
    tune: { title: t.tune.title, sub: t.tune.subtitle },
    diagnostics: { title: t.diag.title, sub: t.diag.subtitle },
    telegram: { title: t.telegram.title, sub: t.telegram.subtitle },
    logs: { title: t.logs.title, sub: t.logs.subtitle },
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
            {snap.runtime.running && (
              <span className="pill ok">
                <span className="dot ok" />
                {t.common.running}
              </span>
            )}
          </div>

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
              onToggle={toggle}
              onInstall={installEngine}
              onCheckUpdate={checkUpdate}
              onReconnect={async () => {
                try {
                  await api.reconnect();
                  setHostLost(false);
                  await refresh();
                } catch (e) {
                  toast('err', String(e));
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
            />
          )}

          {tab === "diagnostics" && (
            <DiagnosticsView t={t} checks={checks} running={diagRunning} onRun={runDiag} />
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
            />
          )}
        </main>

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