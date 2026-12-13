export type Locale = "ru" | "en";
export type Theme = "dark" | "light" | "system";

export interface NetworkProfile {
  id: string;
  name: string;
  ssid: string;
  subnet: string;
  strategy: string;
  enabled: boolean;
}

export interface Stats {
  totalSeconds: number;
  starts: number;
  restarts: number;
  outages: number;
  lastOutage: number | null;
}

export interface Network {
  ssid: string | null;
  subnet: string | null;
  label: string;
}

export interface Config {
  locale: Locale;
  theme: Theme;
  engine: "zapret" | "zapret2";
  selectedStrategy: string | null;
  mode: "host" | "service";
  gameFilter: boolean;
  gameTcp: string;
  gameUdp: string;
  closeToTray: boolean;
  startMinimized: boolean;
  runAtLogin: boolean;
  customSites: string[];
  ipsetEnabled: boolean;
  tgEnabled: boolean;
  tgPort: number;
  tgSecret: string;
  themingAccent: string;
  lastTune: TuneReport | null;
  hotkeyEnabled: boolean;
  hotkey: string;
  notifications: boolean;
  watchdogEnabled: boolean;
  watchdogInterval: number;
  watchdogSwitch: boolean;
  networkProfiles: NetworkProfile[];
  scheduleEnabled: boolean;
  scheduleOn: string;
  scheduleOff: string;
  onboarded: boolean;
  stats: Stats;
  updateCheckEnabled: boolean;
  updateCheckInterval: number;
  lastUpdateCheck: number | null;
  notifiedUpdates: string;
  resumeBypass: string | null;
  dohEnabled: boolean;
  ipv6Disabled: boolean;
  tuneCustomOnly: boolean;
  aiEnabled: boolean;
  aiProvider: string;
  aiBaseUrl: string;
  aiModel: string;
  aiKey: string;
}

export interface TgStatus {
  installed: boolean;
  running: boolean;
  listening: boolean;
  pid: number | null;
  port: number;
  secret: string;
  link: string;
  version: string | null;
  logPath: string;
  since: number | null;
}

export interface TgRelease {
  version: string;
  url: string;
  size: number;
  published: string;
  digest: string | null;
}

export interface EngineInfo {
  installed: boolean;
  version: string | null;
  path: string;
}

export interface EngineHealth {
  engine: string;
  installed: boolean;
  version: string | null;
  problems: string[];
}

export interface Strategy {
  id: string;
  name: string;
  group: string;
  variant: string;
  args: string;
  desyncs: string[];
  features: string[];
  ports: string[];
  file: string;
}

export interface Runtime {
  running: boolean;
  mode: "off" | "host" | "service";
  pid: number | null;
  strategy: string | null;
  since: number | null;
  serviceInstalled: boolean;
}

export interface ApplyOutcome {
  runtime: Runtime;
  reachable: boolean;
  reverted: boolean;
  videoOk: boolean | null;
}

export interface Snapshot {
  config: Config;
  engine: EngineInfo;
  strategies: Strategy[];
  runtime: Runtime;
  busy: string | null;
  logs: string[];
  conflicts: string[];
  tg: TgStatus;
  stats: Stats;
  availability: boolean[];
  network: Network;
  appVersion: string;
  compact: boolean;
  elevated: boolean;
  updatedTo: string | null;
  updateFailed: string | null;
}

export interface Probe {
  key: string;
  host: string;
  group: string;
  kind: string;
  ok: boolean;
  ms: number | null;
  status: number | null;
  bytes: number | null;
  skipped: boolean;
  error: string | null;
}

export interface GroupSummary {
  group: string;
  ok: number;
  total: number;
}

export interface ProbeSummary {
  ok: number;
  total: number;
  avgMs: number | null;
  groups: GroupSummary[];
  videoOk: boolean | null;
  quicOk: boolean | null;
}

export interface QuickCheck {
  summary: ProbeSummary;
  probes: Probe[];
  bypassRunning: boolean;
}

export interface TuneResult {
  id: string;
  score: number;
  summary: ProbeSummary;
  probes: Probe[];
  error: string | null;
  speedKbps: number | null;
}

export interface TuneReport {
  finishedAt: number;
  baseline: ProbeSummary;
  results: TuneResult[];
  best: string | null;
  cancelled: boolean;
  confirmed?: boolean | null;
}

export interface DiagCheck {
  id: string;
  level: "ok" | "warn" | "error" | "info";
  data: Record<string, any>;
}

export interface Release {
  version: string;
  url: string;
  size: number;
  published: string;
  notes: string;
  digest: string | null;
}

export interface AppRelease {
  version: string;
  name: string;
  url: string;
  size: number;
  notes: string;
  published: string;
  current: string;
  available: boolean;
  digest: string | null;
}

export interface PreviousRelease {
  version: string;
  name: string;
  url: string;
  size: number;
  digest: string | null;
}

export interface UpdateScan {
  app: AppRelease | null;
  appPrevious: PreviousRelease | null;
  appError: string | null;
  engineLatest: Release | null;
  engineCurrent: string | null;
  engineAvailable: boolean;
  enginePrev: string | null;
  engineError: string | null;
  tgLatest: TgRelease | null;
  tgCurrent: string | null;
  tgAvailable: boolean;
  tgInstalled: boolean;
  tgPrev: string | null;
  tgError: string | null;
}

export interface CleanResult {
  freedBytes: number;
  removed: number;
}

export interface TuneProgress {
  phase: "baseline" | "baseline-done" | "testing" | "result" | "done";
  index?: number;
  total?: number;
  id?: string;
  result?: TuneResult;
  report?: TuneReport;
  summary?: ProbeSummary;
}