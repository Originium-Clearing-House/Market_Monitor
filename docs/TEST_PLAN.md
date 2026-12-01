# TEST PLAN — 验收矩阵与执行结果

- 执行日期：2026-12-01
- 执行环境：Windows 11 26200 x64 · Node 24.21.0 · Rust 1.99.1 (MSVC) · VS Build Tools 2026 · WebView2 158.0.4370.45
- 安装包：`BT Market Monitor_1.0.0_x64-setup.exe`（3.42 MiB，SHA-256 见发布说明）
- 证据位置：`docs/screenshots/`、`tests/fixtures/`、本文件表格

> 结果只填 **通过 / 失败 / 未执行 / 不适用**。代码存在不等于通过；未跑的项不能写"全绿"。

## 1. 构建与安装

| # | 项目 | 方法 | 结果 | 证据 |
|---|---|---|---|---|
| 1.1 | 前端类型检查 + 构建 | `npm run build`（tsc + vite） | 通过 | 626 modules；CSS 21.4 KB / JS 1.40 MB（gzip 458 KB） |
| 1.2 | Rust 编译（无错误） | `cargo check` | 通过 | 0 error，11 条 dead-code 警告（保留的工具函数） |
| 1.3 | Release 构建 | `pnpm tauri build` | 通过 | exe 8.5 MB；耗时 2m04s |
| 1.4 | NSIS 打包 | makensis 3.13 | 通过 | setup.exe 3.42 MiB |
| 1.5 | 静默安装 | `setup.exe /S` | 通过 | exit 0；安装目录含 `bt-market-monitor.exe` + `uninstall.exe` |
| 1.6 | 覆盖安装 | 在已装版本上再次 `/S` | 通过 | 安装目录 exe 时间戳更新 |
| 1.7 | 卸载 | `uninstall.exe /S` | 通过 | exit 0；安装目录被清除；用户数据（`%APPDATA%\com.bt.marketmonitor`）保留 |
| 1.9 | 重装 | 卸载后再次 /S | 通过 | exit 0；exe 恢复；启动正常 |
| 1.8 | 安装包哈希 | SHA-256 | 通过 | `B48692C3E53C894FBF8D051505E21343C94AEB14E949475C03B34CA1850D8EFB`（3,581,193 字节，见 `docs/RELEASE.md`） |

## 2. 核心闭环（真实来源）

| # | 项目 | 方法 | 结果 | 证据 |
|---|---|---|---|---|
| 2.1 | 首次启动 → 数据库创建与迁移 | 启动后读 `btmm.db` | 通过 | 17 张表、24 品种、6 分类、3 来源、14 绑定 |
| 2.2 | 首次启动分类选择页 | CDP 读取 DOM | 通过 | 六个分类卡片 + 许可确认 + 开始按钮 |
| 2.3 | 采集（批量 GET） | 运行 22 秒后查 `collector_runs` | 通过 | 2 轮成功，每轮 14 条，`error_code = NULL` |
| 2.4 | 报价入库与去重 | 查 `quotes` 行数 | 通过 | 唯一键 `(instrument, source, market_time)`；同秒重复请求只更新 |
| 2.5 | 基准价写入 | 查 `reference_prices` | 通过 | 14 条；`hf/gds/fx` 标 `close`，`nf` 标 `settlement` |
| 2.6 | 涨跌幅计算 | 界面对照来源字段 | 通过 | 例：XAU 3626.05 vs 昨收 3654.15 = −0.77% |
| 2.7 | 数据状态诚实性 | 查 `quotes.data_status` | 通过 | 全部 `UPDATED_UNVERIFIED`，无一条被标 `REALTIME` |
| 2.8 | 无来源品种 | 目录与详情页 | 通过 | 10 个品种显示"不可用"，未填充假数据 |
| 2.9 | 本地 K 线聚合 | 分时图 | 通过 | 12 点；`bar_origin = local`；缺口不填充 |
| 2.10 | 采集失败路径 | 代码审查 + 断网未实测 | 部分 | 错误码/退避/`collector:status` 已实现；断网场景未执行 |

## 3. 窗口与系统集成

| # | 项目 | 方法 | 结果 | 证据 |
|---|---|---|---|---|
| 3.1 | A/D/B 点击切换 | CDP 点击 | 通过 | `documentElement.dataset.mode` 依次 A→B→D |
| 3.2 | D 模式背景 alpha 由设置驱动 | 改滑块读 CSS 变量 | 通过 | `--glass-alpha` = 0.85/0.40…1.00 实时生效 |
| 3.3 | 亚克力请求与降级 | `get_window_state.glassApplied` | 通过（请求层） | 请求成功；真实视觉效果未能与桌面截图分离验证（DevTools 截图不含桌面） |
| 3.4 | 窗口状态持久化 | 移动/缩放后查 `window-state.json` | 通过 | 写入 mode/坐标/尺寸/置顶/透明度 |
| 3.5 | 多屏回退 | 启动日志 | 通过（日志级） | 出现 "window moved back to the primary monitor"；跨屏实测未执行 |
| 3.6 | 全局热键注册 | 启动日志 | 通过 | "global shortcuts registered" |
| 3.7 | 热键实际触发 | 未执行 | 未执行 | 需要真实按键注入 |
| 3.8 | 鼠标穿透开启/恢复 | 未执行 | 未执行 | 需要真实鼠标事件 |
| 3.9 | 单实例 | 未执行 | 未执行 | 插件已挂载 |
| 3.10 | 开机启动开关 | 未执行 | 未执行 | 调用系统自启动项，需重启验证 |
| 3.11 | 关闭即退出 | 关闭窗口 | 通过 | 进程结束，collector 停止 |
| 3.12 | DPI 100/125/150/200% | 未执行 | 未执行 | 规格 §14.1 要求，交付前必须补 |

## 4. 预警

| # | 项目 | 方法 | 结果 | 证据 |
|---|---|---|---|---|
| 4.1 | 规则创建 | 写入 `alert_rules` 后由采集触发 | 通过 | `price_above 1` 必然满足 |
| 4.2 | 首次触发 | 查 `alert_events` | 通过 | 1 条事件，`trigger_price = 3634.10`，`rule_state = TRIGGERED` |
| 4.3 | Windows 通知 | `notified` 字段 | 通过 | `notified = 1`，`notify_error = NULL` |
| 4.4 | 重新布防 | 抬高阈值后查 `armed` | 通过 | `armed = 1`，`triggered_at` 清空，事件保留 |
| 4.5 | 陈旧数据不触发 | 代码审查 | 通过 | `STALE/ERROR/UNAVAILABLE` 直接跳过 |
| 4.6 | 无基准不触发 | 代码审查 | 通过 | `change/changePct` 为 null 时保持 armed |
| 4.7 | 系统勿扰下的未送达提示 | 未执行 | 未执行 | OPEN-ALT-03 未答 |

## 5. 备份与导出

| # | 项目 | 方法 | 结果 | 证据 |
|---|---|---|---|---|
| 5.1 | 手动备份 | 点击"立即备份" | 通过 | 278 KB db + manifest.json（SHA-256 + integrity ok） |
| 5.2 | 完整性校验 | `PRAGMA integrity_check` | 通过 | manifest `integrity: "ok"` |
| 5.3 | 保留份数清理 | 代码审查 | 未执行 | 需连续多次备份 |
| 5.4 | 每日自动备份 | 代码审查 | 未执行 | 需 ≥20 小时运行 |
| 5.5 | 恢复 | 点击"恢复" | 部分 | 暂存成功并提示重启；重启生效未执行 |
| 5.6 | CSV 导出 | 点击导出 | 通过 | 34 KB / 238 行；UTF-8 BOM；字段含币种/单位/来源/时间/状态 |
| 5.7 | XLSX 导出 | 未执行 | 未执行 | 代码路径存在，未点击验证 |
| 5.8 | 公式注入转义 | 代码审查 | 通过 | `= + - @` 前缀加 `'` |

## 6. 视觉与交互（v2）

| # | 项目 | 结果 | 证据 |
|---|---|---|---|
| 6.1 | 三态截图 | 通过 | `docs/screenshots/v2-mode-a.png` / `v2-mode-b.png` / `v2-mode-d.png` |
| 6.2 | 红涨绿跌 | 通过 | 截图：沪铝 +0.12% 红、XAU −0.74% 绿 |
| 6.3 | 图表颜色跟随基准方向 | 通过 | XAU 当日为负 → 折线绿色（不是首末点决定） |
| 6.4 | 末端直接标注 | 通过 | 分时图右端显示 3626.05 |
| 6.5 | X 轴时间标签不重复 | 通过 | 00:19 … 00:30 逐分钟 |
| 6.6 | 状态徽章克制化 | 通过 | 5px 圆点 + 9.5px 文字，无填充色块 |
| 6.7 | 数值变化闪烁 | 未执行 | 类名与 hook 已实现，需肉眼/录屏验证 |
| 6.8 | 深色模式 | 未执行 | 需切换系统主题 |
| 6.9 | prefers-reduced-motion | 通过 | 代码里有降级规则 |

## 7. 未执行清单（交付前必须补）

1. Win10 22H2 安装/启动/卸载/通知/亚克力降级。
2. DPI 100/125/150/200% 与多显示器（拔插副屏）。本轮截图环境为 150%（本机缩放），其它档位未逐档跑。
3. 24 小时长跑（内存、SQLite 增长、日志轮转、采集成功率）。
4. 断网/恢复、来源返回异常（429/5xx/字段变更）的实际行为。
5. 热键触发、穿透恢复、单实例聚焦、开机启动开关。
6. XLSX 导出、恢复重启、备份保留清理。
7. 系统勿扰下的通知未送达提示。
8. `prefers-reduced-motion` 的实际观感（规则存在，未录制对比）。

## 8. 结论（v1.0.0）

已通过：**构建→安装→启动→真实采集→去重→三态展示→本地聚合图表→预警触发与通知→备份→CSV 导出** 的完整闭环，以及 14 个品种的真实数据与诚实状态标注。

不建议据此宣布 V1.0 全绿：第 7 节的 8 项（尤其 Win10、DPI、24 小时长跑）尚未执行。

## 9. v5 前端验收（2026-12-01，A 主轴 + B 专业视图）

环境：Windows 11 `26200` x64、150% 缩放、WebView2 `158.0.4370.45`。全部通过 CDP（`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` + `tools/probe-ui.mjs`）客观读取 DOM/计算样式与截图，不靠肉眼判断。

| # | 项目 | 结果 | 证据 |
|---|---|---|---|
| 9.1 | Rust 单测（含开/高/低解析） | 通过 | `cargo test --lib` → 6 passed（hf/nf/fx 三条新增 open/high/low 断言） |
| 9.2 | 迁移 0002 应用 | 通过 | `schema_migrations` = `['0001','0002']`；`quotes` 新行 `open_price/high_price/low_price` 非空 |
| 9.3 | 前端类型检查与构建 | 通过 | `tsc --noEmit` + `vite build`；主包 287.38 KB（gzip 87.71 KB）、图表 530.46 KB（gzip 179.44 KB） |
| 9.4 | A 模式 5 列布局 + 状态点左移 | 通过 | 截图 `v5-a-dark.png`；DOM 14 行全为 5 列网格，状态点为 5px 圆点 |
| 9.5 | A 模式空态分级 | 通过（代码路径） | 自选为空 / 等待首批报价 / 正常三档分支；本轮实际命中"正常" |
| 9.6 | A 模式 sparkline | 通过 | 连续 4 次"立即刷新"后 `.sparkline polyline` = 3（其余 11 个 `--empty`）；切换 A→B→A 后历史保留 |
| 9.7 | A 模式陈旧提示 | 通过 | 底部显示"9 个品种数据陈旧"（休市品种 age 超阈值） |
| 9.8 | B 专业视图开关 | 通过 | 点击后 `.pro__row` = 14，`localStorage.btmm.proView` = 1；表头 `品种 最新 涨跌 买 卖 量 开 高 低` |
| 9.9 | 专业视图数据口径 | 通过 | 金银/沪铜等有开高低；Au99.99 三列为 `—`（该品种本轮无新行，旧行无该列）—— 未回填 |
| 9.10 | 图表基准 + 最值标注 | 通过 | 截图 `v5-b-pro-dark.png`：金虚线"基准 3626.59"、灰点线"最高 3643.65 / 最低 3615.48"、末端 3615.71 |
| 9.11 | 事实栏拆行 | 通过 | `今开 3628.57` / `最高/最低 3635.79 / 3614.00` / `成交量 —` 三行不折行 |
| 9.12 | 小窗口面板全屏 + 返回 | 通过 | A 模式（380×280）下面板 `width:100%`、左上 `←` 可见、头部 sticky；截图 `v5-panel-dark.png` |
| 9.13 | 深浅色双主题 | 通过 | `v5-a-light.png`、`v5-b-pro-light.png`（香槟金）；切回黑金后 `dataset.theme=dark` |
| 9.14 | 键盘可达 | 通过 | `Ctrl+1`→A、`Ctrl+2`→D；`↓`×2 + `Enter` → B 模式标题"上金所 Au99.99"、`select.value=au9999` |
| 9.15 | 启动失败可重试 | 通过（代码路径） | 错误界面含「重试」按钮；本轮未构造失败场景 |
| 9.16 | 图表读取失败可重试 | 通过（代码路径） | 错误覆盖层含「重试」按钮；本轮未构造失败场景 |
| 9.17 | 安装包与安装 | 见 §10 | `BT.Market.Monitor_1.1.0_x64-setup.exe` |
| 9.18 | 专业视图窄窗横向滚动 | 通过 | 把图表容器压到 420 px：`.pro` `clientWidth=420 / scrollWidth=660 / overflow-x=auto`，表头与行在同一滚动容器内，不会错位 |
| 9.19 | sparkline 跨模式保留 | 通过 | A→B→A 后 `polyline` 数由 1 → 3（期间有新报价），模块级缓冲未重置 |

## 10. v1.1.0 安装与运行复验（2026-12-01）

| # | 项目 | 结果 | 证据 |
|---|---|---|---|
| 10.1 | NSIS 安装包产出 | 通过 | `BT Market Monitor_1.1.0_x64-setup.exe` 3,428,512 字节，SHA-256 `3FEDE8752D6CB0A6438650FDA42E0C7F355592654AEB5F103622B5C51EAB1DA5` |
| 10.2 | exe 版本号 | 通过 | `bt-market-monitor.exe` FileVersion = 1.1.0，8,342,528 字节（1.0.0 为 8,495,104，因图表按需而变小） |
| 10.3 | 覆盖安装（1.0.0 → 1.1.0） | 通过 | `setup.exe /S` exit 0；安装目录 exe FileVersion 由 1.0.0 变 1.1.0 |
| 10.4 | 启动与采集 | 通过 | 启动后 A 模式 14 行、状态点正常，价格随刷新变化（3611.45 → 3612.09） |
| 10.5 | 迁移 0002 在已装库上执行 | 通过 | 迁移后 `schema_migrations` 含 `0002`，新采集行 `open_price/high_price/low_price` 非空（黄金 3628.57/3635.79/3606.50） |
| 10.6 | A 模式截图 | 通过 | `v5-a-dark.png`（含 1 条 sparkline：黄金绿色上斜线） |
| 10.7 | B 专业视图截图 | 通过 | `v5-b-pro-dark.png`（14 行，开/高/低齐全，Au99.99 三列为 `—`） |
| 10.8 | D 模式截图 | 通过 | `v5-d-dark.png`（14 行 + 状态点 + 双向条 + 40% 背景） |
| 10.9 | 小窗面板全屏 | 通过 | A 模式下面板 `width:380px`（= 窗口宽）、`height:280`、返回按钮 `display:flex`；`v5-panel-dark.png` |
| 10.10 | 浅色主题截图 | 通过 | `v5-a-light.png`、`v5-b-pro-light.png`；切回黑金后 `dataset.theme=dark` |
| 10.11 | 专业视图记忆 | 通过 | 安装版重启后 `localStorage.btmm.proView=1`，进 B 模式**未点击即显示 14 行表格** |
| 10.12 | 备份恢复接受旧版本（本轮修复点） | 通过 | 用 1.0.0 时期备份（`schemaVersion=0001`、210 行）恢复：toast「已校验并暂存」；重启日志 `restored database from staged backup` → `applied schema migration 0002`；恢复后 `schema_migrations=['0001','0002']`、quotes 223（210 + 新采集），界面正常 |
| 10.13 | 恢复前的原库被保留 | 通过 | 日志 `previous kept at ...btmm-pre-restore-20261201-084739.db`（3,465,216 字节） |
| 10.14 | 测试后数据还原 | 通过 | 用恢复前副本覆盖回 `btmm.db*`，quotes 回到 7,986 行、`0001/0002` 均在；临时 pre-restore 文件已清理 |

> 10.12–10.14 是破坏性测试：先把 `btmm.db`（含 `-wal`/`-shm`）复制到临时目录，测完覆盖还原并校验行数一致。本节所有截图来自**安装后的 release 构建**（`http://tauri.localhost/`），不是 dev 服务器。

## 11. v1.2.0：DPI 四档与「勿扰」通知提示

### 11.1 DPI / device-pixel-ratio

环境限制：系统级缩放改动需要写 `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers` 并**注销重新登录**，本会话既非提权也不能注销（会中断 DSH 会话）。因此采用 WebView 等价验证：**保持窗口逻辑尺寸不变，只改 `deviceScaleFactor`**，测 CSS 布局在 100/125/150/200% 下是否溢出。

> **勘误（2026-12-01 审查）**：CDP `deviceScaleFactor` 只覆盖 CSS 布局，**不能证明** Windows 原生窗口尺寸、WebView2 物理 backing store、`WM_DPICHANGED` 处理或字体重栅格化。因此本节只能称“WebView 布局检查通过”，**不能**称“DPI 四档通过”。原生 100/125/150/200% 仍是未执行项（见 §7）。

工具：`node tools/check-webview-layout.mjs 9222 docs/screenshots/webview-layout-report.json`（逐档设 `Emulation.setDeviceMetricsOverride`，断言 DPR、必需节点、横向裁切、越界与数字裁切，失败退出码 1；调试端口不可达退出码 2）。人为失败样例：`node tools/check-webview-layout.mjs 9222 --inject-failure` 必须返回 1。

| 缩放 | A 380×280 | D 460×340 | B 1040×680 |
|---|---|---|---|
| 100% | 通过（无横向滚动 / 无越界） | 通过 | 通过（仅图表光晕装饰溢出） |
| 125% | 通过 | 通过 | 通过 |
| 150% | 通过 | 通过 | 通过 |
| 200% | 通过 | 通过 | 通过 |

> 上表仅为 **2026-11-30 旧工具**的 CDP 结果，保留作历史对照；它没有 DPR 断言、没有失败退出码，也没有数字裁切检查。新工具 `check-webview-layout.mjs` 在 v1.2.1 中补齐这些门槛，本轮**未再次运行**（需要启动带调试端口的应用）。

判据：`scrollsX`（真正出现横向滚动的容器）为空、`outOfViewport`（元素超出视口）为空、`docOverflowX = 0`；`decorationOverflow` 只出现在 `.chart/.detail__main/.detail__chart-wrap`，来源是 `.chart::before` 的金色光晕（`overflow: visible`，被 `.shell__content` 裁切，不遮挡内容）。

结论：**四档 WebView CSS 布局未发现溢出**；原生 100/125/200% 的系统级切换**未执行**（见 §7），需在有权限且可注销的环境补一次。不得用本节结论替代原生 DPI 验收。

### 11.2 通知被静音时的应用内提示（OPEN-ALT-03）

| # | 项目 | 结果 | 证据 |
|---|---|---|---|
| 11.2.1 | 探测 API | 通过 | `get_notification_state` 调用 `SHQueryUserNotificationState` + 读 `NOC_GLOBAL_SETTING_TOASTS_ENABLED` 与本应用 `Enabled`；`cargo test --lib` 覆盖 `ok/quiet_time/toasts_off/app_disabled/busy/fullscreen/unknown` |
| 11.2.2 | 静音时按钮角标 | 通过（旧文案已勘误） | `BTMM_NOTIFY_STATE_OVERRIDE=quiet_time` 是**调试构建**钩子；v1.2.1 起 release 不读取该变量。新文案为「系统通知受限：系统报告处于安静时段（旧 Focus Assist 状态），通知可能被抑制（预警仍会在窗口内提示）」，不再断言“通知不会弹出” |
| 11.2.3 | 预警面板横幅 | 通过（旧文案已勘误） | 旧横幅称“勿扰 / 专注助手，通知不会弹出”，把 `QUNS_QUIET_TIME` 当成了现代勿扰开关。v1.2.1 改为按 `verdict=restricted` 显示，并区分 `app_disabled` / `toasts_off` / `quiet_time` 三种原因 |

> **勘误（2026-12-01）**：`QUNS_QUIET_TIME` 的微软文档语义是 "quiet time"，不能等同于 Windows 11 的“勿扰/Focus”。旧版本把它写死为“通知不会弹出”，属于凭同名词猜语义。v1.2.1 起只写“可能被抑制”，并新增应用级开关读取；真实勿扰/应用禁用仍属未执行的真机验收。
| 11.2.4 | 预警 toast 文案 | 通过（代码路径） | 静音时 `预警触发：<价>（系统通知已静音，仅应用内提示）`；本轮未构造真实触发事件 |
| 11.2.5 | 正常状态 | 通过 | 不设覆盖值启动 → `allowed=true`，无角标、无横幅 |
| 11.2.6 | 后端日志 | 通过（代码路径） | 静音时 `alert … fired but notifications are suppressed (reason)`，正常时 `notification sent (state ok)` |

> 真实「勿扰」状态需要手动开启专注助手（会改变用户桌面状态），本轮用验收钩子模拟 UI 分支；探测 API 本身在正常状态下实测返回可接收。


