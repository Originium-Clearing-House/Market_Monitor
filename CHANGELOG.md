# CHANGELOG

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

