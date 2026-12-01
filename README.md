# BT Market Monitor V1.1

常驻 Windows 桌面的多品种行情监控器。三种窗口形态（A 收缩 / D 悬浮亚克力 / B 详情），**黑金 + 液体玻璃**外观（主题可切黑金/浅色/跟随系统），本机 SQLite 保存历史，价格预警走 Windows 系统通知，支持备份与 CSV/XLSX 导出。

**技术栈（锁定）**：Tauri 2 · React 19 · TypeScript · Vite · Rust · Tokio · Reqwest · SQLite（rusqlite bundled）· Apache ECharts · Serde。

---

## 1. 先说清楚数据边界

- 接口预算 **0 元**，只使用公开免费接口。
- 当前唯一在用来源是新浪财经 `hq.sinajs.cn`，其**许可条款未能取得可核验文本**。因此应用把它标记为 `license_status=unverified`、`validation_state=DEGRADED`，并在首次启动要求用户显式确认"仅作个人参考用途"；设置页可一键关闭采集。
- 界面不会把 `UPDATED_UNVERIFIED` 显示成"实时"；没有基准价时显示"暂无基准"，不编造涨跌幅。
- 期货口径（沪铜/沪铝/沪锌、WTI、Brent、PVC/PP/LLDPE）在品种名里明确标注，不与现货混绘。
- 没有合规免费源的品种（铜铝锌现货与全国均价、ABS/PS/PET/PC）保留在目录中显示 `UNAVAILABLE`。

详见 [docs/DATA_SOURCES.md](docs/DATA_SOURCES.md)。

## 2. 开发环境

| 项 | 版本（构建验证环境） |
|---|---|
| 系统 | Windows 11 26200 x64（Win10 22H2 为规格基线，尚未回归） |
| Node | 24.21.0 |
| 包管理 | pnpm 9.12.0（经 corepack） |
| Rust | 1.99.1（MSVC 工具链） |
| MSVC | Visual Studio Build Tools 2026 |
| WebView2 | 158.0.4370.45 |

## 3. 构建

```powershell
# 1) 前端依赖（锁文件）
corepack pnpm install --frozen-lockfile

# 2) 前端类型检查 + 产物
npm run build

# 3) 安装包（会自动执行第 2 步）
corepack pnpm tauri build
```

产物：

```
src-tauri/target/release/bt-market-monitor.exe
src-tauri/target/release/bundle/nsis/BT.Market.Monitor_1.1.0_x64-setup.exe
```

> `tauri build` 的 `beforeBuildCommand` 用 `npm run build`，因为 pnpm 在本机只经 corepack 暴露。依赖树仍由 `pnpm-lock.yaml` 固定。

Rust 侧若 `cargo` 不在 PATH，请在**当前 shell**里补：

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
```

若链接失败（找不到 `link.exe`），先用 MSVC 环境启动一次：

```powershell
cmd /c "call ""C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\Tools\VsDevCmd.bat"" -arch=x64 -host_x64 && corepack pnpm tauri build"
```

## 4. 运行与数据位置

```powershell
corepack pnpm tauri dev     # 开发
corepack pnpm tauri build   # 发布
```

> Rust 链接需要 MSVC 环境。仓库里的 `tools\*.cmd` 已封装好：`tools\cargo.cmd test --lib`（单测）、`tools\dev.cmd`（开发）、`tools\build.cmd`（发布）。脚本内的 VS 路径是 `VS Build Tools 2026` 默认安装位置，换机器时按需改一行。

| 文件 | 位置 |
|---|---|
| 数据库 | `%APPDATA%\com.bt.marketmonitor\btmm.db`（WAL） |
| 窗口状态 | `%APPDATA%\com.bt.marketmonitor\window-state.json` |
| 备份 | `%APPDATA%\com.bt.marketmonitor\backups\` |
| 导出 | `%APPDATA%\com.bt.marketmonitor\exports\` |
| 日志 | `%LOCALAPPDATA%\com.bt.marketmonitor\logs\btmm.log.<日期>` |

## 5. 功能一览

- 三态窗口：点击标题栏 A/D/B 切换；D 模式背景不透明度 40%–100%（默认 85%）且真正驱动渲染；原生亚克力失败时显示"半透明降级"。
- **A 收缩**：5 列布局（状态点 · 名称·代码 · 本次运行内迷你走势 · 最新价 · 涨跌）；自选为空 / 等待首批报价 / 正常三档空态；陈旧行变淡并在底栏计数。
- **B 详情「专业视图」**（可选，默认关闭）：图表下方多列 `最新 / 涨跌 / 买 / 卖 / 量 / 开 / 高 / 低`，开/高/低取来源快照当日值，缺失显示 `—`。
- 全局快捷键：`Ctrl+Shift+G` 显示/隐藏、`Ctrl+Shift+P` 鼠标穿透（重启后穿透默认关闭）。
- 键盘：`Ctrl+1/2/3` 切模式、`↑↓` 选品种、`Enter` 进详情、`Esc` 关面板（输入框内不抢键）。
- 采集：按来源批量请求，最小 5 秒、默认 10 秒，失败指数退避；分类/品种开关即时生效。
- 历史：SQLite 逐条保存（按 instrument+source+market_time 去重）；分时/1m/5m/15m/1h/日/周/月由本地聚合，缺口不填充。
- 图表：金色虚线基准（昨收/昨结算）+ 灰点线最高/最低 + 末端直标；ECharts 按需加载（仅 B 模式）。
- 预警：六类规则（价格高于/低于、涨跌额、涨跌幅），首次满足通知一次，回到正常侧重新布防。
- 备份：每日自动 + 手动，SQLite 在线备份 + `integrity_check` + SHA-256 manifest，保留最近 7 份；恢复在下次启动生效（不覆盖运行中的库）。
- 导出：CSV（公式注入转义）与 XLSX（每品种一个工作表）。
- 单实例：重复启动聚焦已有窗口。
- 开机启动：设置页开关，调用系统自启动项。

## 6. 文档

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — 模块地图、数据流、偏差清单
- [docs/API_CONTRACTS.md](docs/API_CONTRACTS.md) — 34 个 command / 6 个 event
- [docs/DATA_SOURCES.md](docs/DATA_SOURCES.md) — 实测来源、字段表、许可状态
- [docs/TEST_PLAN.md](docs/TEST_PLAN.md) — 验收矩阵与执行结果
- [docs/DECISIONS-ENGINEERING.md](docs/DECISIONS-ENGINEERING.md) — 未获产品批复的工程默认值（可被推翻）
- [docs/reference/](docs/reference/) — 原始规格与 SQL 草案（未改动）
- [docs/OPEN_QUESTIONS.md](docs/OPEN_QUESTIONS.md) — 36 项原始 OPEN 及状态
- [docs/PLAN.md](docs/PLAN.md) — 里程碑与后续计划
- [docs/RELEASE.md](docs/RELEASE.md) — 安装包、哈希、脱敏说明
- [CHANGELOG.md](CHANGELOG.md)

## 7. 明确未完成

代码签名、自动更新、原生 K 线来源、交易日历/`MARKET_CLOSED`、Win10 回归、24 小时长跑。见 `docs/ARCHITECTURE.md` 第 10–11 节。


