/**
 * Application store.
 *
 * Owns the single source of truth the UI reads: the bootstrap snapshot plus the
 * live quote/alert streams. Every mutation goes through the Rust command layer;
 * nothing is optimistically invented here.
 */

import { create } from "zustand";
import { api, errorText, subscribe, type AppError } from "@/services/api";
import { checkForUpdate, installPendingUpdate } from "@/services/updater";
import type {
  AlertEvent,
  AlertKind,
  AlertRule,
  AppSettings,
  BackupRecord,
  Bootstrap,
  CompactSpan,
  Diagnostics,
  Instrument,
  NotificationState,
  QuoteView,
  WindowMode,
  WindowState,
} from "@/types";

export type PanelKind =
  | "none"
  | "settings"
  | "alerts"
  | "backup"
  | "diagnostics"
  | "categories";

export interface Toast {
  id: number;
  text: string;
  tone: "info" | "warn" | "error" | "success";
}

interface CollectorState {
  ok: boolean;
  error: string | null;
  atMs: number;
  count: number;
}

interface AppStore {
  ready: boolean;
  error: string | null;
  boot: Bootstrap | null;
  instruments: Instrument[];
  quotes: QuoteView[];
  watchlist: string[];
  settings: AppSettings | null;
  windowState: WindowState | null;
  alerts: AlertRule[];
  events: AlertEvent[];
  backups: BackupRecord[];
  diagnostics: Diagnostics | null;
  /** Whether Windows will actually show a toast right now. */
  notificationState: NotificationState | null;
  /** Alerts triggered since the user last opened/marked the alert panel. */
  unreadAlerts: number;
  collector: CollectorState | null;

  panel: PanelKind;
  onboarding: boolean;
  selectedId: string | null;
  timeframe: string;
  /** A/D sparkline window: all observed samples, last hour, or last day. */
  compactSpan: CompactSpan;
  refreshing: boolean;
  toast: Toast | null;

  init: () => Promise<void>;
  restartSubscriptions: () => void;
  setPanel: (panel: PanelKind) => void;
  setSelected: (id: string) => void;
  setTimeframe: (tf: string) => void;
  setCompactSpan: (span: CompactSpan) => void;
  showToast: (text: string, tone?: Toast["tone"]) => void;
  dismissToast: () => void;

  completeFirstRun: (categoryIds: string[], accept: boolean) => Promise<void>;
  refreshQuotes: () => Promise<void>;
  setMode: (mode: WindowMode) => Promise<void>;
  togglePin: () => Promise<void>;
  setOpacity: (value: number) => Promise<void>;
  toggleClickThrough: () => Promise<void>;
  reloadWindow: () => Promise<void>;

  saveSettings: (patch: AppSettings) => Promise<void>;
  toggleCategory: (categoryId: string, enabled: boolean) => Promise<void>;
  toggleInstrument: (instrumentId: string, enabled: boolean) => Promise<void>;
  setRetention: (instrumentId: string, days: number | null) => Promise<void>;

  addWatch: (id: string) => Promise<void>;
  removeWatch: (id: string) => Promise<void>;
  moveWatch: (id: string, delta: number) => Promise<void>;

  loadAlerts: () => Promise<void>;
  createAlert: (instrumentId: string, kind: AlertKind, threshold: string, note?: string) => Promise<boolean>;
  updateAlert: (ruleId: string, kind: AlertKind, threshold: string, note?: string) => Promise<boolean>;
  toggleAlert: (ruleId: string, enabled: boolean) => Promise<void>;
  deleteAlert: (ruleId: string) => Promise<void>;

  loadBackups: () => Promise<void>;
  createBackup: (note?: string) => Promise<void>;
  restoreBackup: (path: string) => Promise<void>;
  loadDiagnostics: () => Promise<void>;
  loadNotificationState: () => Promise<void>;
  loadUnreadAlerts: () => Promise<void>;
  acknowledgeAlerts: () => Promise<void>;

  /** Self-update state; "available" is informational until the user installs. */
  updateState: "idle" | "checking" | "latest" | "available" | "downloading" | "error";
  updateVersion: string | null;
  updateNotes: string | null;
  updateProgress: number;
  updateError: string | null;
  checkUpdate: (silent?: boolean) => Promise<void>;
  installUpdate: () => Promise<void>;

  exportData: (instrumentIds: string[], fromMs: number, toMs: number, format: "csv" | "xlsx") => Promise<void>;
}

let toastSeed = 0;
let unlisten: (() => void) | null = null;
const storedSpan = localStorage.getItem("btmm.compactSpan");

function quoteError(error: unknown): string {
  return errorText(error);
}

export const useApp = create<AppStore>((set, get) => ({
  ready: false,
  error: null,
  boot: null,
  instruments: [],
  quotes: [],
  watchlist: [],
  settings: null,
  windowState: null,
  alerts: [],
  events: [],
  backups: [],
  diagnostics: null,
  notificationState: null,
  unreadAlerts: 0,
  collector: null,
  updateState: "idle",
  updateVersion: null,
  updateNotes: null,
  updateProgress: 0,
  updateError: null,

  panel: "none",
  onboarding: false,
  selectedId: null,
  timeframe: "tick",
  compactSpan: storedSpan === "1h" || storedSpan === "1d" ? storedSpan : "tick",
  refreshing: false,
  toast: null,

  init: async () => {
    try {
      const boot = await api.bootstrap();
      const selected =
        boot.watchlist[0] ?? boot.instruments.find((i) => i.availability === "available")?.instrumentId ?? null;
      set({
        ready: true,
        error: null,
        boot,
        instruments: boot.instruments,
        quotes: boot.quotes,
        watchlist: boot.watchlist,
        settings: boot.settings,
        windowState: boot.window,
        onboarding: boot.firstRun,
        selectedId: selected,
      });
      get().restartSubscriptions();
      void get().loadAlerts();
      void get().loadBackups();
      void get().loadNotificationState();
      void get().loadUnreadAlerts();
      // A quiet check once per launch: it only populates the settings panel and
      // never downloads without the user pressing install.
      window.setTimeout(() => void get().checkUpdate(true), 30_000);
    } catch (error) {
      set({ ready: true, error: quoteError(error) });
    }
  },

  restartSubscriptions: () => {
    unlisten?.();
    unlisten = null;
    void subscribe({
      onQuotes: (payload) => set({ quotes: payload.quotes }),
      onCollector: (payload) => {
        const previous = get().collector;
        set({
          collector: {
            ok: payload.ok,
            error: payload.error,
            atMs: payload.atMs,
            count: payload.count,
          },
        });
        if (!payload.ok && previous?.ok !== false) {
          get().showToast(`采集失败：${payload.error ?? "未知错误"}`, "error");
        }
      },
      onAlert: (event) => {
        set({
          events: [event, ...get().events].slice(0, 500),
          unreadAlerts: get().unreadAlerts + 1,
        });
        // A suppressed toast reports success, so say so in the in-app toast
        // instead of letting the user believe the alert was delivered.
        const state = get().notificationState;
        const silenced = state !== null && state.verdict === "restricted";
        get().showToast(
          silenced
            ? `预警触发：${event.triggerPrice}（系统通知已静音，仅应用内提示）`
            : `预警触发：${event.triggerPrice}`,
          "warn"
        );
        void get().loadAlerts();
        void get().loadNotificationState();
      },
      onWindowChanged: () => {
        void get().reloadWindow();
      },
      onSettingsChanged: () => {
        void api.settings().then((settings) => set({ settings }));
        void api.instruments().then((instruments) => set({ instruments }));
      },
      onBackupFailed: (message) => get().showToast(`自动备份失败：${message}`, "error"),
    }).then((dispose) => {
      unlisten = dispose;
    });
  },

  setPanel: (panel) => set({ panel }),
  setSelected: (id) => set({ selectedId: id }),
  setTimeframe: (tf) => set({ timeframe: tf }),
  setCompactSpan: (span) => {
    // Cosmetic reading preference, so it never touches the database.
    localStorage.setItem("btmm.compactSpan", span);
    set({ compactSpan: span });
  },

  showToast: (text, tone = "info") => {
    const toast: Toast = { id: ++toastSeed, text, tone };
    set({ toast });
    window.setTimeout(() => {
      if (get().toast?.id === toast.id) {
        set({ toast: null });
      }
    }, 4200);
  },
  dismissToast: () => set({ toast: null }),

  completeFirstRun: async (categoryIds, accept) => {
    try {
      const boot = await api.completeFirstRun(categoryIds, accept);
      set({
        boot,
        onboarding: false,
        instruments: boot.instruments,
        quotes: boot.quotes,
        settings: boot.settings,
        watchlist: boot.watchlist,
        selectedId:
          boot.watchlist[0] ??
          boot.instruments.find((i) => i.availability === "available")?.instrumentId ??
          null,
      });
      get().showToast(
        accept ? "已开始采集（来源许可未核实的接口）" : "已按你的选择关闭未核实来源的采集",
        "info"
      );
      // First run opens a large window for the onboarding card; returning to the
      // chosen mode also restores the canonical geometry.
      await get().setMode((get().windowState?.mode ?? boot.window.mode) as WindowMode);
    } catch (error) {
      get().showToast(`初始化失败：${quoteError(error)}`, "error");
    }
  },

  refreshQuotes: async () => {
    if (get().refreshing) return;
    set({ refreshing: true });
    try {
      await api.refreshNow();
      const quotes = await api.quotes();
      set({ quotes });
    } catch (error) {
      get().showToast(`刷新失败：${quoteError(error)}`, "error");
    } finally {
      set({ refreshing: false });
    }
  },

  setMode: async (mode) => {
    try {
      const windowState = await api.setMode(mode);
      set({ windowState });
      // A/D/B changes the usable width; force the chart container to re-measure.
      window.dispatchEvent(new Event("resize"));
    } catch (error) {
      get().showToast(`切换形态失败：${quoteError(error)}`, "error");
    }
  },

  togglePin: async () => {
    try {
      const alwaysOnTop = await api.togglePin();
      const current = get().windowState;
      if (current) set({ windowState: { ...current, alwaysOnTop } });
    } catch (error) {
      get().showToast(`置顶切换失败：${quoteError(error)}`, "error");
    }
  },

  setOpacity: async (value) => {
    const current = get().windowState;
    if (current) set({ windowState: { ...current, backgroundOpacity: value } });
    try {
      await api.setOpacity(value);
      await get().reloadWindow();
    } catch (error) {
      get().showToast(`透明度设置失败：${quoteError(error)}`, "error");
    }
  },

  toggleClickThrough: async () => {
    const current = get().windowState;
    if (!current) return;
    try {
      const enabled = await api.setClickThrough(!current.clickThrough);
      set({ windowState: { ...current, clickThrough: enabled } });
      if (enabled) {
        get().showToast("鼠标穿透已开启，按 Ctrl+Shift+P 关闭", "warn");
      }
    } catch (error) {
      get().showToast(`穿透切换失败：${quoteError(error)}`, "error");
    }
  },

  reloadWindow: async () => {
    try {
      const windowState = await api.windowState();
      set({ windowState });
    } catch {
      /* the window may be closing */
    }
  },

  saveSettings: async (patch) => {
    try {
      const settings = await api.updateSettings(patch);
      set({ settings });
      get().showToast("设置已保存", "success");
    } catch (error) {
      get().showToast(`保存失败：${quoteError(error)}`, "error");
    }
  },

  toggleCategory: async (categoryId, enabled) => {
    try {
      const instruments = await api.setCategoryEnabled(categoryId, enabled);
      set({
        instruments,
        boot: get().boot
          ? {
              ...get().boot!,
              categories: get().boot!.categories.map((c) =>
                c.categoryId === categoryId ? { ...c, enabled } : c
              ),
            }
          : null,
      });
    } catch (error) {
      get().showToast(`分类切换失败：${quoteError(error)}`, "error");
    }
  },

  toggleInstrument: async (instrumentId, enabled) => {
    try {
      const instruments = await api.setInstrumentEnabled(instrumentId, enabled);
      set({ instruments });
    } catch (error) {
      get().showToast(`品种开关失败：${quoteError(error)}`, "error");
    }
  },

  setRetention: async (instrumentId, days) => {
    try {
      const instruments = await api.setInstrumentRetention(instrumentId, days);
      set({ instruments });
      get().showToast(
        days === null ? "已改为按分类默认保留" : `该品种保留 ${days} 天`,
        "success"
      );
    } catch (error) {
      get().showToast(`保留期限设置失败：${quoteError(error)}`, "error");
    }
  },

  addWatch: async (id) => {
    const next = [...get().watchlist.filter((x) => x !== id), id];
    try {
      const watchlist = await api.setWatchlist(next);
      set({ watchlist });
    } catch (error) {
      get().showToast(`加入自选失败：${quoteError(error)}`, "error");
    }
  },

  removeWatch: async (id) => {
    const next = get().watchlist.filter((x) => x !== id);
    try {
      const watchlist = await api.setWatchlist(next);
      set({ watchlist });
    } catch (error) {
      get().showToast(`移出自选失败：${quoteError(error)}`, "error");
    }
  },

  moveWatch: async (id, delta) => {
    const current = [...get().watchlist];
    const index = current.indexOf(id);
    const target = index + delta;
    if (index < 0 || target < 0 || target >= current.length) return;
    [current[index], current[target]] = [current[target], current[index]];
    try {
      const watchlist = await api.setWatchlist(current);
      set({ watchlist });
    } catch (error) {
      get().showToast(`排序失败：${quoteError(error)}`, "error");
    }
  },

  loadAlerts: async () => {
    try {
      const [rules, events] = await Promise.all([api.alertRules(), api.alertEvents(undefined, 200)]);
      set({ alerts: rules, events });
    } catch (error) {
      set({ error: (error as AppError).message ?? String(error) });
    }
  },

  createAlert: async (instrumentId, kind, threshold, note) => {
    try {
      await api.createAlert(instrumentId, kind, threshold, note);
      await get().loadAlerts();
      get().showToast("预警规则已创建", "success");
      return true;
    } catch (error) {
      get().showToast(`创建预警失败：${quoteError(error)}`, "error");
      return false;
    }
  },

  updateAlert: async (ruleId, kind, threshold, note) => {
    try {
      const rules = await api.updateAlert(ruleId, kind, threshold, note);
      set({ alerts: rules });
      get().showToast("预警规则已更新并重新布防", "success");
      return true;
    } catch (error) {
      get().showToast(`更新预警失败：${quoteError(error)}`, "error");
      return false;
    }
  },

  toggleAlert: async (ruleId, enabled) => {
    try {
      const rules = await api.setAlertEnabled(ruleId, enabled);
      set({ alerts: rules });
    } catch (error) {
      get().showToast(`预警开关失败：${quoteError(error)}`, "error");
    }
  },

  deleteAlert: async (ruleId) => {
    try {
      const rules = await api.deleteAlert(ruleId);
      set({ alerts: rules });
    } catch (error) {
      get().showToast(`删除预警失败：${quoteError(error)}`, "error");
    }
  },

  loadBackups: async () => {
    try {
      const backups = await api.listBackups();
      set({ backups });
    } catch {
      /* not fatal */
    }
  },

  createBackup: async (note) => {
    try {
      await api.createBackup(note);
      await get().loadBackups();
      get().showToast("备份完成并通过完整性校验", "success");
    } catch (error) {
      get().showToast(`备份失败：${quoteError(error)}`, "error");
    }
  },

  restoreBackup: async (path) => {
    try {
      const message = await api.restoreBackup(path);
      get().showToast(message, "warn");
    } catch (error) {
      get().showToast(`恢复失败：${quoteError(error)}`, "error");
    }
  },

  loadDiagnostics: async () => {
    try {
      const diagnostics = await api.diagnostics();
      set({ diagnostics });
    } catch (error) {
      get().showToast(`诊断信息读取失败：${quoteError(error)}`, "error");
    }
  },

  loadNotificationState: async () => {
    try {
      const notificationState = await api.notificationState();
      set({ notificationState });
    } catch {
      /* the probe is advisory; a failure must not break the window */
    }
  },

  loadUnreadAlerts: async () => {
    try {
      const unreadAlerts = await api.unreadAlertCount();
      set({ unreadAlerts });
    } catch {
      /* count is cosmetic; never break the window over it */
    }
  },

  checkUpdate: async (silent = false) => {
    set({ updateState: "checking", updateError: null });
    try {
      const found = await checkForUpdate();
      if (found) {
        set({
          updateState: "available",
          updateVersion: found.version,
          updateNotes: found.notes,
        });
        if (!silent) get().showToast(`发现新版本 ${found.version}`, "info");
      } else {
        set({ updateState: "latest", updateVersion: null, updateNotes: null });
      }
    } catch (error) {
      set({ updateState: "error", updateError: quoteError(error) });
      if (!silent) get().showToast(`检查更新失败：${quoteError(error)}`, "error");
    }
  },

  installUpdate: async () => {
    set({ updateState: "downloading", updateProgress: 0, updateError: null });
    try {
      await installPendingUpdate((percent) => set({ updateProgress: percent }));
      // installPendingUpdate relaunches on success; reaching here means nothing
      // was installed, so say so instead of pretending it worked.
      set({ updateState: "available" });
    } catch (error) {
      set({ updateState: "error", updateError: quoteError(error) });
      get().showToast(`更新失败：${quoteError(error)}`, "error");
    }
  },

  acknowledgeAlerts: async () => {
    try {
      await api.acknowledgeAlerts();
      set({
        unreadAlerts: 0,
        events: get().events.map((event) => ({ ...event, acknowledged: true })),
      });
    } catch (error) {
      get().showToast(`标记已读失败：${quoteError(error)}`, "error");
    }
  },

  exportData: async (instrumentIds, fromMs, toMs, format) => {
    try {
      const path = await api.exportQuotes({ instrumentIds, fromMs, toMs, format });
      get().showToast(`已导出：${path}`, "success");
      await api.revealPath(path).catch(() => undefined);
    } catch (error) {
      get().showToast(`导出失败：${quoteError(error)}`, "error");
    }
  },
}));

export function instrumentName(instruments: Instrument[], id: string): string {
  return instruments.find((i) => i.instrumentId === id)?.displayName ?? id;
}

export function instrumentById(instruments: Instrument[], id: string): Instrument | undefined {
  return instruments.find((i) => i.instrumentId === id);
}

