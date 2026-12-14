import { useEffect, useState } from "react";
import type { Dict } from "../i18n";
import { api } from "../api";
import type { Config, Snapshot, TgRelease } from "../types";
import { Icon } from "../components/Icon";
import { Pill, Spinner, Switch } from "../components/Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  onPatch: (patch: Partial<Config>) => void;
  onToast: (kind: "ok" | "err", text: string) => void;
  onRefresh: () => Promise<void>;
};

export function TelegramView({ snap, t, onPatch, onToast, onRefresh }: Props) {
  const tg = snap.tg;
  const [busy, setBusy] = useState<string | null>(null);
  const [latest, setLatest] = useState<TgRelease | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [copied, setCopied] = useState(false);
  const [portDraft, setPortDraft] = useState(String(snap.config.tgPort));

  useEffect(() => {
    setPortDraft(String(snap.config.tgPort));
  }, [snap.config.tgPort]);

  const loadLogs = async () => {
    try {
      setLogs(await api.tgLogs());
    } catch {
      /* ignore */
    }
  };

  useEffect(() => {
    loadLogs();
    const id = setInterval(loadLogs, 4000);
    return () => clearInterval(id);
  }, []);

  const check = async () => {
    setBusy("check");
    try {
      const rel = await api.tgCheck();
      setLatest(rel);
      if (tg.version && rel.version === tg.version) {
        onToast("ok", `${t.status.latest} · ${rel.version}`);
      }
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusy(null);
    }
  };

  const install = async () => {
    setBusy("install");
    try {
      await api.tgInstall();
      await onRefresh();
      onToast("ok", t.toasts.tgInstalled);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusy(null);
    }
  };

  const start = async () => {
    setBusy("start");
    try {
      await api.tgStart();
      await onRefresh();
      await loadLogs();
      onToast("ok", t.toasts.tgStarted);
    } catch (e) {
      onToast("err", String(e));
      await loadLogs();
    } finally {
      setBusy(null);
    }
  };

  const stop = async () => {
    setBusy("stop");
    try {
      await api.tgStop();
      await onRefresh();
      onToast("ok", t.toasts.tgStopped);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusy(null);
    }
  };

  const regen = async () => {
    setBusy("regen");
    try {
      await api.tgRegenSecret();
      await onRefresh();
      onToast("ok", t.toasts.secretRegenerated);
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setBusy(null);
    }
  };

  const copyLink = async () => {
    try {
      await api.copyText(tg.link);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
      onToast("ok", t.telegram.copied);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  const savePort = () => {
    const port = parseInt(portDraft, 10);
    if (!port || port < 1024 || port > 65535) {
      onToast("err", `Порт должен быть между 1024 и 65535`);
      setPortDraft(String(snap.config.tgPort));
      return;
    }
    if (port !== snap.config.tgPort) {
      onPatch({ tgPort: port });
      onToast("ok", `Порт изменён на ${port}`);
    }
  };

  const statusPill = tg.running ? (
    <Pill kind="ok">
      <span className="dot ok" />
      {t.telegram.running}
    </Pill>
  ) : (
    <Pill>{t.telegram.stopped}</Pill>
  );

  return (
    <>
      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="send" size={16} />
          {t.telegram.component}
          <span style={{ marginLeft: "auto" }}>{statusPill}</span>
        </div>
        <p className="field-hint" style={{ marginBottom: 14 }}>
          {t.telegram.componentHint}
        </p>
        {!tg.installed && (
          <p className="field-hint" style={{ marginBottom: 14, color: "var(--warn)" }}>
            {t.telegram.notInstalledHint}
          </p>
        )}
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.telegram.version}</b>
            <p className="mono" style={{ fontFamily: "var(--mono)" }}>
              {tg.version ?? (tg.installed ? "—" : t.telegram.notInstalled)}
              {latest && latest.version !== tg.version && (
                <span style={{ color: "var(--accent)" }}> · {latest.version}</span>
              )}
            </p>
          </div>
          <div style={{ display: "flex", gap: 8 }}>
            <button className="btn sm" onClick={check} disabled={busy !== null}>
              {busy === "check" ? <Spinner /> : <Icon name="refresh" size={14} />}
              {t.telegram.check}
            </button>
            <button className="btn sm primary" onClick={install} disabled={busy !== null}>
              {busy === "install" ? (
                <Spinner />
              ) : (
                <Icon name="download" size={14} />
              )}
              {tg.installed ? t.telegram.update : t.telegram.install}
            </button>
          </div>
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.telegram.openFolder}</b>
          </div>
          <button className="btn sm" onClick={() => api.openFolder("tgproxy").catch((e) => onToast("err", String(e)))}>
            <Icon name="folder" size={14} />
            {t.common.open}
          </button>
        </div>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="power" size={16} />
          {t.telegram.status}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.telegram.status}</b>
            <p>
              {tg.running
                ? tg.listening
                  ? t.telegram.listening
                  : t.telegram.running
                : t.telegram.stopped}
              {tg.pid ? ` · PID ${tg.pid}` : ""}
            </p>
          </div>
          {tg.running ? (
            <button className="btn sm danger" onClick={stop} disabled={busy !== null || !tg.installed}>
              {busy === "stop" ? <Spinner /> : <Icon name="stop" size={14} />}
              {t.telegram.stop}
            </button>
          ) : (
            <button className="btn sm primary" onClick={start} disabled={busy !== null || !tg.installed}>
              {busy === "start" ? <Spinner /> : <Icon name="play" size={14} />}
              {t.telegram.start}
            </button>
          )}
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.telegram.port}</b>
            <p>{t.telegram.portHint}</p>
          </div>
          <input
            className="input mono"
            style={{ width: 110, textAlign: "center" }}
            value={portDraft}
            onChange={(e) => setPortDraft(e.target.value.replace(/[^0-9]/g, ""))}
            onBlur={savePort}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        </div>
        <div className="setting-row">
          <div className="setting-text">
            <b>{t.telegram.autostart}</b>
            <p>{t.telegram.autostartHint}</p>
          </div>
          <Switch
            on={snap.config.tgEnabled}
            onChange={(v) => onPatch({ tgEnabled: v })}
          />
        </div>
        <p className="field-hint" style={{ marginTop: 6 }}>
          {t.telegram.needsBypass}
        </p>
      </div>

      <div className="card" style={{ marginBottom: 18 }}>
        <div className="card-title">
          <Icon name="globe" size={16} />
          {t.telegram.link}
        </div>
        <p className="field-hint" style={{ marginBottom: 12 }}>
          {t.telegram.linkHint}
        </p>
        <input
          className="input mono"
          readOnly
          value={tg.link}
          onFocus={(e) => e.currentTarget.select()}
          style={{ width: "100%" }}
        />
        <div style={{ display: "flex", gap: 8, marginTop: 10, flexWrap: "wrap" }}>
          <button className="btn sm primary" onClick={copyLink}>
            <Icon name={copied ? "check" : "copy"} size={14} />
            {copied ? t.common.copied : t.telegram.copyLink}
          </button>
          <button
            className="btn sm"
            onClick={() => api.openLink(tg.link).catch((e) => onToast("err", String(e)))}
          >
            <Icon name="send" size={14} />
            {t.telegram.openInTelegram}
          </button>
          <button className="btn sm" onClick={regen} disabled={busy !== null}>
            {busy === "regen" ? <Spinner /> : <Icon name="refresh" size={14} />}
            {t.telegram.regenSecret}
          </button>
        </div>
        <div className="result-meta" style={{ marginTop: 10 }}>
          {t.telegram.secret}: <span className="mono">{tg.secret}</span>
        </div>
      </div>

      <div className="card">
        <div className="card-title">
          <Icon name="terminal" size={16} />
          {t.telegram.logsTitle}
          <button
            className="btn sm ghost"
            style={{ marginLeft: "auto" }}
            onClick={loadLogs}
          >
            <Icon name="refresh" size={14} />
            {t.telegram.refresh}
          </button>
        </div>
        <div className="logbox" style={{ maxHeight: 240 }}>
          {logs.length === 0 ? (
            <span style={{ color: "var(--muted)" }}>{t.telegram.logsEmpty}</span>
          ) : (
            logs.map((line, i) => (
              <span
                key={i}
                className={`log-line${
                  /error|failed|ошиб/i.test(line)
                    ? " err"
                    : /warn|предупр/i.test(line)
                      ? " warn"
                      : ""
                }`}
              >
                {line || " "}
              </span>
            ))
          )}
        </div>
      </div>
    </>
  );
}
