import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import { api } from "../api";
import type { Config, Snapshot } from "../types";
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
};

type ListKind = "domains" | "exclude-domains" | "exclude-ips";

export function SettingsView({
  snap,
  t,
  onPatch,
  onInstall,
  onCheckUpdate,
  installing,
  onToast,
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

  useEffect(() => {
    setSitesDraft(snap.config.customSites.join("\n"));
  }, [snap.config.customSites.join("\n")]);

  const saveSites = () => {
    const list = sitesDraft
      .split(/[\s,;]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    onPatch({ customSites: list });
    onToast("ok", t.common.saved);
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
          </div>
          <Switch
            on={snap.config.closeToTray}
            onChange={(v) => onPatch({ closeToTray: v })}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.settings.startMinimized}</b>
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
        )}
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="layers" size={16} />
          {t.settings.engineSection}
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
            <button className="btn sm" onClick={() => api.openFolder("engine")}>
              <Icon name="folder" size={14} />
              {t.common.open}
            </button>
            <button className="btn sm" onClick={() => api.openFolder("logs")}>
              <Icon name="terminal" size={14} />
              {t.settings.logFolder}
            </button>
          </div>
        </div>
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
                  api.readList(kind).then((text) => setDraft(text)).catch(() => void 0)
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

      <div className="card">
        <div className="card-title">
          <Icon name="info" size={16} />
          {t.settings.about}
        </div>
        <p className="page-sub" style={{ margin: 0 }}>
          {t.settings.aboutText}
        </p>
        <div className="result-meta" style={{ marginTop: 10 }}>
          Zapret Nova 0.1.0 · Tauri + React · {snap.engine.version ?? t.footer.noEngine}
        </div>
      </div>
    </>
  );
}