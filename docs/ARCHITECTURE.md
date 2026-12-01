# ARCHITECTURE — BT Market Monitor V1.0

本文件描述**当前代码实际实现**的结构。与 `docs/reference/BT_Market_Monitor_V1.0_Technical_Development_Spec.md` 冲突时，以规格为准；本文件第 10 节列出所有已知偏差与理由。

## 1. 一句话

单进程 Tauri 2 桌面应用：React 只负责渲染与交互，Rust 负责一切副作用（采集、SQLite、预警、备份、导出、窗口/系统集成），两侧通过 33 个 command + 6 个 event 通信。

## 2. 分层与模块地图

```
src/                          React 19 + TS + Vite
├─ app/App.tsx                根组件：三态切换、面板、通知条、玻璃 alpha
├─ components/
│  ├─ TitleBar.tsx            拖拽区、模式切换、置顶、穿透、设置、关闭
│  └─ ui.tsx                  StatusBadge / Change / PriceText / Toggle / Field / Segmented
├─ features/
│  ├─ Views.tsx               CompactView(A) / GlassView(D) / DetailView(B) + FX 价差卡
│  ├─ PriceChart.tsx          ECharts：分时折线 + K 线蜡烛（本地聚合）
│  └─ Panels.tsx              首次启动、设置、预警、备份/导出、分类与品种
├─ services/api.ts            invoke 包装 + 事件订阅 + 错误归一化
├─ stores/app.ts              zustand：唯一前端状态源
└─ styles/global.css          设计令牌、浅/深色、红涨绿跌、三态布局

src-tauri/src/
├─ lib.rs                     组装：插件、setup、窗口事件、热键、维护任务
├─ commands.rs                command 层（33 个）+ AppState
├─ scheduler.rs               采集循环 + collect_once（唯一实现）
├─ sources.rs                 Adapter trait + 新浪实现 + normalize
├─ market.rs                  QuoteView 组装、涨跌计算、FX 价差
├─ bars.rs                    本地 K 线聚合（不落库，按需计算）
├─ alerts.rs                  预警状态机 + Windows 通知
├─ db.rs                      SQLite：迁移、repository、导出查询、备份
├─ backup.rs                  在线备份、完整性校验、暂存式恢复
├─ export.rs                  CSV / XLSX
├─ window.rs                  三态几何、亚克力、多屏回退、窗口状态持久化
├─ models.rs                  前后端 DTO（camelCase）
├─ errors.rs                  稳定错误码
└─ util.rs                    时间、十进制、分桶、指纹
```

## 3. 采集流水线

```
tokio loop (scheduler::spawn)
  └─ 每轮读取 settings 快照（轮询间隔、许可开关）
      └─ db.collectable()  ← category.enabled AND settings.collection_enabled
                                AND binding.enabled AND source<>DISABLED
          └─ SinaAdapter::fetch_quotes(一次批量 GET list=a,b,c…)
              └─ parse per prefix (hf_/gds_/nf_/fx_) → RawQuote
                  └─ normalize() → NormalizedQuote（状态、指纹、基准类型）
                      ├─ db.upsert_reference(昨收/昨结算)
                      └─ db.upsert_quote(按 instrument+source+market_time 去重)
          ├─ emit "quotes:updated" {quotes, atMs}
          ├─ alerts::evaluate() → 触发时 db.insert_alert_event + 系统通知 + emit "alerts:triggered"
          └─ emit "collector:status"
```

失败处理：`SOURCE_HTTP_ERROR` / `SOURCE_UNAVAILABLE` / `SOURCE_PARSE_FAILED` / `SOURCE_EMPTY` 写进 `data_sources.last_error_code` 与 `collector_runs`，并按 `失败次数 × 基础间隔` 退避（上限 +300 秒）。

## 4. 数据状态与基准

- 状态只允许七个值：`REALTIME / DELAYED / UPDATED_UNVERIFIED / STALE / ERROR / MARKET_CLOSED / UNAVAILABLE`（与规格 §2.10 完全一致）。
- 当前实现中，成功取得的新报价一律为 `UPDATED_UNVERIFIED`（来源未声明实时性），年龄超过 `freshness_ttl × 20` 后为 `STALE`。
- **不标 `MARKET_CLOSED`**：OPEN-MKT-01（交易日历）未答，无法可靠判断休市；改由"数据年龄"表达陈旧程度。
- 涨跌基准来自来源字段：`hf_/gds_/fx_` → `ref_type='close'`；`nf_` → `ref_type='settlement'`。界面始终显示"基准类型"，`nf_` 品种不会被称为"昨收"。

## 5. 数据库

单连接 + `Mutex`，WAL、`foreign_keys=ON`、`busy_timeout=5000`。16 张表：

| 表 | 用途 |
|---|---|
| `categories` / `instruments` / `instrument_settings` | 目录、分类开关、单品种采集与保留期限 |
| `data_sources` / `instrument_source_bindings` | 来源注册表与品种映射（含许可与限频） |
| `quotes` | 标准化报价，`UNIQUE(instrument_id, source_id, market_time_ms)` 去重；`0002` 起带 `open_price / high_price / low_price` |
| `price_bars` | 预留：来源原生 K 线（当前只写本地聚合的返回值，不落库） |
| `reference_prices` | 每日基准，`ref_type ∈ close/settlement/local_last_quote` |
| `watchlists` / `watchlist_items` | 自选与排序 |
| `alert_rules` / `alert_events` | 规则与事件（事件**不设外键**，删规则不删历史） |
| `collector_runs` | 每次采集批次的成功率与错误码 |
| `backup_history` | 备份记录 |
| `app_settings` | KV（`app` 键存整份 JSON 设置） |
| `schema_migrations` | 迁移版本 |

**迁移**：`db.rs` 维护有序列表（`0001` 初始 16 表 + seed、`0002` 报价开高低），逐条按 `schema_migrations` 是否已应用执行，每条都自带 `INSERT OR IGNORE`。`SCHEMA_VERSION` = 最新一条，备份记录该值；恢复时**接受更旧的版本**（下次打开自动升级），拒绝比程序更新的备份。

**开/高/低的来源**：`hf_` 8=开、4=高、5=低；`gds_` 8/4/5；`nf_` 2=开、3=高、4=低；`fx_` 5/6/7。字段为 0 或缺失时写入 `NULL`，界面显示 `—` 或"来源未提供"，**不用本地聚合金线或期货序列补齐**。这也意味着升级前已采集的历史行没有这三列（`NULL`），是事实而非缺陷。

K 线聚合（`bars.rs`）：按 `bucket_start` 分桶，`1m/5m/15m/1h` 用 UTC 对齐，`1d/1w/1M` 用本地日历对齐；输出 `bar_origin='local'`。**不做前向填充**，缺口保留。

## 6. 窗口与玻璃

- A：380×280（min 300×140），有装饰，紧凑列表。
- D：460×340（min 320×180），无装饰，`set_effects(Acrylic)` + 前端半透明层。
- B：1040×680（min 760×480），有装饰，图表 + 事实栏。
- 几何顺序：`set_decorations` 必须在 `set_size` 之前（否则 Windows 重新布局非客户区，D 高 29px、B 矮 28px）。
- 尺寸恢复**主动降级**：`Resized` 事件上报物理/逻辑混用且可能晚于模式切换到达，会导致尺寸记到错误模式，因此每模式固定规范几何，`sizes` 只记录不用于恢复，`<200×140` 的值加载时丢弃。
- 玻璃透明度：`AppSettings.background_opacity` → Rust 写入 `window-state.json` → 前端 CSS 变量 `--glass-alpha` → `.shell[data-mode=D]` 的 `background: rgba(var(--glass-rgb), var(--glass-alpha))`。**这是真正驱动渲染的 alpha**，不只是原生 tint。
- 降级：`set_effects` 返回 Err 时 `EffectOutcome.applied=false`，D 模式底部显示"半透明降级"，不再谎称"原生亚克力已启用"。
- 多屏回退：`ensure_on_screen` 计算窗口与所有显示器交集，<30% 可见则移到主屏居中。
- 状态持久化：`window-state.json`（Moved/Resized 节流 800ms，关闭时强制写）。

## 7. 预警状态机

```
armed --条件为真--> triggered（写事件、发通知、armed=false）
triggered --条件为假--> armed（重新布防）
STALE / ERROR / UNAVAILABLE --不触发、不改状态
无基准（change/pct 为 null）--不触发、保持 armed
```

六个规则类型：`price_above / price_below / change_amount_up / change_amount_down / change_pct_up / change_pct_down`。阈值必须 > 0，百分比类型上限 100。

## 8. 备份、恢复、导出

- 备份：`Connection::backup`（SQLite 在线备份）→ 文件 → `PRAGMA integrity_check` → 写 `.manifest.json`（版本、schema、大小、SHA-256）→ 记 `backup_history` → 按 `backup_keep` 删最旧（永不留零份）。
- 每日自动：维护任务每 30 分钟检查，距上次 ≥20 小时且 `backup_enabled` 则执行。
- 恢复：**不在运行时覆盖库**。校验通过后复制为 `btmm.db.restore-pending`，下次启动在打开连接前替换，并把旧库改名为 `btmm-pre-restore-<时间>.db` 保留。
- 导出：CSV（UTF-8 BOM，公式注入转义）与 XLSX（每品种一个工作表）；字段含币种、单位、报价类型、地区、品级、来源、市场时间、获取时间、状态。

## 9. 错误码

`DB_ERROR / IO_ERROR / SERIALIZE_FAILED / NETWORK_ERROR / DECIMAL_PARSE_FAILED / EXPORT_FAILED / SOURCE_HTTP_ERROR / SOURCE_UNAVAILABLE / SOURCE_PARSE_FAILED / SOURCE_EMPTY / INVALID_RETENTION / INVALID_ALERT_RULE / INVALID_MODE / INSTRUMENT_NOT_FOUND / WINDOW_NOT_FOUND / LOCK_POISONED / WINDOW_API_FAILED / AUTOSTART_FAILED / BACKUP_INTEGRITY_FAILED / BACKUP_NOT_FOUND / PATH_NOT_ALLOWED / PATH_UNAVAILABLE / OPEN_FAILED / COLLECT_FAILED / INTERNAL_ERROR`

command 统一返回 `Result<T, AppError>`，序列化为 `{code, message, detail}`。

## 10. 已知偏差与理由（必须如实告知）

| 偏差 | 理由 | 影响 |
|---|---|---|
| 没有来源原生 K 线，全部本地聚合 | 东财参数試不出可用组合，且原生 K 线许可未核 | 安装后从零开始积累；界面明确标注"本地聚合" |
| 不标 `MARKET_CLOSED` | OPEN-MKT-01 未答，无可靠日历 | 休市时显示"未验证 + 数据年龄" |
| 参考价用来源昨收/昨结算，而非本地推演 | 来源给了更权威的基准，且带类型 | 无本地"昨日最后报价"推断，避免冒充收盘 |
| 恢复需重启生效 | 运行中覆盖 SQLite 文件会损坏库 | 用户需退出并重启一次 |
| 快捷键可在设置里改，但需重启生效 | 未实现动态重注册 | 改完提示重启 |
| 首次启动必须至少选一个分类 | 规格 §2.8 明确 | 不能"稍后再配"（该条仍 OPEN） |
| 安装为 currentUser | 原型沿用；OPEN-REL-02 未批 | 仅当前用户可见 |
| 无代码签名 | OPEN-REL-01 未答 | SmartScreen 可能提示 |
| 无自动更新 | OPEN-REL-03 未答 | 手动安装新版本 |
| A 模式点击行切换到 B | 规格允许 UI Agent 提案交互路径 | 单击 = 进详情 |
| 玻璃 `glassApplied` 语义 | 只有 `set_effects` 成功才为 true | 失败时显示降级 |
| 图表"最高/最低"是**本地聚合区间**的最值，事实栏"最高/最低"是**来源当日**快照值 | 两者来源不同：图表画的是本机采集到的时间序列，事实栏读的是最新快照字段 | 两者可能不一致（跨日、或本地记录了盘中更高价）；图表脚注写明"本地聚合" |
| 图表与事实栏的"开/高/低"可能为 `—` | 升级前采集的历史行没有这三列；来源休市返回空时不写新行 | 不补造、不推算，缺失即缺失 |
| 专业视图是本地 UI 偏好（`localStorage.btmm.proView`） | 纯阅读偏好，不涉及产品数据，不进数据库/导出 | 换机器不带走；不影响 A/D |

## 11. 未实现（V1.0 收尾前需补齐）

- 原生 K 线 adapter（需要许可明确的来源）。
- 交易日历与 `MARKET_CLOSED` 判定。
- 未送达通知的失焦记录（OPEN-ALT-03）。
- 自定义保存天数的 UI（OPEN-HIS-02）、分层保留（OPEN-HIS-03）。
- 快捷键冲突引导弹窗（OPEN-SYS-01）、动态重注册。
- 代码签名、自动更新、日志导出包（OPEN-REL-01/03/05）。
- 24 小时长跑与 Win10 回归（验收矩阵见 `docs/TEST_PLAN.md`）。
