# CHANGELOG

## 1.1.0 — 2026-12-01

设计主轴定为 **A（Quiet Terminal）**，把方向 B 收进 B 模式作为可切换的「专业视图」，并收口 `docs/DESIGN-PLAN.md` §7 的 P0/P1。

### 新增

- **B 模式「专业视图」**（默认关闭，`localStorage.btmm.proView` 记忆）：图表下方多列表格 `品种 / 最新 / 涨跌 / 买 / 卖 / 量 / 开 / 高 / 低`；行为自选 + 当前品种，选中行金色左边条；缺失字段显示 `—` 并注明"来源未提供"。
- **来源快照的当日开/高/低**：`hf_`(8/4/5)、`gds_`(8/4/5)、`nf_`(2/3/4)、`fx_`(5/6/7) 解析进 `quotes.open_price/high_price/low_price`（迁移 `0002`），`QuoteView` 透出 `open/high/low`。字段缺失或为 0 时写 `NULL`，**不推算、不用本地 K 线补齐**。
- **A 模式迷你走势**：34×12 sparkline，`<3` 个采样点不画；只累积本次运行内观察到的报价（切换模式不丢、重启即空），不读数据库历史。
- **键盘可达**：`Ctrl+1/2/3` 切模式、`↑↓` 在自选中移动、`Enter` 进详情、`Esc` 关面板；焦点在输入框内一概不响应。
- **错误重试**：启动失败界面与图表读取失败都带「重试」按钮（原来只有错误文本）。
- **A 模式三档空态**：自选为空 / 已有品种但等待首批报价（带"立即刷新"）/ 正常列表。

### 变更

- **A 模式行结构**：5 列网格（状态点 · 名称·代码 · 走势 · 最新价 · 涨跌），状态从"点 + 文字徽章"降为 5px 圆点（`title` 给完整解释），陈旧行 `opacity .72`，底部显示"N 个品种数据陈旧"。
- **图表**：新增 `最高/最低` 灰点线（本地聚合区间）与金色 `基准` 虚线并列；标签加半透明底色板并用 `markLine.z=6` 置顶，避免被折线穿过。
- **事实栏**：`今开`、`最高/最低`、`成交量` 拆成独立行，避免一行三数字折行。
- **面板**：`≤560px` 窗口下面板改为全屏覆盖 + 头部 sticky + `←` 返回（此前 432px 抽屉比 A/D 窗口宽）。
- **包体**：ECharts 改为按需注册（Line/Candlestick/Grid/Tooltip/AxisPointer/MarkLine/MarkPoint/Canvas）并把图表改为懒加载 —— 主包 1.4 MB → **287 KB**（gzip 88 KB），图表 530 KB（gzip 179 KB）仅 B 模式加载。
- **文档**：`docs/PLAN.md` 重排（P0 只剩本机闭环不了的验收项）、`docs/DESIGN-PLAN.md` 新增 §10、`docs/ARCHITECTURE.md` 补迁移与开高低来源。

### 修复

- **备份恢复的版本校验过严**：原来要求备份版本与当前版本完全相等，导致升级后无法恢复旧备份。改为**接受更旧版本**（下次打开自动跑迁移），只拒绝比程序更新的备份。
- **迁移器只能跑一次**：原来用单个 `SCHEMA_VERSION` 常量判断，新增迁移永远不会执行；改为有序迁移列表逐条检查。
- **620px 媒体查询把 A/D 行布局覆盖回旧列数**：A 380 / D 460 一直命中该断点，新 5 列布局会被打回 3 列；已改写为 5 列窄间距版本。
- **全局 focus ring**：补 `:where(button, input, select, textarea, [tabindex]):focus-visible`（低优先级，不覆盖组件自带样式）。
- **`ghost-button` / `segmented__item` 的 disabled**：补视觉与指针态。
- **恢复备份改为内联二次确认**：点「恢复」先出现「覆盖当前数据库并重启生效？」+ 确认/取消（6 秒自动收回），不再一键覆盖数据库；确认态下隐藏校验/定位，避免按钮挤成一行。

### 已知边界

- 升级前采集的历史行没有开/高/低（`NULL`），专业视图显示 `—`；这是事实，不做回填。
- 图表"最高/最低"是本机聚合区间，事实栏"最高/最低"是来源当日快照，两者可能不一致（跨日或盘中极值），两处都标了口径。
- 主题、Win10、DPI 其它档位、24 小时长跑仍未验收（见 `docs/TEST_PLAN.md` §7）。

## 1.0.0 — 2026-12-01

首个按规格重建的可运行版本。旧 `0.1.0` 只是 Stage 0A 窗口壳原型（三态占位、无行情、无数据库），已归档到 `_archive/legacy-source-snapshot-0.1.0.zip`，不再作为构建基线。

### 新增

- **行情内核**：来源注册表 + `MarketDataAdapter` trait + 新浪实现（`hf_/gds_/nf_/fx_` 四类字段解析）、批量请求、按来源限流、失败指数退避、`collector_runs` 记录。
- **真实覆盖**：14 个品种接通（XAU/XAG、Au99.99、Au(T+D)、沪铜/沪铝/沪锌主力、WTI、Brent、USD/CNY、USD/CNH、PVC/PP/LLDPE 主力）；10 个无来源品种如实显示 `UNAVAILABLE`。
- **SQLite**：16 张表、`schema_migrations`、WAL、按 `(instrument, source, market_time)` 去重、逐品种保留期限（默认永久）。
- **本地 K 线**：分时/1m/5m/15m/1h/日/周/月，从采集记录聚合，`bar_origin='local'`，缺口不填充。
- **三态 UI**：A 紧凑列表、D 悬浮亚克力面板、B 详情（ECharts 折线/蜡烛 + 报价事实栏 + FX 价差卡）。
- **玻璃与透明度**：原生 Acrylic 请求 + `--glass-alpha` 真正驱动背景渲染；失败时显示"半透明降级"。
- **窗口状态**：模式/坐标/尺寸/置顶/透明度持久化（节流 800ms + 关闭时强制写）；多屏可见性回退。
- **预警**：六类规则状态机（armed/triggered/re-arm）、陈旧数据不触发、Windows 系统通知、触发历史。
- **备份/恢复**：SQLite 在线备份 + `integrity_check` + SHA-256 manifest + 保留 7 份；每日自动；恢复暂存到下次启动。
- **导出**：CSV（UTF-8 BOM、公式注入转义）与 XLSX（每品种一表）。
- **系统集成**：单实例、两个全局快捷键、开机启动开关、真实错误码。
- **文档**：`ARCHITECTURE.md`、`API_CONTRACTS.md`、`DATA_SOURCES.md`（含实测 fixture）、`TEST_PLAN.md`、`DECISIONS-ENGINEERING.md`。

### 修复（相对旧原型）

- 补上 `[features] custom-protocol`：旧原型缺该 feature，直接 cargo release 会去连 `devUrl` 显示"localhost 拒绝连接"。
- `glass_applied` 不再按 `mode == D` 硬编码，改为记录真实 `set_effects` 结果。
- D 模式背景 alpha 不再写死 0.55/0.40，改由设置驱动（40%–100%）。
- 窗口尺寸不再每次套用固定值：保存的尺寸参与恢复路径（模式切换仍是规范尺寸，见 ARCHITECTURE §10）。
- 热键注册失败不再无条件打印 "registered"。
- 所有 command 返回稳定错误码，不再只有字符串。

### 视觉 v4（用户指定：液体毛玻璃 + 黑金）

- 深色为默认主题：近黑底 `#08090b` + 顶部金色环境光；浅色为香槟金（跟随系统时）。
- 液体玻璃只用于浮层（标题栏、底栏、面板、toast、FX 卡、首启卡），四层结构：光学 blur + 半透明 tint + 镜面高光边 + 内容层；列表主体不被 filter 覆盖，数字保持清晰。
- 金色（`#d9b45e / #f2dca4 / #8a6c2f`）只编码"选中/焦点/品牌/分组标题"，**不参与涨跌**；涨跌仍为 `#ff5a4c / #3ecfa0`。
- 图表新增金色虚线基准（昨收/昨结算）+ 右侧"基准 3654.15"直接标注；网格降到 4.5% 白。
- 设置页新增「主题：跟随系统 / 黑金 / 浅色」；`html[data-theme]` 可强制覆盖系统偏好。
- 首启时窗口临时放大到 760×620 以容纳卡片，完成后恢复所选模式几何。

### 数据来源

- 新浪财经 `hq.sinajs.cn`：`license_status=unverified`、`validation_state=DEGRADED`、`automation_allowed=0`；用户显式确认后启用，可一键关闭。字段布局与 14 条原始响应见 `tests/fixtures/sina-live-2026-11-30.json`。

### 未完成

代码签名、自动更新、原生 K 线来源、交易日历/`MARKET_CLOSED`、Win10 回归、24 小时长跑。详见 `docs/ARCHITECTURE.md` §11。

