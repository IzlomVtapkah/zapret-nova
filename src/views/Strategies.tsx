import { useMemo, useState } from "react";
import type { Dict } from "../i18n";
import type { Snapshot } from "../types";
import { api } from "../api";
import { describeStrategy, featureTags, matchesFilter, matchesSearch } from "../utils";
import { Icon } from "../components/Icon";
import { Pill, Spinner } from "../components/Ui";

type Props = {
  snap: Snapshot;
  t: Dict;
  applying: string | null;
  onApply: (id: string) => void;
  onToast: (kind: "ok" | "err", text: string) => void;
  onRefresh: () => Promise<void>;
};

export function StrategiesView({ snap, t, applying, onApply, onToast, onRefresh }: Props) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("all");
  const [testing, setTesting] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  const filters = [
    { id: "all", label: t.common.all },
    { id: "discord", label: t.strategies.filterDiscord },
    { id: "multisplit", label: t.strategies.filterMultisplit },
    { id: "faketls", label: t.strategies.filterFake },
  ];

  const list = useMemo(
    () =>
      snap.strategies.filter(
        (s) => matchesFilter(s, filter) && matchesSearch(s, query.trim()),
      ),
    [snap.strategies, filter, query],
  );

  const activeId = snap.runtime.running
    ? snap.runtime.strategy
    : snap.config.selectedStrategy;

  const busy = applying !== null || testing !== null || importing;

  const importBat = async () => {
    setImporting(true);
    try {
      const n = await api.importStrategies();
      if (n > 0) {
        await onRefresh();
        onToast("ok", t.strategies.imported.replace("{n}", String(n)));
      }
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setImporting(false);
    }
  };

  const testStrategy = async (id: string) => {
    setTesting(id);
    try {
      const res = await api.testStrategy(id);
      const ok = res.summary.ok;
      const total = res.summary.total;
      if (res.error) {
        onToast("err", res.error);
      } else {
        const video = res.summary.videoOk;
        const skipped = res.probes.some((p) => p.kind === "video" && p.skipped);
        const suffix =
          video === false
            ? ` · ${t.strategies.videoDead}`
            : video === true
              ? ` · ${t.strategies.videoLoaded}`
              : skipped
                ? ` · ${t.strategies.videoUnchecked}`
                : "";
        onToast(
          video === false ? "err" : "ok",
          t.strategies.tested
            .replace("{score}", String(Math.round(res.score)))
            .replace("{ok}", String(ok))
            .replace("{total}", String(total)) + suffix,
        );
      }
      await onRefresh();
    } catch (e) {
      onToast("err", String(e));
    } finally {
      setTesting(null);
    }
  };

  const exportBat = async (id: string) => {
    try {
      await api.exportStrategy(id);
      onToast("ok", t.strategies.exported);
    } catch (e) {
      onToast("err", String(e));
    }
  };

  return (
    <>
      <div className="toolbar">
        <div className="search-wrap">
          <Icon name="search" size={15} className="search-icon" />
          <input
            className="input"
            placeholder={t.common.search}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        <div className="chips">
          {filters.map((f) => (
            <button
              key={f.id}
              className={`chip${filter === f.id ? " on" : ""}`}
              onClick={() => setFilter(f.id)}
            >
              {f.label}
            </button>
          ))}
        </div>
        <div style={{ marginLeft: "auto", display: "flex", gap: 8, alignItems: "center" }}>
          <button className="btn sm" onClick={importBat} disabled={busy}>
            {importing ? <Spinner /> : <Icon name="download" size={14} />}
            {t.strategies.importBat}
          </button>
          <button className="btn sm" onClick={() => api.openFolder("strategies").catch((e) => onToast("err", String(e)))}>
            <Icon name="folder" size={14} />
            {t.strategies.openFolder}
          </button>
          <Pill>{list.length}</Pill>
        </div>
      </div>

      {list.length === 0 ? (
        <div className="empty">{t.strategies.empty}</div>
      ) : (
        <div className="list">
          {list.map((s) => {
            const active = activeId === s.id;
            const custom = s.group === "custom";
            return (
              <div key={s.id} className={`strategy${active ? " active" : ""}`}>
                <div style={{ minWidth: 0 }}>
                  <div className="strategy-name">
                    {custom && <span title={t.strategies.customNote}>★ </span>}
                    {s.name}
                    {active && (
                      <Pill kind={snap.runtime.running ? "ok" : "accent"}>
                        {snap.runtime.running ? t.common.running : t.strategies.selected}
                      </Pill>
                    )}
                    {s.variant.toUpperCase().includes("EXP") && <Pill kind="warn">exp</Pill>}
                  </div>
                  <div className="strategy-desc">{describeStrategy(s, t)}</div>
                  <div className="strategy-tags">
                    {s.desyncs.map((d) => (
                      <span key={d} className="tag hi">
                        {d}
                      </span>
                    ))}
                    {featureTags(s)
                      .filter(
                        (tag) =>
                          !s.desyncs.some((d) => d.toLowerCase() === tag.toLowerCase()),
                      )
                      .map((tag) => (
                        <span key={tag} className="tag">
                          {tag}
                        </span>
                      ))}
                  </div>
                </div>
                <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                  <button
                    className="btn sm ghost"
                    title={t.strategies.test}
                    disabled={busy}
                    onClick={() => testStrategy(s.id)}
                  >
                    {testing === s.id ? <Spinner /> : <Icon name="activity" size={14} />}
                  </button>
                  <button
                    className="btn sm ghost"
                    title={t.strategies.exportBat}
                    disabled={busy}
                    onClick={() => exportBat(s.id)}
                  >
                    <Icon name="copy" size={14} />
                  </button>
                  <button
                    className={`btn sm${active && snap.runtime.running ? "" : " primary"}`}
                    disabled={busy || (active && snap.runtime.running)}
                    onClick={() => onApply(s.id)}
                  >
                    {applying === s.id ? (
                      <Spinner />
                    ) : (
                      <Icon name={active ? "check" : "play"} size={14} />
                    )}
                    {active ? t.strategies.selected : t.strategies.apply}
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </>
  );
}
