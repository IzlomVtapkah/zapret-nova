import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import { api } from "../api";
import type { AppRelease, Config, NetworkProfile, Snapshot } from "../types";
import { Icon } from "../components/Icon";
import { Switch, Spinner } from "../components/Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  onPatch: (patch: Partial<Config>) => void;
  onInstall: () => void;
  onCheckUpdate: () => void;
  installing: boolean;
  onToast: (kind: "ok" | "err", text: string) => void;
  appRelease: AppRelease | null;
  appChecking: boolean;
  appUpdating: boolean;
  onCheckAppUpdate: () => void;
  onInstallAppUpdate: () => void;
  onConfigReplaced: (cfg: Config) => void;
};

type ListKind = "domains" | "exclude-domains" | "exclude-ips";

const fileBase = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function SettingsView({
  snap,
  t,
  onPatch,
  onInstall,
  onCheckUpdate,
  installing,
  onToast,
  appRelease,
  appChecking,
  appUpdating,
  onCheckAppUpdate,
  onInstallAppUpdate,
  onConfigReplaced,
}: Props) {
  const [listsOpen, setListsOpen] = useState(false);
  const [kind, setKind] = useState<ListKind>("domains");
  const [draft, setDraft] = useState("");
  const [loadedKind, setLoadedKind] = useState<ListKind | null>(null);
  const [sitesDraft, setSitesDraft] = useState(snap.config.customSites.join("\n"));
  const [hostsOpen, setHostsOpen] = useState(false);
  const [hostsText, setHostsText] = useState("");
  const [hostsPath, setHostsPath] = useState("");
  const [hostsBusy, setHostsBusy] = useState(false);
  const [killing, setKilling] = useState(false);
  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [intervalDraft, setIntervalDraft] = useState(String(snap.config.watchdogInterval));
  const [hotkeyDraft, setHotkeyDraft] = useState(snap.config.hotkey);
  const [tweaksBusy, setTweaksBusy] = useState(false);

  useEffect(() => {
    setSitesDraft(snap.config.customSites.join("\n"));
  }, [snap.config.customSites.join("\n")]);

  useEffect(() => {
    setIntervalDraft(String(snap.config.watchdogInterval));
  }, [snap.config.watchdogInterval]);

  useEffect(() => {
    setHotkeyDraft(snap.config.hotkey);
  }, [snap.config.hotkey]);

  const saveSites = () => {
    const list = sitesDraft
      .split(/[\s,;]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    onPatch({ customSites: list });
    onToast("ok", t.common.saved);
  };

  const saveInterval = () => {
    const n = Number(intervalDraft);
    const value = Number.isFinite(n)
      ? Math.min(900, Math.max(10, Math.round(n)))
      : snap.config.watchdogInterval;
    setIntervalDraft(String(value));
    if (value !== snap.config.watchdogInterval) onPatch({ watchdogInterval: value });
  };

  const saveHotkey = () => {
    const value = hotkeyDraft.trim();
    if (!value) {
      setHotkeyDraft(snap.config.hotkey);
      return;
    }
    if (value !== snap.config.hotkey) onPatch({ hotkey: value });
  };

  const loadHosts = async () => {
    setHostsBusy(true);
    try {
      const res = await api.hostsRead();
      if (res.ok && typeof res.text === "string") {
        setHostsText(res.text);
        setHostsPath(res.path ?? "");
      } else {
        onToast("err", res.error ?? t.toasts.error);
      }
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setHostsBusy(false);
    }
  };

  const saveHosts = async () => {
    setHostsBusy(true);
    try {
      const res = await api.hostsSave(hostsText);
      if (res.ok) onToast("ok", t.toasts.hostsSaved);
      else onToast("err", res.error ?? t.toasts.error);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setHostsBusy(false);
    }
  };

  const backupHosts = async () => {
    setHostsBusy(true);
    try {
      const res = await api.hostsBackup();
      if (res.ok) onToast("ok", t.toasts.hostsBackedUp);
      else onToast("err", res.error ?? t.toasts.error);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setHostsBusy(false);
    }
  };

  const restoreHosts = async () => {
    setHostsBusy(true);
    try {
      const res = await api.hostsRestore();
      if (res.ok) {
        onToast("ok", t.toasts.hostsRestored);
        await loadHosts();
      } else {
        onToast("err", res.error ?? t.toasts.error);
      }
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setHostsBusy(false);
    }
  };

  const killWinws = async () => {
    setKilling(true);
    try {
      await api.forceCleanup();
      onToast("ok", t.toasts.winwsKilled);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setKilling(false);
    }
  };

  const removeEngine = async () => {
    if (!window.confirm(t.settings.removeEngineConfirm)) return;
    setBusyAction("engine-remove");
    try {
      await api.engineRemove();
      onToast("ok", t.settings.removeEngineDone);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const removeDriver = async () => {
    if (!window.confirm(t.settings.removeDriverHint)) return;
    setBusyAction("driver-remove");
    try {
      await api.driverRemove();
      onToast("ok", t.settings.removeDriverDone);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const clearTraces = async () => {
    setBusyAction("traces");
    try {
      await api.tracesClear();
      onToast("ok", t.settings.tracesDone);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const testAssistant = async () => {
    setBusyAction("ai");
    try {
      await api.aiAsk([{ role: "user", content: t.settings.aiTestPrompt }], null);
      onToast("ok", t.settings.aiTestOk);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const verifyEngine = async () => {
    setBusyAction("verify");
    try {
      const health = await api.engineVerify();
      if (health.problems.length) {
        onToast("err", `${t.settings.engineProblems}: ${health.problems.join("; ")}`);
      } else {
        onToast("ok", t.settings.engineOk);
      }
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const repairEngine = async () => {
    if (!window.confirm(t.settings.engineRepairHint)) return;
    setBusyAction("repair");
    try {
      await api.engineRepair();
      onToast("ok", t.settings.engineRepairDone);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const refreshIpset = async () => {
    setBusyAction("ipset");
    try {
      const count = await api.ipsetRefresh();
      onToast("ok", t.settings.ipsetDone.replace("{n}", String(count)));
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const exportDiag = async () => {
    setBusyAction("diag");
    try {
      const path = await api.exportDiagnostics();
      onToast("ok", `${t.maint.exported} · ${fileBase(path)}`);
      await api.openFolder("exports");
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const backupConfig = async () => {
    setBusyAction("backup");
    try {
      const path = await api.configExport();
      onToast("ok", t.maint.exportedPath.replace("{p}", fileBase(path)));
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const importConfig = async () => {
    setBusyAction("import");
    try {
      const cfg = await api.configImport();
      onConfigReplaced(cfg);
      onToast("ok", t.maint.imported);
    } catch (e) {
      const msg = String(e);
      if (!/отмен|cancel/i.test(msg)) onToast("err", msg);
    } finally {
      setBusyAction(null);
    }
  };

  const resetConfig = async () => {
    if (!window.confirm(t.maint.resetConfirm)) return;
    setBusyAction("reset");
    try {
      const cfg = await api.configReset();
      onConfigReplaced(cfg);
      onToast("ok", t.maint.resetDone);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const cleanDiscord = async () => {
    setBusyAction("discord");
    try {
      const res = await api.discordClean();
      onToast("ok", t.maint.discordDone.replace("{mb}", (res.freedBytes / 1048576).toFixed(1)));
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const testNotification = async () => {
    try {
      await api.notifyTest();
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const applyTweaks = async (patch: Partial<Config>) => {
    const doh = patch.dohEnabled ?? snap.config.dohEnabled;
    const ipv6 = patch.ipv6Disabled ?? snap.config.ipv6Disabled;
    onPatch(patch);
    setTweaksBusy(true);
    try {
      await api.applyNetworkTweaks(doh, ipv6);
      onToast("ok", t.common.saved);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setTweaksBusy(false);
    }
  };

  const profiles = snap.config.networkProfiles;
  const setProfiles = (next: NetworkProfile[]) => onPatch({ networkProfiles: next });

  const addProfile = () => {
    const strategy = snap.config.selectedStrategy ?? snap.strategies[0]?.id;
    if (!strategy) {
      onToast("err", t.profiles.needStrategy);
      return;
    }
    const id =
      (globalThis.crypto as any)?.randomUUID?.() ?? `${Date.now()}-${Math.random()}`;
    const ssid = snap.network.ssid ?? "";
    const subnet = snap.network.subnet ?? "";
    const name = snap.network.label === "—" ? t.profiles.current : snap.network.label;
    setProfiles([...profiles, { id, name, ssid, subnet, strategy, enabled: true }]);
    onToast("ok", t.profiles.added);
  };

  const updateProfile = (id: string, patch: Partial<NetworkProfile>) =>
    setProfiles(profiles.map((p) => (p.id === id ? { ...p, ...patch } : p)));

  const removeProfile = (id: string) =>
    setProfiles(profiles.filter((p) => p.id !== id));

  useEffect(() => {
    if (hostsOpen && !hostsText) loadHosts();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hostsOpen]);

  useEffect(() => {
    if (!listsOpen) return;
    let cancelled = false;
    api
      .readList(kind)
      .then((text) => {
        if (!cancelled) {
          setDraft(text);
          setLoadedKind(kind);
        }
      })
      .catch(() => void 0);
    return () => {
      cancelled = true;
    };
  }, [kind, listsOpen]);

  const saveList = async () => {
    try {
      await api.writeList(kind, draft);
      onToast("ok", t.common.saved);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const listTitle: Record<ListKind, string> = {
    domains: t.settings.domains,
    "exclude-domains": t.settings.excludeDomains,
    "exclude-ips": t.settings.excludeIps,
  };

  return (
    <>
      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="globe" size={16} />
          {t.settings.appearance}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.language}</b>
            <p>{t.settings.languageHint}</p>
          </div>
          <div className="segmented">
            <button
              className={snap.config.locale === "ru" ? "on" : ""}
              onClick={() => onPatch({ locale: "ru" })}
            >
              Русский
            </button>
            <button
              className={snap.config.locale === "en" ? "on" : ""}
              onClick={() => onPatch({ locale: "en" })}
            >
              English
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.theme}</b>
            <p>{t.settings.themeHint}</p>
          </div>
          <div className="segmented">
            <button
              className={snap.config.theme === "dark" ? "on" : ""}
              onClick={() => onPatch({ theme: "dark" })}
            >
              {t.settings.dark}
            </button>
            <button
              className={snap.config.theme === "light" ? "on" : ""}
              onClick={() => onPatch({ theme: "light" })}
            >
              {t.settings.light}
            </button>
            <button
              className={snap.config.theme === "system" ? "on" : ""}
              onClick={() => onPatch({ theme: "system" })}
            >
              {t.settings.system}
            </button>
          </div>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="settings" size={16} />
          {t.settings.behavior}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.startMode}</b>
            <p>{t.settings.startModeHint}</p>
          </div>
          <div className="segmented">
            <button
              className={snap.config.mode === "host" ? "on" : ""}
              onClick={() => onPatch({ mode: "host" })}
            >
              {t.status.modeHost}
            </button>
            <button
              className={snap.config.mode === "service" ? "on" : ""}
              onClick={() => onPatch({ mode: "service" })}
            >
              {t.status.modeService}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.closeToTray}</b>
            <p>{t.settings.closeToTrayHint}</p>
          </div>
          <Switch
            on={snap.config.closeToTray}
            onChange={(v) => onPatch({ closeToTray: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.startMinimized}</b>
            <p>{t.settings.startMinimizedHint}</p>
          </div>
          <Switch
            on={snap.config.startMinimized}
            onChange={(v) => onPatch({ startMinimized: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.runAtLogin}</b>
            <p>{t.settings.runAtLoginHint}</p>
          </div>
          <Switch
            on={snap.config.runAtLogin}
            onChange={(v) => onPatch({ runAtLogin: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.ipset}</b>
            <p>{t.settings.ipsetHint}</p>
          </div>
          <Switch
            on={snap.config.ipsetEnabled}
            onChange={(v) => onPatch({ ipsetEnabled: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.gameFilter}</b>
            <p>{t.settings.gameFilterHint}</p>
          </div>
          <Switch
            on={snap.config.gameFilter}
            onChange={(v) => onPatch({ gameFilter: v })}
          />
        </div>
        {snap.config.gameFilter && (
          <>
            <div style={{ display: "flex", gap: 12, paddingTop: 14 }}>
              <div className="field" style={{ flex: 1, marginBottom: 0 }}>
                <label className="field-label">{t.settings.tcp}</label>
                <input
                  className="input mono"
                  value={snap.config.gameTcp}
                  onChange={(e) => onPatch({ gameTcp: e.target.value })}
                />
              </div>
              <div className="field" style={{ flex: 1, marginBottom: 0 }}>
                <label className="field-label">{t.settings.udp}</label>
                <input
                  className="input mono"
                  value={snap.config.gameUdp}
                  onChange={(e) => onPatch({ gameUdp: e.target.value })}
                />
              </div>
            </div>
            <div className="field-hint" style={{ marginTop: 8 }}>
              {t.settings.gamePortsHint}
            </div>
          </>
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="globe" size={16} />
          {t.settings.networkTweaks}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.doh}</b>
            <p>{t.settings.dohHint}</p>
          </div>
          <Switch
            on={snap.config.dohEnabled}
            onChange={(v) => applyTweaks({ dohEnabled: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.ipv6}</b>
            <p>{t.settings.ipv6Hint}</p>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            {tweaksBusy && <Spinner />}
            <Switch
              on={snap.config.ipv6Disabled}
              onChange={(v) => applyTweaks({ ipv6Disabled: v })}
            />
          </div>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="bolt" size={16} />
          {t.hotkey.title}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.hotkey.enable}</b>
            <p>{t.hotkey.hint}</p>
          </div>
          <Switch
            on={snap.config.hotkeyEnabled}
            onChange={(v) => onPatch({ hotkeyEnabled: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.hotkey.combo}</b>
            <p>{t.hotkey.example}</p>
          </div>
          <input
            className="input mono"
            style={{ width: 190 }}
            value={hotkeyDraft}
            disabled={!snap.config.hotkeyEnabled}
            onChange={(e) => setHotkeyDraft(e.target.value)}
            onBlur={saveHotkey}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            }}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.notifications.title}</b>
            <p>{t.notifications.hint}</p>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <button className="btn sm" onClick={testNotification}>
              {t.notifications.test}
            </button>
            <Switch
              on={snap.config.notifications}
              onChange={(v) => onPatch({ notifications: v })}
            />
          </div>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="activity" size={16} />
          {t.watchdog.title}
          <span style={{ marginLeft: "auto" }}>
            <span className={`pill ${snap.config.watchdogEnabled ? "ok" : ""}`}>
              {snap.config.watchdogEnabled ? t.watchdog.on : t.watchdog.off}
            </span>
          </span>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.watchdog.enable}</b>
            <p>{t.watchdog.hint}</p>
          </div>
          <Switch
            on={snap.config.watchdogEnabled}
            onChange={(v) => onPatch({ watchdogEnabled: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.watchdog.interval}</b>
            <p>{t.watchdog.intervalHint}</p>
          </div>
          <input
            className="input mono"
            type="number"
            min={10}
            max={900}
            style={{ width: 110 }}
            value={intervalDraft}
            disabled={!snap.config.watchdogEnabled}
            onChange={(e) => setIntervalDraft(e.target.value)}
            onBlur={saveInterval}
            onKeyDown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            }}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.watchdog.switchStrategy}</b>
            <p>{t.watchdog.switchHint}</p>
          </div>
          <Switch
            on={snap.config.watchdogSwitch}
            onChange={(v) => onPatch({ watchdogSwitch: v })}
          />
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="clock" size={16} />
          {t.schedule.title}
          <span style={{ marginLeft: "auto" }}>
            <span className={`pill${snap.config.scheduleEnabled ? " ok" : ""}`}>
              {snap.config.scheduleEnabled
                ? `${snap.config.scheduleOn} – ${snap.config.scheduleOff}`
                : t.watchdog.off}
            </span>
          </span>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.schedule.enable}</b>
            <p>{t.schedule.hint}</p>
          </div>
          <Switch
            on={snap.config.scheduleEnabled}
            onChange={(v) => onPatch({ scheduleEnabled: v })}
          />
        </div>
        <div style={{ display: "flex", gap: 12, paddingTop: 4 }}>
          <div className="field" style={{ flex: 1, marginBottom: 0 }}>
            <label className="field-label">{t.schedule.from}</label>
            <input
              type="time"
              className="input mono"
              value={snap.config.scheduleOn}
              disabled={!snap.config.scheduleEnabled}
              onChange={(e) => {
                if (e.target.value) onPatch({ scheduleOn: e.target.value });
              }}
            />
          </div>
          <div className="field" style={{ flex: 1, marginBottom: 0 }}>
            <label className="field-label">{t.schedule.to}</label>
            <input
              type="time"
              className="input mono"
              value={snap.config.scheduleOff}
              disabled={!snap.config.scheduleEnabled}
              onChange={(e) => {
                if (e.target.value) onPatch({ scheduleOff: e.target.value });
              }}
            />
          </div>
        </div>
        {snap.config.scheduleOn === snap.config.scheduleOff && (
          <div className="field-hint" style={{ marginTop: 8 }}>
            {t.schedule.same}
          </div>
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="globe" size={16} />
          {t.profiles.title}
          <button className="btn sm primary" style={{ marginLeft: "auto" }} onClick={addProfile}>
            <Icon name="download" size={14} />
            {t.profiles.add}
          </button>
        </div>
        <p className="field-hint" style={{ marginBottom: 12 }}>
          {t.profiles.hint} {t.profiles.addHint}
        </p>
        <div className="result-meta" style={{ marginBottom: 12 }}>
          {t.profiles.current}: {snap.network.label}
          {snap.network.ssid ? ` · ${t.profiles.ssid}: ${snap.network.ssid}` : ""}
          {snap.network.subnet ? ` · ${t.profiles.subnet}: ${snap.network.subnet}` : ""}
        </div>
        {profiles.length === 0 ? (
          <div className="field-hint">{t.profiles.empty}</div>
        ) : (
          <div className="profile-list">
            {profiles.map((p) => (
              <div className="profile-row" key={p.id}>
                <div className="profile-main">
                  <input
                    className="input"
                    value={p.name}
                    placeholder={t.profiles.name}
                    onChange={(e) => updateProfile(p.id, { name: e.target.value })}
                  />
                  <div className="profile-net">
                    {p.ssid ? `${t.profiles.ssid}: ${p.ssid}` : ""}
                    {p.ssid && p.subnet ? " · " : ""}
                    {p.subnet ? `${t.profiles.subnet}: ${p.subnet}` : ""}
                    {!p.ssid && !p.subnet ? t.profiles.current : ""}
                  </div>
                </div>
                <select
                  className="input"
                  value={p.strategy}
                  onChange={(e) => updateProfile(p.id, { strategy: e.target.value })}
                >
                  {snap.strategies.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                  {!snap.strategies.some((s) => s.id === p.strategy) && (
                    <option value={p.strategy}>{p.strategy}</option>
                  )}
                </select>
                <Switch
                  on={p.enabled}
                  onChange={(v) => updateProfile(p.id, { enabled: v })}
                />
                <button
                  className="btn sm danger"
                  onClick={() => removeProfile(p.id)}
                  title={t.profiles.remove}
                >
                  <Icon name="trash" size={14} />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="layers" size={16} />
          {t.settings.engineSection}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.engineChoice}</b>
            <p>{t.settings.engineChoiceHint}</p>
          </div>
          <div className="segmented">
            <button
              className={snap.config.engine !== "zapret2" ? "on" : ""}
              onClick={() => onPatch({ engine: "zapret" })}
            >
              {t.settings.engineClassic}
            </button>
            <button
              className={snap.config.engine === "zapret2" ? "on" : ""}
              onClick={() => onPatch({ engine: "zapret2" })}
            >
              {t.settings.engineNext}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.engineVersion}</b>
            <p className="mono" style={{ fontFamily: "var(--mono)" }}>
              {snap.engine.version ?? "—"}
            </p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn sm" onClick={onCheckUpdate}>
              {t.settings.engineUpdate}
            </button>
            <button className="btn sm primary" onClick={onInstall} disabled={installing}>
              {snap.engine.installed ? t.settings.engineReinstall : t.status.download}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.enginePath}</b>
            <p className="mono" style={{ fontFamily: "var(--mono)", wordBreak: "break-all" }}>
              {snap.engine.path}
            </p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button
              className="btn sm"
              onClick={() => {
                api
                  .openFolder(snap.config.engine === "zapret2" ? "engine2" : "engine")
                  .catch((e) => onToast("err", String(e)));
              }}
            >
              <Icon name="folder" size={14} />
              {t.common.open}
            </button>
            <button className="btn sm" onClick={() => api.openFolder("logs").catch((e) => onToast("err", String(e)))}>
              <Icon name="terminal" size={14} />
              {t.settings.logFolder}
            </button>
          </div>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="download" size={16} />
          {t.updates.title}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.updates.current}</b>
            <p className="mono">v{snap.appVersion}</p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn sm" onClick={onCheckAppUpdate} disabled={appChecking}>
              {appChecking ? <Spinner /> : <Icon name="refresh" size={14} />}
              {t.updates.check}
            </button>
            {appRelease && (
              <button
                className="btn sm primary"
                onClick={onInstallAppUpdate}
                disabled={appUpdating}
              >
                {appUpdating ? <Spinner /> : <Icon name="download" size={14} />}
                {appUpdating ? t.updates.downloading : t.updates.install}
              </button>
            )}
          </div>
        </div>
        <p className="field-hint" style={{ margin: 0 }}>
          {appRelease
            ? t.updates.available.replace("{v}", appRelease.version)
            : t.updates.hint}
        </p>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title" style={{ cursor: "pointer" }} onClick={() => setListsOpen((v) => !v)}>
          <Icon name="copy" size={16} />
          {t.settings.lists}
          <span style={{ marginLeft: "auto", color: "var(--muted)", fontSize: 12 }}>
            {listsOpen ? "−" : "+"}
          </span>
        </div>
        {listsOpen && (
          <>
            <p className="field-hint" style={{ marginBottom: 12 }}>
              {t.settings.listsHint}
            </p>
            <div className="segmented" style={{ marginBottom: 12 }}>
              {(Object.keys(listTitle) as ListKind[]).map((k) => (
                <button
                  key={k}
                  className={kind === k ? "on" : ""}
                  onClick={() => setKind(k)}
                >
                  {listTitle[k]}
                </button>
              ))}
            </div>
            <textarea
              className="input mono"
              value={loadedKind === kind ? draft : ""}
              onChange={(e) => setDraft(e.target.value)}
              spellCheck={false}
            />
            <div style={{ display: "flex", gap: 8, marginTop: 10 }}>
              <button className="btn sm primary" onClick={saveList}>
                {t.common.save}
              </button>
              <button
                className="btn sm"
                onClick={() =>
                  api
                    .readList(kind)
                    .then((text) => setDraft(text))
                    .catch((e) => onToast("err", String(e)))
                }
              >
                {t.common.refresh}
              </button>
            </div>
          </>
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="globe" size={16} />
          {t.settings.customSites}
        </div>
        <p className="field-hint" style={{ marginBottom: 12 }}>
          {t.settings.customSitesHint}
        </p>
        <textarea
          className="input mono"
          value={sitesDraft}
          onChange={(e) => setSitesDraft(e.target.value)}
          placeholder={"example.com\nhttps://another.site/page"}
          spellCheck={false}
        />
        <div style={{ display: "flex", gap: 10, marginTop: 10, alignItems: "center" }}>
          <button className="btn sm primary" onClick={saveSites}>
            {t.common.save}
          </button>
          <span className="result-meta" style={{ margin: 0 }}>
            {snap.config.customSites.length}
          </span>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="shield" size={16} />
          {t.settings.maintenance}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.killWinws}</b>
            <p>{t.settings.killWinwsHint}</p>
          </div>
          <button className="btn sm danger" onClick={killWinws} disabled={killing}>
            {killing ? <Spinner /> : <Icon name="stop" size={14} />}
            {t.settings.killWinws}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.engineVerify}</b>
            <p>{t.settings.engineVerifyHint}</p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button
              className="btn sm"
              onClick={verifyEngine}
              disabled={busyAction === "verify"}
            >
              {busyAction === "verify" ? <Spinner /> : <Icon name="check" size={14} />}
              {t.settings.engineVerify}
            </button>
            <button
              className="btn sm"
              onClick={repairEngine}
              disabled={busyAction === "repair"}
            >
              {busyAction === "repair" ? <Spinner /> : <Icon name="refresh" size={14} />}
              {t.settings.engineRepair}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.ipsetList}</b>
            <p>{t.settings.ipsetListHint}</p>
          </div>
          <button
            className="btn sm"
            onClick={refreshIpset}
            disabled={busyAction === "ipset"}
          >
            {busyAction === "ipset" ? <Spinner /> : <Icon name="refresh" size={14} />}
            {t.settings.ipsetRefresh}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.removeEngine}</b>
            <p>{t.settings.removeEngineHint}</p>
          </div>
          <button
            className="btn sm danger"
            onClick={removeEngine}
            disabled={busyAction === "engine-remove"}
          >
            {busyAction === "engine-remove" ? <Spinner /> : <Icon name="trash" size={14} />}
            {t.settings.removeEngine}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.removeDriver}</b>
            <p>{t.settings.removeDriverHint}</p>
          </div>
          <button
            className="btn sm danger"
            onClick={removeDriver}
            disabled={busyAction === "driver-remove"}
          >
            {busyAction === "driver-remove" ? <Spinner /> : <Icon name="shield" size={14} />}
            {t.settings.removeDriver}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.clearTraces}</b>
            <p>{t.settings.clearTracesHint}</p>
          </div>
          <button className="btn sm" onClick={clearTraces} disabled={busyAction === "traces"}>
            {busyAction === "traces" ? <Spinner /> : <Icon name="terminal" size={14} />}
            {t.settings.clearTraces}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.maint.exportDiag}</b>
            <p>{t.maint.exportDiagHint}</p>
          </div>
          <button className="btn sm" onClick={exportDiag} disabled={busyAction === "diag"}>
            {busyAction === "diag" ? <Spinner /> : <Icon name="stethoscope" size={14} />}
            {t.maint.exportDiag}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.maint.backup}</b>
            <p>{t.maint.backupHint}</p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn sm" onClick={backupConfig} disabled={busyAction === "backup"}>
              {busyAction === "backup" ? <Spinner /> : <Icon name="copy" size={14} />}
              {t.maint.backup}
            </button>
            <button className="btn sm" onClick={importConfig} disabled={busyAction === "import"}>
              {busyAction === "import" ? <Spinner /> : <Icon name="download" size={14} />}
              {t.maint.import}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.maint.reset}</b>
            <p>{t.maint.resetHint}</p>
          </div>
          <button className="btn sm danger" onClick={resetConfig} disabled={busyAction === "reset"}>
            {busyAction === "reset" ? <Spinner /> : <Icon name="refresh" size={14} />}
            {t.maint.reset}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.maint.wizard}</b>
            <p>{t.maint.wizardHint}</p>
          </div>
          <button className="btn sm" onClick={() => onPatch({ onboarded: false })}>
            <Icon name="wand" size={14} />
            {t.maint.wizard}
          </button>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.maint.discord}</b>
            <p>{t.maint.discordHint}</p>
          </div>
          <button className="btn sm" onClick={cleanDiscord} disabled={busyAction === "discord"}>
            {busyAction === "discord" ? <Spinner /> : <Icon name="trash" size={14} />}
            {t.maint.discord}
          </button>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div
          className="card-title"
          style={{ cursor: "pointer" }}
          onClick={() => setHostsOpen((v) => !v)}
        >
          <Icon name="copy" size={16} />
          {t.settings.hosts}
          <span style={{ marginLeft: "auto", color: "var(--muted)", fontSize: 12 }}>
            {hostsOpen ? "−" : "+"}
          </span>
        </div>
        {hostsOpen && (
          <>
            <p className="field-hint" style={{ marginBottom: 12 }}>
              {t.settings.hostsHint}
            </p>
            {hostsPath && (
              <p className="mono field-hint" style={{ marginBottom: 10, wordBreak: "break-all" }}>
                {hostsPath}
              </p>
            )}
            <textarea
              className="input mono"
              value={hostsText}
              onChange={(e) => setHostsText(e.target.value)}
              spellCheck={false}
              style={{ minHeight: 180 }}
            />
            <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
              <button className="btn sm primary" onClick={saveHosts} disabled={hostsBusy}>
                {hostsBusy ? <Spinner /> : <Icon name="check" size={14} />}
                {t.common.save}
              </button>
              <button className="btn sm" onClick={loadHosts} disabled={hostsBusy}>
                <Icon name="refresh" size={14} />
                {t.settings.hostsLoad}
              </button>
              <button className="btn sm" onClick={backupHosts} disabled={hostsBusy}>
                <Icon name="copy" size={14} />
                {t.settings.hostsBackup}
              </button>
              <button className="btn sm" onClick={restoreHosts} disabled={hostsBusy}>
                <Icon name="clock" size={14} />
                {t.settings.hostsRestore}
              </button>
            </div>
          </>
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="wand" size={16} />
          {t.settings.ai}
          <div style={{ marginLeft: "auto", display: "flex", alignItems: "center", gap: 10 }}>
            <span className="field-hint" style={{ margin: 0 }}>
              {t.settings.aiEnable}
            </span>
            <Switch
              on={snap.config.aiEnabled}
              onChange={(v) => onPatch({ aiEnabled: v })}
            />
          </div>
        </div>
        <p className="field-hint" style={{ marginBottom: 14 }}>
          {t.settings.aiHint}
        </p>
        <div className="ai-grid">
          <label className="field">
            <span className="field-label">{t.settings.aiProvider}</span>
            <select
              className="input"
              value={snap.config.aiProvider}
              onChange={(e) => onPatch({ aiProvider: e.target.value })}
            >
              <option value="openrouter">OpenRouter</option>
              <option value="openai">OpenAI</option>
              <option value="deepseek">DeepSeek</option>
              <option value="custom">OpenAI-compatible</option>
            </select>
          </label>
          <label className="field">
            <span className="field-label">{t.settings.aiModel}</span>
            <input
              className="input"
              value={snap.config.aiModel}
              placeholder="deepseek/deepseek-chat"
              onChange={(e) => onPatch({ aiModel: e.target.value })}
            />
          </label>
          <label className="field">
            <span className="field-label">{t.settings.aiBaseUrl}</span>
            <input
              className="input"
              value={snap.config.aiBaseUrl}
              placeholder="https://api.openai.com/v1"
              onChange={(e) => {
                const url = e.target.value.trim();
                if (url && !url.match(/^https?:\/\//)) {
                  onToast("err", "URL должен начинаться с http:// или https://");
                  return;
                }
                onPatch({ aiBaseUrl: url });
              }}
            />
            <span className="field-hint">{t.settings.aiBaseUrlHint}</span>
          </label>
          <label className="field">
            <span className="field-label">{t.settings.aiKey}</span>
            <input
              className="input"
              type="password"
              value={snap.config.aiKey}
              onChange={(e) => onPatch({ aiKey: e.target.value })}
              autoComplete="off"
              spellCheck={false}
              style={{
                borderColor:
                  snap.config.aiEnabled && !snap.config.aiKey.trim()
                    ? "var(--err)"
                    : undefined,
              }}
            />
            {snap.config.aiEnabled && !snap.config.aiKey.trim() && (
              <span style={{ color: "var(--err)", fontSize: 12 }}>{t.settings.aiKey} обязателен</span>
            )}
            {!snap.config.aiEnabled && (
              <span className="field-hint">{t.settings.aiKeyHint}</span>
            )}
          </label>
        </div>
        <button
          className="btn sm"
          style={{ marginTop: 12 }}
          disabled={!snap.config.aiEnabled || !snap.config.aiKey.trim() || busyAction === "ai"}
          onClick={testAssistant}
        >
          {busyAction === "ai" ? <Spinner /> : <Icon name="check" size={14} />}
          {t.settings.aiTest}
        </button>
      </div>

      <div className="card">
        <div className="card-title">
          <Icon name="info" size={16} />
          {t.settings.about}
        </div>
        <p className="page-sub" style={{ margin: 0 }}>
          {t.settings.aboutText}
        </p>
        <div className="result-meta" style={{ marginTop: 10 }}>
          Zapret Nova {snap.appVersion} · Tauri + React · {snap.engine.version ?? t.footer.noEngine}
        </div>
      </div>
    </>
  );
}