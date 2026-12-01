/**
 * Typed command + event bridge. The React side never touches SQLite, the
 * filesystem or a market source directly (spec §0.6 / §8.1).
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AlertEvent,
  AlertKind,
  AlertRule,
  AppSettings,
  BackupRecord,
  Bar,
  Bootstrap,
  Diagnostics,
  ExportFilter,
  FxSpread,
  HotkeyStatus,
  Instrument,
  NotificationState,
  QuoteView,
  WindowMode,
  WindowState,
} from "@/types";

export interface AppError {
  code: string;
  message: string;
  detail: string | null;
}

export function errorText(error: unknown): string {
  if (error && typeof error === "object" && "message" in error) {
    const e = error as AppError;
    return e.detail ? `${e.message}（${e.detail}）` : e.message;
  }
  return String(error);
}

export const api = {
  bootstrap: () => invoke<Bootstrap>("get_bootstrap"),
  completeFirstRun: (categoryIds: string[], acceptUnverifiedLicense: boolean) =>
    invoke<Bootstrap>("complete_first_run", { categoryIds, acceptUnverifiedLicense }),

  instruments: () => invoke<Instrument[]>("get_instruments"),
  quotes: () => invoke<QuoteView[]>("get_quotes"),
  refreshNow: () => invoke<number>("refresh_quotes_now"),
  setCategoryEnabled: (categoryId: string, enabled: boolean) =>
    invoke<Instrument[]>("set_category_enabled", { categoryId, enabled }),
  setInstrumentEnabled: (instrumentId: string, enabled: boolean) =>
    invoke<Instrument[]>("set_instrument_enabled", { instrumentId, enabled }),
  setInstrumentRetention: (instrumentId: string, retentionDays: number | null) =>
    invoke<Instrument[]>("set_instrument_retention", { instrumentId, retentionDays }),

  watchlist: () => invoke<string[]>("get_watchlist"),
  setWatchlist: (ids: string[]) => invoke<string[]>("set_watchlist", { ids }),

  bars: (instrumentId: string, timeframe: string, fromMs?: number, toMs?: number) =>
    invoke<Bar[]>("get_price_bars", {
      instrumentId,
      timeframe,
      fromMs: fromMs ?? null,
      toMs: toMs ?? null,
    }),
  fxSpread: () => invoke<FxSpread>("get_fx_spread"),

  alertRules: (instrumentId?: string) =>
    invoke<AlertRule[]>("list_alert_rules", { instrumentId: instrumentId ?? null }),
  createAlert: (instrumentId: string, kind: AlertKind, threshold: string, note?: string) =>
    invoke<AlertRule>("create_alert_rule", {
      instrumentId,
      kind,
      threshold,
      note: note ?? null,
    }),
  setAlertEnabled: (ruleId: string, enabled: boolean) =>
    invoke<AlertRule[]>("set_alert_enabled", { ruleId, enabled }),
  updateAlert: (ruleId: string, kind: AlertKind, threshold: string, note?: string) =>
    invoke<AlertRule[]>("update_alert_rule", {
      ruleId,
      kind,
      threshold,
      note: note ?? null,
    }),
  deleteAlert: (ruleId: string) => invoke<AlertRule[]>("delete_alert_rule", { ruleId }),
  alertEvents: (instrumentId?: string, limit = 200) =>
    invoke<AlertEvent[]>("list_alert_events", {
      instrumentId: instrumentId ?? null,
      limit,
    }),
  unreadAlertCount: () => invoke<number>("unread_alert_count"),
  acknowledgeAlerts: (ids?: string[]) =>
    invoke<number>("acknowledge_alerts", { ids: ids ?? null }),

  settings: () => invoke<AppSettings>("get_settings"),
  updateSettings: (patch: AppSettings) => invoke<AppSettings>("update_settings", { patch }),

  windowState: () => invoke<WindowState>("get_window_state"),
  setMode: (mode: WindowMode) => invoke<WindowState>("set_window_mode", { mode }),
  togglePin: () => invoke<boolean>("toggle_always_on_top"),
  setOpacity: (value: number) => invoke<number>("set_background_opacity", { value }),
  setClickThrough: (enabled: boolean) => invoke<boolean>("set_click_through", { enabled }),

  createBackup: (note?: string) => invoke<BackupRecord>("create_backup", { note: note ?? null }),
  listBackups: () => invoke<BackupRecord[]>("list_backups"),
  verifyBackup: (path: string) => invoke<boolean>("verify_backup", { path }),
  restoreBackup: (path: string) => invoke<string>("restore_backup", { path }),

  exportQuotes: (filter: ExportFilter) => invoke<string>("export_quotes", { filter }),

  diagnostics: () => invoke<Diagnostics>("get_diagnostics"),
  hotkeyStatus: () => invoke<HotkeyStatus>("get_hotkey_status"),
  notificationState: () => invoke<NotificationState>("get_notification_state"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  applyRetentionNow: () => invoke<number>("apply_retention_now"),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  prepareExit: () => invoke<void>("prepare_exit"),
};

interface QuotesPayload {
  quotes: QuoteView[];
  atMs: number;
}

interface CollectorPayload {
  sourceId: string;
  ok: boolean;
  error: string | null;
  atMs: number;
  count: number;
}

export interface EventHandlers {
  onQuotes: (payload: QuotesPayload) => void;
  onCollector: (payload: CollectorPayload) => void;
  onAlert: (event: AlertEvent) => void;
  onWindowChanged: () => void;
  onSettingsChanged: () => void;
  onBackupFailed: (message: string) => void;
}

export async function subscribe(handlers: EventHandlers): Promise<UnlistenFn> {
  const unlisteners = await Promise.all([
    listen<QuotesPayload>("quotes:updated", (event) => handlers.onQuotes(event.payload)),
    listen<CollectorPayload>("collector:status", (event) => handlers.onCollector(event.payload)),
    listen<AlertEvent>("alerts:triggered", (event) => handlers.onAlert(event.payload)),
    listen("window:changed", () => handlers.onWindowChanged()),
    listen("settings:changed", () => handlers.onSettingsChanged()),
    listen<string>("backup:failed", (event) => handlers.onBackupFailed(event.payload)),
  ]);
  return () => {
    unlisteners.forEach((unlisten) => unlisten());
  };
}
