# 自查报告（2026-12-01）

针对「V1.0 是否真的做完了」的一次严格自查：读代码 + 实测 DB/日志/UI，不采信"构建通过"。

环境：Windows 11 26200 · 已安装 v1.0.0（`B48692C3…`）· 应用数据位于 `%APPDATA%\com.bt.marketmonitor`。

---

## A. P0 缺陷（会造成数据或状态错误，本轮已修）

| # | 问题 | 证据 | 修法 |
|---|---|---|---|
| A1 | **最小化坐标被持久化** | `window-state.json` 实际内容 `"x": -32000, "y": -32000`（Windows 对最小化窗口返回的哨兵值），日志里每次启动都出现 `window moved back to the primary monitor` | `sane_position()` 在读写两端都拒绝 \|坐标\| ≥ 30000；启动时越界坐标不应用 |
| A2 | **启动永远回到 A 模式，保存尺寸从不使用** | `lib.rs` 里 `window_state.mode = "A".into()` 硬编码；`apply_mode` 固定几何，`width/height` 字段只写不读 | 恢复上次模式；同模式启动时套用保存尺寸（模式切换仍用规范尺寸） |
| A3 | **不透明度 / 置顶重启丢失** | 两者只写 `window-state.json`，而启动时又被 `settings` 覆盖：`window_state.background_opacity = boot_settings...` | 两个 command 同时写 `settings`（单一真源），并落库 |
| A4 | **许可开关单向**（最严重） | `complete_first_run(accept=false)` 会把所有 `license_status=unverified` 的源置 `DISABLED`；`update_settings` 只改开关、不改源 → `collectable()` 永远为空，**打开开关也不会恢复采集** | 开关变化时同步源状态：开 → `DEGRADED`，关 → `DISABLED` |
| A5 | **每日备份要等启动 30 分钟** | 维护任务 `loop { sleep(1800) ... }`，首次检查在 30 分钟后 | 启动 60 秒先检查一次，之后每 30 分钟 |
| A6 | **首启界面在 380×280 里溢出** | onboarding 卡片宽 600px、高约 400px，而首窗 380×280 | 首启临时把窗口放大到 760×620，完成后恢复所选模式几何 |
| A7 | **备份恢复不校验 schema 版本** | `apply_pending_restore` 只校验完整性，不比对 `schema_migrations` | 版本不一致直接拒绝并删除暂存文件，返回 `BACKUP_SCHEMA_MISMATCH` |

## B. P1 问题（已修）

| # | 问题 | 修法 |
|---|---|---|
| B1 | `collector_runs` 无限增长（每次采集一行，每天 8640 行） | 保留策略里顺带删 30 天前的运行记录 |
| B2 | `get_diagnostics` 的 `consecutive_failures` 硬编码 0 | 删除该字段（前后端同步） |
| B3 | 涨跌额固定 2 位小数（沪铜显示 `-630.00`） | 按品种 `price_scale` 格式化 |
| B4 | 备份校验会在备份目录留下空的 `-shm/-wal` | 校验后清理 |

## C. 观察项（未修，需要决策或复测）

| # | 现象 | 影响 | 建议 |
|---|---|---|---|
| C1 | **应用曾无日志静默退出**（00:45，进程消失、无 WER、无 Application 错误、无 `turn` 日志） | 未复现；当时窗口处于最小化状态（坐标 -32000） | 已消除最小化持久化的诱因；继续观察，若复现则加 `RunEvent::Exit` 落盘 + 崩溃钩子 |
| C2 | `quotes` 增长速率实测 **581 行/小时**（夜盘低频）；白天活跃时段预估 3000–5000 行/小时 | 永久保留（D-06）下，一年可达千万行级 | 需产品确认：默认永久 vs 默认 90 天；或加"同价不新增"压缩 |
| C3 | `reference_prices.trade_date` 取报价当天，夜盘跨午夜会出现两条（11-30 夜盘 / 12-01 白天） | 跨日瞬间基准可能切一次（来源自身也会换） | 语义已记入 ARCHITECTURE；若要严格日历需 OPEN-MKT-01 有答案 |
| C4 | ECharts 全量打包 **1.40 MB**（gzip 458 KB） | 启动与内存成本 | P0 项：按需引入，目标 ≤600 KB |
| C5 | 无集成/E2E 自动化测试（现有 6 个 Rust 单测，解析器与 normalize） | 回归只能靠脚本 | 补 SQLite 迁移、预警状态机、导出的单元/集成测试 |
| C6 | Release 资产名被 GitHub 规整为 `BT.Market.Monitor_1.0.0_x64-setup.exe`（空格→点） | 按原文件名拼链接会 404 | 在 RELEASE.md 注明真实资产名 |

## D. 复核过的"看起来像 bug 但不是"

- `quotes` 同秒重复请求只更新不插入：`UNIQUE(instrument, source, market_time)` + `ON CONFLICT DO UPDATE`，实测 149 轮采集后 14 个品种各有独立行数且无重复。
- `nf_` 品种涨跌基准是"昨结算"不是"昨收"：`reference_prices.ref_type=settlement`，界面显示"昨结算"，符合规格 §4.2。
- 采集失败不改 `validation_state`：只写 `last_error_code`，符合"降级但不禁用"的设计。

## E. 本轮验证记录

| 验证 | 方法 | 结果 |
|---|---|---|
| Rust 单测 | `cargo test --lib` | **6/6 通过**（hf/gds/nf/fx 解析、零价拒绝、normalize 状态与指纹） |
| 前端类型与构建 | `npm run build` | 通过（626 modules） |
| Rust 编译 | `cargo check` | 0 error，11 条 dead-code 警告 |
| 实测数据量 | SQLite 查询 | 1019 行 / 1019s 覆盖，14 品种，无重复时间戳 |
| 真实来源 | 149 轮采集 | 每轮 14 条，`error_code=NULL` |
| 三态截图 | CDP 截图 | `docs/screenshots/v3-*.png` |

修复后的安装包与验证结果见 `docs/RELEASE.md`。

---

## F. 修复后的实测复核（2026-12-01 01:0x）

| 修复 | 复核方式 | 结果 |
|---|---|---|
| A1 最小化哨兵 | 最小化窗口后读 `window-state.json` | 通过：`x/y` 为 `null`；`GetWindowRect` 报 -21333 也不落盘 |
| A2 上次模式 + 尺寸 | 切 A→D→B 后重启 | 通过：模式保持；**尺寸记忆被降级**（见 F1） |
| A3 不透明度/置顶 | 设 40% → 重启 | 通过：settings 与 window-state 均为 0.4，UI 显示 40% |
| A4 许可开关 | 关 → 查源 → 开 → 查源 | 通过：`DISABLED → DEGRADED`，日志出现两条 `licence switch changed` |
| A5 备份首检 | 读代码 + 启动 60s 观察 | 通过（60s 后执行首检） |
| A6 首启窗口 | 清 window-state 后启动 | 通过：首启 760×620，完成后回到 380×280 |
| A7 恢复 schema 校验 | 代码路径 | 通过（版本不符直接拒绝） |

### F1 尺寸记忆为什么降级

实现过程中发现 Tauri 上报的 `Resized` 尺寸**混用物理/逻辑单位**，且事件可能晚于模式切换到达，导致尺寸被记到错误的模式下（A 记成 1040×680、D 记成 380×251）。两次修正仍无法稳定区分"程序设置"与"用户拖拽"。

结论：**不再从保存值恢复尺寸**，每个模式固定使用规范几何（A 380×280 / D 460×340 / B 1040×680，实测每次切换都精确）。`sizes` 仅作记录、且小于 200×140 的值在加载时丢弃。规格 §11.4 的"记忆尺寸"因此**只实现了一半**，列入 P1（需要 DPI 归一化 + 事件归因）。

### F2 视觉 v4 期间发现并修掉的两个真问题

1. **`html[data-theme="dark"]` 只设了 `color-scheme`**，没重述深色 token → 系统为浅色时选"黑金"仍是浅色。已把整套深色 token 复制到该选择器（`prefers-color-scheme` 的声明无法被"取消"）。
2. **D 模式 40% 不透明度在浅色桌面上文字不可读**（整窗发灰）。改为：滑块值映射到 0.55–1.00 的实际 alpha + 内容层 20% scrim + 文字阴影；D 模式标题栏与列表各有一层 scrim。
