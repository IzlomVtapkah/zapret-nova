import type { Dict } from "./i18n";
import type { Strategy } from "./types";

export function describeStrategy(s: Strategy, t: Dict): string {
  const parts: string[] = [];
  if (s.desyncs.includes("fake")) parts.push(t.strategies.desc.fake);
  if (s.desyncs.includes("multisplit")) parts.push(t.strategies.desc.multisplit);
  else if (s.desyncs.includes("split")) parts.push(t.strategies.desc.split);
  if (s.desyncs.includes("disorder")) parts.push(t.strategies.desc.disorder);
  if (s.desyncs.includes("oob")) parts.push(t.strategies.desc.oob);
  if (s.desyncs.includes("hostfakesplit")) parts.push(t.strategies.desc.fakesplit);
  if (s.variant.toUpperCase().includes("EXP")) parts.push(t.strategies.desc.exp);
  return parts.length ? parts.join(" · ") : t.strategies.desc.general;
}

const featureLabels: Record<string, string> = {
  quic: "QUIC",
  discord: "Discord",
  stun: "STUN",
  seqovl: "seqovl",
  anyproto: "any proto",
  "ipid-zero": "ip-id zero",
  cutoff: "cutoff",
  fooling: "fooling",
  autottl: "autottl",
  badseq: "badseq",
  hostfakesplit: "hostfakesplit",
  "l7-discord": "L7 Discord",

  "fake-tls": "fake TLS",
};

export function featureTags(s: Strategy): string[] {
  return s.features.map((f) => featureLabels[f] ?? f);
}

export function matchesFilter(s: Strategy, filter: string): boolean {
  if (filter === "all") return true;
  if (filter === "discord")
    return s.features.includes("discord") || s.features.includes("l7-discord");
  if (filter === "multisplit") return s.desyncs.includes("multisplit");
  if (filter === "faketls") return s.features.includes("fake-tls");
  return true;
}

export function matchesSearch(s: Strategy, q: string): boolean {
  if (!q) return true;
  const hay = [s.name, ...s.desyncs, ...s.features, s.args].join(" ").toLowerCase();
  return q
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((token) => hay.includes(token));
}

export function pct(part: number, total: number): number {
  if (!total) return 0;
  return Math.round((part / total) * 100);
}
