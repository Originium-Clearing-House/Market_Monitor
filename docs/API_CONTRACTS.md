# API CONTRACTS — Commands & Events

前端唯一入口：`src/services/api.ts`。任何新增字段都必须同时改 `models.rs`（serde camelCase）与 `src/types.ts`。

错误统一为 `{ code: string; message: string; detail: string | null }`。

## 1. Commands（34）

### 启动与首次运行

| 命令 | 参数 | 返回 |
|---|---|---|
| `get_bootstrap` | — | `Bootstrap` |
| `complete_first_run` | `categoryIds: string[]`, `acceptUnverifiedLicense: boolean` | `Bootstrap` |

### 品种与采集

| 命令 | 参数 | 返回 |
|---|---|---|
| `get_instruments` | — | `Instrument[]` |
| `get_quotes` | — | `QuoteView[]` |
| `refresh_quotes_now` | — | `number`（写入条数；async） |
| `set_category_enabled` | `categoryId`, `enabled` | `Instrument[]` |
| `set_instrument_enabled` | `instrumentId`, `enabled` | `Instrument[]` |
| `set_instrument_retention` | `instrumentId`, `retentionDays: number \| null` | `Instrument[]` |

### 自选与图表

| 命令 | 参数 | 返回 |
|---|---|---|
| `get_watchlist` | — | `string[]` |
| `set_watchlist` | `ids: string[]` | `string[]` |
| `get_price_bars` | `instrumentId`, `timeframe`, `fromMs?`, `toMs?` | `Bar[]` |
| `get_fx_spread` | — | `FxSpread` |

### 预警

| 命令 | 参数 | 返回 |
|---|---|---|
| `list_alert_rules` | `instrumentId?` | `AlertRule[]` |
| `create_alert_rule` | `instrumentId`, `kind`, `threshold`, `note?` | `AlertRule` |
| `set_alert_enabled` | `ruleId`, `enabled` | `AlertRule[]` |
| `delete_alert_rule` | `ruleId` | `AlertRule[]` |
| `list_alert_events` | `instrumentId?`, `limit?` | `AlertEvent[]` |

### 设置与窗口

| 命令 | 参数 | 返回 |
|---|---|---|
| `get_settings` | — | `AppSettings` |
| `update_settings` | `patch: AppSettings` | `AppSettings` |
| `get_window_state` | — | `WindowState` |
| `set_window_mode` | `mode: "A" \| "D" \| "B"` | `WindowState` |
| `toggle_always_on_top` | — | `boolean` |
| `set_background_opacity` | `value: 0.40–1.00` | `number` |
| `set_click_through` | `enabled` | `boolean` |
| `set_autostart` | `enabled` | `boolean` |

### 备份、导出、诊断

| 命令 | 参数 | 返回 |
|---|---|---|
| `create_backup` | `note?` | `BackupRecord` |
| `list_backups` | — | `BackupRecord[]` |
| `verify_backup` | `path` | `boolean` |
| `restore_backup` | `path` | `string`（提示需重启） |
| `export_quotes` | `ExportFilter` | `string`（文件路径） |
| `get_diagnostics` | — | `Diagnostics` |
| `apply_retention_now` | — | `number`（删除行数） |
| `reveal_path` | `path`（必须在应用数据目录内） | `void` |
| `prepare_exit` | — | `void` |

## 2. Events（6）

| 事件 | payload | 触发时机 |
|---|---|---|
| `quotes:updated` | `{ quotes: QuoteView[]; atMs: number }` | 每轮采集成功 |
| `collector:status` | `{ sourceId; ok; error: string \| null; atMs; count }` | 每轮采集结束（成功或失败） |
| `alerts:triggered` | `AlertEvent` | 规则首次满足 |
| `window:changed` | `()` | 模式/置顶/穿透/透明度变化 |
| `settings:changed` | `AppSettings` 或 `()` | 设置保存、首次运行完成 |
| `backup:failed` | `string` | 每日自动备份失败 |

## 3. 关键 DTO

```ts
// 报价视图（派生值全部可空——没有基准就不编造）
QuoteView = {
  instrumentId; sourceId;
  marketTimeMs; fetchedAtMs;          // UTC ms
  price: string; currency; unit; quoteType;
  dataStatus: "REALTIME"|"DELAYED"|"UPDATED_UNVERIFIED"|"STALE"|"ERROR"|"MARKET_CLOSED"|"UNAVAILABLE";
  bid: string|null; ask: string|null; volume: string|null;
  // 来源快照的当日开/高/低（0002 迁移）。来源未提供或为 0 时为 null——
  // 前端显示 "—"，绝不用本地聚合 K 线或期货序列补齐。
  open: string|null; high: string|null; low: string|null;
  referencePrice: string|null;
  referenceType: "close"|"settlement"|"local_last_quote"|null;
  change: string|null; changePct: string|null;
  ageMs: number; staleAfterSecs: number;
}

// K 线（全部来自本地聚合，barOrigin 固定 "local"）
Bar = { timeMs; open; high; low; close; volume|null; barOrigin }

// 窗口
WindowState = {
  mode: "A"|"D"|"B"; x; y; width; height;
  alwaysOnTop; backgroundOpacity; clickThrough;
  glassApplied: boolean; glassEffect: string; glassDetail: string|null;
}

// 来源（含许可与限频，前端据此显示风险提示）
SourceInfo = {
  sourceId; name; providerName; sourceType; accessMode; requiresApiKey;
  officialDocsUrl; dataUrl; termsUrl; attributionText;
  licenseStatus: string;                 // 当前恒为 "unverified"
  automationAllowed: boolean;            // 当前恒为 false（契约未核）
  minPollIntervalSecs; freshnessTtlSecs; declaredDelaySecs;
  validationState: "UNVERIFIED"|"ACTIVE"|"DEGRADED"|"DISABLED";
  lastTestedAtMs; lastSuccessAtMs; lastErrorCode; notes;
}
```

## 4. 前后端约束

1. 价格跨 IPC 一律为十进制字符串；前端只格式化，不做浮点换算后再回写。
2. 前端不得直接访问 SQLite、文件系统或行情源（`capabilities/default.json` 只给窗口拖拽/关闭/显示权限）。
3. 设置变更必须返回保存后的完整 `AppSettings`，前端以返回值覆盖本地草稿。
4. 事件只用于"有新数据"的通知；前端收到后应以后端返回或 `get_*` 的结果为准。
5. `QuoteView.open/high/low` 是来源原值：后端不参与派生，前端不得用 `price` 或本地 bars 填补。
6. 面板/专业视图/走势等纯阅读偏好放前端（`localStorage`），不新增 command，不写数据库。
