import { useEffect, useRef, useState } from "react";
import type { Dict } from "../i18n";
import { api } from "../api";
import type { Snapshot } from "../types";
import { Icon } from "../components/Icon";
import { Spinner } from "../components/Ui";

type Msg = { role: "user" | "assistant"; content: string };

type Props = {
  snap: Snapshot;
  t: Dict;
  onToast: (kind: "ok" | "err", text: string) => void;
  onOpenSettings: () => void;
};

const STORE = "zn-assistant-chat";
const CTX = "zn-assistant-context";

function loadChat(): Msg[] {
  try {
    const raw = JSON.parse(localStorage.getItem(STORE) ?? "[]");
    if (Array.isArray(raw)) {
      return raw.filter(
        (m) => m && (m.role === "user" || m.role === "assistant") && typeof m.content === "string",
      );
    }
  } catch {
    /* ignore broken storage */
  }
  return [];
}

export function AssistantView({ snap, t, onToast, onOpenSettings }: Props) {
  const [msgs, setMsgs] = useState<Msg[]>(loadChat);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [share, setShare] = useState(() => localStorage.getItem(CTX) !== "0");
  const endRef = useRef<HTMLDivElement>(null);
  const cfg = snap.config;

  useEffect(() => {
    localStorage.setItem(STORE, JSON.stringify(msgs.slice(-40)));
    endRef.current?.scrollIntoView({ behavior: "smooth", block: "end" });
  }, [msgs, busy]);

  useEffect(() => {
    localStorage.setItem(CTX, share ? "1" : "0");
  }, [share]);

  const buildContext = async () => {
    let diagnostics: unknown = null;
    try {
      diagnostics = await api.diagnostics();
    } catch {
      /* diagnostics are optional context */
    }
    return JSON.stringify({
      appVersion: snap.appVersion,
      engine: snap.engine,
      runtime: snap.runtime,
      network: snap.network,
      settings: {
        engine: cfg.engine,
        selectedStrategy: cfg.selectedStrategy,
        mode: cfg.mode,
        ipsetEnabled: cfg.ipsetEnabled,
        gameFilter: cfg.gameFilter,
        watchdogEnabled: cfg.watchdogEnabled,
        watchdogSwitch: cfg.watchdogSwitch,
        dohEnabled: cfg.dohEnabled,
        ipv6Disabled: cfg.ipv6Disabled,
        tuneCustomOnly: cfg.tuneCustomOnly,
      },
      strategies: snap.strategies.slice(0, 40).map((s) => ({
        name: s.name,
        group: s.group,
        desyncs: s.desyncs,
        features: s.features,
        ports: s.ports,
      })),
      lastTune: cfg.lastTune
        ? {
            best: cfg.lastTune.best,
            baseline: cfg.lastTune.baseline,
            results: cfg.lastTune.results.slice(0, 12).map((r) => ({
              id: r.id,
              score: r.score,
              summary: r.summary,
              speedKbps: r.speedKbps,
              error: r.error,
            })),
          }
        : null,
      conflicts: snap.conflicts,
      availability: snap.availability,
      diagnostics,
    });
  };

  const ask = async (text: string) => {
    const q = text.trim();
    if (!q || busy) return;
    const next: Msg[] = [...msgs, { role: "user", content: q }];
    setMsgs(next);
    setDraft("");
    setBusy(true);
    try {
      const ctx = share ? await buildContext() : null;
      const answer = await api.aiAsk(
        next.map((m) => ({ role: m.role, content: m.content })),
        ctx,
      );
      setMsgs((m) => [...m, { role: "assistant", content: answer }]);
    } catch (e) {
      onToast("err", `${t.assistant.error}: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  };

  if (!cfg.aiEnabled) {
    return (
      <div className="card">
        <div className="card-title">
          <Icon name="wand" size={16} />
          {t.assistant.title}
        </div>
        <p className="field-hint" style={{ marginBottom: 14 }}>
          {t.assistant.disabled}
        </p>
        <button className="btn primary" onClick={onOpenSettings}>
          <Icon name="settings" size={14} />
          {t.assistant.openSettings}
        </button>
      </div>
    );
  }

  const chips = [t.assistant.q1, t.assistant.q2, t.assistant.q3, t.assistant.q4];

  return (
    <div className="assistant">
      <div className="card assistant-card">
        <div className="card-title">
          <Icon name="wand" size={16} />
          {t.assistant.title}
          {msgs.length > 0 && (
            <button
              className="btn sm"
              style={{ marginLeft: "auto" }}
              onClick={() => setMsgs([])}
              disabled={busy}
            >
              <Icon name="trash" size={13} />
              {t.assistant.clear}
            </button>
          )}
        </div>

        {msgs.length === 0 && (
          <>
            <p className="field-hint" style={{ marginBottom: 12 }}>
              {t.assistant.intro}
            </p>
            <div className="ai-chips">
              {chips.map((c) => (
                <button key={c} className="btn sm" onClick={() => ask(c)} disabled={busy}>
                  {c}
                </button>
              ))}
            </div>
          </>
        )}

        <div className="ai-thread">
          {msgs.map((m, i) => (
            <div key={i} className={`ai-msg ${m.role}`}>
              <div className="ai-avatar">
                <Icon name={m.role === "user" ? "power" : "wand"} size={13} />
              </div>
              <div className="ai-bubble">{m.content}</div>
            </div>
          ))}
          {busy && (
            <div className="ai-msg assistant">
              <div className="ai-avatar">
                <Icon name="wand" size={13} />
              </div>
              <div className="ai-bubble muted">
                <Spinner /> {t.assistant.thinking}
              </div>
            </div>
          )}
          <div ref={endRef} />
        </div>

        <div className="ai-composer">
          <textarea
            className="input"
            rows={3}
            value={draft}
            placeholder={t.assistant.placeholder}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey) {
                e.preventDefault();
                ask(draft);
              }
            }}
            disabled={busy}
          />
          <button className="btn primary" onClick={() => ask(draft)} disabled={busy || !draft.trim()}>
            {busy ? <Spinner /> : <Icon name="send" size={14} />}
            {t.assistant.send}
          </button>
        </div>

        <div className="ai-footer">
          <label className="ai-toggle">
            <input type="checkbox" checked={share} onChange={(e) => setShare(e.target.checked)} />
            <span>
              <b>{t.assistant.contextOn}</b>
              <em>{t.assistant.contextHint}</em>
            </span>
          </label>
          <p className="field-hint" style={{ margin: 0 }}>
            {t.assistant.privacy}
          </p>
        </div>
      </div>
    </div>
  );
}
