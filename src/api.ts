import { invoke } from "@tauri-apps/api/core";
import type {
  Config,
  DiagCheck,
  Release,
  Runtime,
  Snapshot,
  TgRelease,
  TgStatus,
  TuneReport,
  TuneResult,
} from "./types";

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  engineCheck: () => invoke<Release>("engine_check"),
  engineInstall: (version: string | null) =>
    invoke<Snapshot>("engine_install", { version }),
  setConfig: (patch: Partial<Config>) => invoke<Config>("set_config", { patch }),
  start: (id: string, mode: string) => invoke<Runtime>("start_bypass", { id, mode }),
  stop: () => invoke<Runtime>("stop_bypass"),
  forceCleanup: () => invoke<Runtime>("force_cleanup"),
  diagnostics: () => invoke<DiagCheck[]>("run_diagnostics"),
  tune: (ids: string[]) => invoke<TuneReport>("run_tune", { ids }),
  cancelTune: () => invoke<void>("cancel_tune"),
  lastTune: () => invoke<TuneReport | null>("last_tune_result"),
  readList: (kind: string) => invoke<string>("read_user_list", { kind }),
  writeList: (kind: string, content: string) =>
    invoke<void>("write_user_list", { kind, content }),
  openFolder: (kind: string) => invoke<void>("open_folder", { kind }),
  clearLogs: () => invoke<void>("clear_logs"),
  quit: () => invoke<void>("quit_app"),
  hide: () => invoke<void>("hide_window"),
  reconnect: () => invoke<boolean>("reconnect_host"),
  hostsRead: () => invoke<{ ok: boolean; path?: string; text?: string; backup?: boolean; error?: string }>("hosts_read"),
  hostsSave: (text: string) =>
    invoke<{ ok: boolean; error?: string }>("hosts_save", { text }),
  hostsBackup: () =>
    invoke<{ ok: boolean; backup?: string; error?: string }>("hosts_backup"),
  hostsRestore: () => invoke<{ ok: boolean; error?: string }>("hosts_restore"),
  exportStrategy: (id: string) => invoke<string>("export_strategy", { id }),
  importStrategies: () => invoke<number>("import_strategies"),
  testStrategy: (id: string) => invoke<TuneResult>("test_strategy", { id }),
  tgStatus: () => invoke<TgStatus>("tg_status"),
  tgCheck: () => invoke<TgRelease>("tg_check"),
  tgInstall: () => invoke<Snapshot>("tg_install"),
  tgStart: () => invoke<TgStatus>("tg_start"),
  tgStop: () => invoke<TgStatus>("tg_stop"),
  tgLogs: () => invoke<string[]>("tg_logs"),
  tgRegenSecret: () => invoke<Config>("tg_regen_secret"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  openLink: (url: string) => invoke<void>("open_link", { url }),
};
