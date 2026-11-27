import { useEffect, useMemo, useRef, useState } from "react";
import type { Dict } from "../i18n";
import { Icon } from "../components/Icon";
import { Switch } from "../components/Ui";

type Props = {
  t: Dict;
  logs: string[];
  onClear: () => void;
};

export function LogsView({ t, logs, onClear }: Props) {
  const [autoscroll, setAutoscroll] = useState(true);
  const [filter, setFilter] = useState("");
  const [copied, setCopied] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);

  const lines = useMemo(() => {
    if (!filter.trim()) return logs;
    const q = filter.toLowerCase();
    return logs.filter((l) => l.toLowerCase().includes(q));
  }, [logs, filter]);

  useEffect(() => {
    if (!autoscroll) return;
    const el = boxRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [lines, autoscroll]);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      /* clipboard may be unavailable */
    }
  };

  return (
    <>
      <div className="toolbar" style={{ marginBottom: 12 }}>
        <div style={{ position: "relative", flex: "1 1 240px", maxWidth: 300 }}>
          <input
            className="input"
            placeholder={t.logs.filter}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
          />
        </div>
        <label
          style={{
            display: "flex",
            alignItems: "center",
            gap: 9,
            fontSize: 12.5,
            color: "var(--text-dim)",
          }}
        >
          {t.logs.autoscroll}
          <Switch on={autoscroll} onChange={setAutoscroll} />
        </label>
        <div style={{ marginLeft: "auto", display: "flex", gap: 8 }}>
          <button className="btn sm" onClick={copy}>
            <Icon name="copy" size={14} />
            {copied ? t.common.copied : t.common.copy}
          </button>
          <button className="btn sm" onClick={onClear}>
            <Icon name="trash" size={14} />
            {t.common.clear}
          </button>
        </div>
      </div>

      <div className="logbox" ref={boxRef}>
        {lines.length === 0 ? (
          <span style={{ color: "var(--muted)" }}>{t.logs.empty}</span>
        ) : (
          lines.map((line, i) => {
            const lower = line.toLowerCase();
            const cls = lower.includes("error") || lower.includes("failed")
              ? "err"
              : lower.includes("warn")
                ? "warn"
                : "";
            return (
              <span key={i} className={`log-line ${cls}`}>
                {line || " "}
              </span>
            );
          })
        )}
      </div>
    </>
  );
}