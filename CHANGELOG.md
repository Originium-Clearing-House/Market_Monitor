# CHANGELOG

## 1.3.0 — 2026-12-01

卡片布局与 FX 双线，首次加入签名自动更新。

### 新增

- 布局方向 3：A 模式 2×2 报价卡片（会话内迷你走势、分时/1时/日窗口），D 模式单品种大卡，B 模式图表 + 专业表与触发记录并排。
- B 模式 FX 在岸/离岸双曲线；Y 轴与末值精度随波动范围选择（FX 用 4 位小数）。
- 自选可搜索、可上移下移；预警规则可就地编辑并重新布防；每品种可设保留天数。
- 全局快捷键注册失败时设置面板显示原因与备用组合；保存设置立即重新注册。
- 迁移 0004 增加 HDPE/LDPE/HIPS 目录（无来源绑定，不可采集）。
- **签名自动更新**：启动后静默检查 GitHub Releases 的 `latest.json`，设置面板可手动检查、下载并安装；更新包用内置公钥校验签名。
- 调试构建支持 `BTMM_DATA_DIR` 隔离数据目录；新增 `tools/capture-modes.mjs` 截图工具。

### 修复

- release 构建不再弹出控制台窗口（`windows_subsystem = "windows"`）。
- 专业表精简为 6 列（品种/最新/涨跌/买/卖/量），窄窗不再横向滚动；开高低仍在右侧事实栏。
- 设置面板补上「管理分类与品种」入口。

## 1.2.1 — 2026-12-01

安全与正确性补丁。详细交接见 `docs/SECURITY-FIXES-HANDOFF-2026-12-01.md`。

### 修复

- **备份安全**：校验不再删输入库旁的 `-wal/-shm`；清理只作用于受管备份目录，导入库里的任意绝对路径不会再被当成删除指令；恢复前用 SQLite Backup API 保留含 WAL 的完整快照；导入前按真实迁移链与必需表/列校验，伪造或未来版本一律拒绝；同秒备份不再互相覆盖。
- **行情解析**：`nf_`/`fx_` 短行不再越界 panic（release 为 `panic=abort`）；响应体限制 1 MiB；缺市场时间或时间在未来的报价被拒绝，不再拿采集时间冒充市场时间。
- **新鲜度与预警**：陈旧状态改为读取时按来源 TTL 计算；只评估本轮成功、新鲜、允许采集的品种，缺失/关闭/陈旧品种不触发也不重新布防。
- **限流**：手动刷新与后台采集共用 single-flight 门与最小请求间隔，退避封顶 300 秒。
- **周/月线**：周桶改为本地周一、月桶改为本地 1 日，不再把每周/每月都退化成一天；累计成交量改为求增量，缺样本时不出伪精确值。
- **FX**：双方新鲜且时间差在窗口内才显示差值，超窗/陈旧/缺腿只显示价格。
- **专业表**：每行标注币种/单位，不再用首行单位代表全表。
- **导出**：CSV 写入真实 UTF-8 BOM，所有文本列防公式注入；XLSX 文本以字符串写入。
- **通知语义**：`QUNS_QUIET_TIME` 不再被断言为“勿扰”；新增应用级通知开关读取，判定为允许/受限/未知；`notified` 拆分为 `accepted/failed/suppressed/unknown`，`accepted` 只表示请求被受理。
- **未读**：新增迁移 0003，未读状态持久化并跨重启保留；旧历史升级后保持已读；标题栏角标不抢焦点、不发声。
- **验收工具**：`check-dpi.mjs` 更名 `check-webview-layout.mjs`，补 DPR/必需节点/数字裁切断言与失败退出码；文档勘误 CDP 不等于原生 DPI。

### 验证

- `cargo test --lib` **35/35**（含 T01–T24 对应回归）。
- `tsc --noEmit`、`vite build` 通过。
- 未执行：原生 DPI、真实勿扰/应用禁用、Win10 实机与 24 小时长跑（见交接文档）。

## 1.2.0 — 2026-12-01

补上两个此前只有"未执行"标记的验收项：**系统通知被静音时的应用内提示**（OPEN-ALT-03）与 **DPI 四档验收**。

### 新增

- **系统通知可用性探测**（新 command `get_notification_state`）：用 `SHQueryUserNotificationState`（勿扰/专注助手/全屏/演示/锁屏）叠加 `NOC_GLOBAL_SETTING_TOASTS_ENABLED`（通知总开关）判断"现在到底能不能弹通知"。因为被静音时 toast 仍然返回成功，之前用户只会"什么都没看到"。
  - 预警按钮带琥珀色角标，`title` 说明原因；
  - 预警面板顶部横幅写清"为什么弹不出来 + 去哪开"；
  - 预警触发时的应用内 toast 追加"（系统通知已静音，仅应用内提示）"；
  - 后端在静音时记 `alert … fired but notifications are suppressed (reason)`，正常时记 `notification sent (state ok)`，便于事后对照日志。
- **DPI 验收工具** `tools/check-dpi.mjs`：在 100/125/150/200% 四档 `deviceScaleFactor` × A/D/B 三模式下，逐项测横向滚动、越界与字体基准，输出 `docs/screenshots/dpi-report.json`。
- **验收钩子** `BTMM_NOTIFY_STATE_OVERRIDE=quiet_time|toasts_off|busy|fullscreen|ok`：只用于在没有真实勿扰环境时验证 UI，正常使用不会设置。

### 变更

- 专业视图 9 列的最小宽度 660 → **636 px**：1040×680 默认窗口下不再出现横向滚动条（更窄的窗口仍会横向滚动，表头与行同行滚动）。
- 主包 288.86 KB（gzip 88.15 KB）。

### 验证

- `cargo test --lib` **7/7**（新增 `notify_state` 判定用例）。
- DPI 四档 × 三模式：`scrollsX` 全空、`outOfViewport` 全空；B 模式只剩图表光晕的装饰性溢出（容器 `overflow: visible`，不会裁切内容）。
- 勿扰：以 `BTMM_NOTIFY_STATE_OVERRIDE=quiet_time` 启动 → 角标、面板横幅、toast 文案全部到位；正常启动时 `allowed=true`、角标消失。

### 已知限制

- 系统级 DPI 四档（100/125/200%）需要写 `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers` 并注销登录，本会话无法完成（注销会中断会话，且当前非提权）。改用 CDP `deviceScaleFactor` 在"窗口逻辑尺寸不变"前提下做等价验证——这与真实 per-monitor DPI 的页面表现一致，差异只在字体栅格化与 1px 边框的物理宽度。
- 勿扰状态本身无法在本机构造（需要真实开启专注助手），UI 用验收钩子验证；真实判定的 API 路径经 `SHQueryUserNotificationState` 调用，正常状态下返回 `QUNS_ACCEPTS_NOTIFICATIONS`。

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

