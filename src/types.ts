/** Wire types — must mirror src-tauri/src/models.rs 1:1 (camelCase serde). */

export type WindowMode = "A" | "D" | "B";

export type DataStatus =
  | "REALTIME"
  | "DELAYED"
  | "UPDATED_UNVERIFIED"
  | "STALE"
  | "ERROR"
  | "MARKET_CLOSED"
  | "UNAVAILABLE";

export interface Category {
  categoryId: string;
  name: string;
  sortOrder: number;
  enabled: boolean;
}

export interface Instrument {
  instrumentId: string;
  categoryId: string;
  symbol: string;
  displayName: string;
  marketCode: string;
  quoteType: string;
  quoteCurrency: string;
  quoteUnit: string;
  priceScale: number;
  region: string | null;
  grade: string | null;
  productFamily: string | null;
  isPinned: boolean;
  sortOrder: number;
  collectionEnabled: boolean;
  retentionDays: number | null;
  displayDecimals: number | null;
  sourceId: string | null;
  sourceSymbol: string | null;
  sourceState: string;
  availability: "available" | "unavailable" | "disabled";
}

export interface QuoteView {
  instrumentId: string;
  sourceId: string;
  marketTimeMs: number;
  fetchedAtMs: number;
  price: string;
  currency: string;
  unit: string;
  quoteType: string;
  dataStatus: DataStatus;
  bid: string | null;
  ask: string | null;
  volume: string | null;
  /** Day open/high/low from the source snapshot; null = source did not publish it. */
  open: string | null;
  high: string | null;
  low: string | null;
  referencePrice: string | null;
  referenceType: string | null;
  change: string | null;
  changePct: string | null;
  ageMs: number;
  staleAfterSecs: number;
}

export interface Bar {
  timeMs: number;
  open: string;
  high: string;
  low: string;
  close: string;
  volume: string | null;
  barOrigin: string;
}

export type AlertKind =
  | "price_above"
  | "price_below"
  | "change_amount_up"
  | "change_amount_down"
  | "change_pct_up"
  | "change_pct_down";

export interface AlertRule {
  ruleId: string;
  instrumentId: string;
  kind: AlertKind;
  threshold: string;
  enabled: boolean;
  armed: boolean;
  triggeredAtMs: number | null;
  note: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

export interface AlertEvent {
  eventId: string;
  ruleId: string;
  instrumentId: string;
  kind: AlertKind;
  threshold: string;
  triggerPrice: string;
  triggerTimeMs: number;
  ruleState: string;
  notified: boolean;
  notifyError: string | null;
  /** accepted / failed / suppressed / unknown; null while in flight. */
  notifyResult: string | null;
  /** False until the user opens the alert and marks it read. */
  acknowledged: boolean;
  quoteTimeMs: number | null;
  sourceId: string | null;
  createdAtMs: number;
}

export interface SourceInfo {
  sourceId: string;
  name: string;
  providerName: string | null;
  sourceType: string;
  accessMode: string;
  requiresApiKey: boolean;
  officialDocsUrl: string | null;
  dataUrl: string | null;
  termsUrl: string | null;
  attributionText: string | null;
  licenseStatus: string;
  automationAllowed: boolean;
  minPollIntervalSecs: number;
  freshnessTtlSecs: number | null;
  declaredDelaySecs: number | null;
  validationState: string;
  lastTestedAtMs: number | null;
  lastSuccessAtMs: number | null;
  lastErrorCode: string | null;
  notes: string | null;
}

export interface AppSettings {
  theme: string;
  backgroundOpacity: number;
  alwaysOnTop: boolean;
  autostart: boolean;
  pollIntervalSecs: number;
  defaultRetentionDays: number | null;
  backupEnabled: boolean;
  backupDir: string | null;
  backupKeep: number;
  fxSyncWindowSecs: number;
  acceptUnverifiedLicense: boolean;
  firstRunCompleted: boolean;
  hotkeyShowHide: string;
  hotkeyClickThrough: string;
}

export interface WindowState {
  mode: WindowMode;
  x: number | null;
  y: number | null;
  width: number | null;
  height: number | null;
  alwaysOnTop: boolean;
  backgroundOpacity: number;
  clickThrough: boolean;
  glassApplied: boolean;
  glassEffect: string;
  glassDetail: string | null;
}

export interface FxSpread {
  onshoreInstrumentId: string;
  offshoreInstrumentId: string;
  onshorePrice: string | null;
  offshorePrice: string | null;
  spread: string | null;
  synchronized: boolean;
  timeDiffMs: number | null;
  windowMs: number;
  status: string;
}

export interface BackupRecord {
  backupId: string;
  path: string;
  createdAtMs: number;
  sizeBytes: number;
  schemaVersion: string | null;
  integrityOk: boolean;
  manifestPath: string | null;
  note: string | null;
}

export interface SourceHealth {
  sourceId: string;
  state: string;
  lastError: string | null;
  lastSuccessAtMs: number | null;
}

export interface Diagnostics {
  version: string;
  dbPath: string;
  dbSizeBytes: number;
  logDir: string;
  quoteRows: number;
  alertRows: number;
  lastBackupMs: number | null;
  sources: SourceHealth[];
  appDataDir: string;
}

/**
 * Whether a Windows toast can reach the user right now.
 *
 * Suppressed notifications (Do Not Disturb, focus assist, notification master
 * switch) still report success, so the window asks the shell and shows an in-app
 * banner when `allowed` is false (OPEN-ALT-03).
 */
export interface NotificationState {
  allowed: boolean;
  /** allowed / restricted / unknown. The UI should explain from this field. */
  verdict: "allowed" | "restricted" | "unknown";
  /** Raw SHQueryUserNotificationState value; 0 when the probe failed. */
  code: number;
  reason:
    | "ok"
    | "quiet_time"
    | "busy"
    | "fullscreen"
    | "presentation"
    | "not_present"
    | "toasts_off"
    | "app_disabled"
    | "unknown";
  detail: string;
  toastsEnabled: boolean | null;
  appEnabled: boolean | null;
}

/** Observation window for the A/D sparklines (not a historical chart frame). */
export type CompactSpan = "tick" | "1h" | "1d";

/** Whether each global shortcut actually registered (a conflict is not fatal). */
export interface HotkeyStatus {
  showHide: string;
  showHideOk: boolean;
  clickThrough: string;
  clickThroughOk: boolean;
  error: string | null;
}

export interface Bootstrap {
  version: string;
  settings: AppSettings;
  categories: Category[];
  instruments: Instrument[];
  quotes: QuoteView[];
  watchlist: string[];
  sources: SourceInfo[];
  window: WindowState;
  firstRun: boolean;
  licenseNotice: string;
}

export interface ExportFilter {
  instrumentIds: string[];
  fromMs: number;
  toMs: number;
  format: "csv" | "xlsx";
}

export const STATUS_LABEL: Record<DataStatus, string> = {
  REALTIME: "实时",
  DELAYED: "延迟",
  UPDATED_UNVERIFIED: "未验证",
  STALE: "陈旧",
  ERROR: "错误",
  MARKET_CLOSED: "休市",
  UNAVAILABLE: "不可用",
};

export const STATUS_TITLE: Record<DataStatus, string> = {
  REALTIME: "来源明确声明实时且已实测验证",
  DELAYED: "来源声明为延迟行情",
  UPDATED_UNVERIFIED: "已取得新数据，但来源未声明实时性",
  STALE: "超过来源有效时间",
  ERROR: "请求或解析失败",
  MARKET_CLOSED: "非交易时段，保留最后报价",
  UNAVAILABLE: "无可用免费来源或未配置",
};

export const KIND_LABEL: Record<AlertKind, string> = {
  price_above: "价格高于",
  price_below: "价格低于",
  change_amount_up: "较基准上涨",
  change_amount_down: "较基准下跌",
  change_pct_up: "涨幅高于",
  change_pct_down: "跌幅低于",
};

export const MODE_LABEL: Record<WindowMode, string> = {
  A: "收缩",
  D: "悬浮",
  B: "详情",
};

export const TIMEFRAMES = [
  { key: "tick", label: "分时" },
  { key: "1m", label: "1分" },
  { key: "5m", label: "5分" },
  { key: "15m", label: "15分" },
  { key: "1h", label: "1时" },
  { key: "1d", label: "日线" },
  { key: "1w", label: "周线" },
  { key: "1M", label: "月线" },
] as const;

