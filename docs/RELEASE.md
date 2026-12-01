# RELEASE — V1.2.0

- 日期：2026-12-01
- 版本：`1.2.0`
- 目标平台：Windows 11 x64（已验证）；Windows 10 22H2 尚未回归
- 构建环境：Node 24.21.0 · Rust 1.99.1 (MSVC) · VS Build Tools 2026 · WebView2 158.0.4370.45 · NSIS 3.13

## 产物

| 文件 | 大小 | SHA-256 |
|---|---|---|
| `BT Market Monitor_1.2.0_x64-setup.exe` | 3,432,035 字节 | `91A1095F1C142951C87F348834FC509A3B433CA21BFE73E2BA6ADE3202967FE5` |
| `bt-market-monitor.exe`（安装后） | — | — |

安装包通过 GitHub Release 附件分发（`.exe` 不进仓库）：

<https://github.com/Originium-Clearing-House/Market_Monitor/releases/tag/v1.2.0>

> 仓库内文件名是 `BT Market Monitor_1.2.0_x64-setup.exe`（空格）；GitHub 上传时会把空格规整为点，下载后名字为 `BT.Market.Monitor_1.2.0_x64-setup.exe`，字节内容一致。

## 安装

1. 双击 `BT Market Monitor_1.2.0_x64-setup.exe`（静默：`/S`）。
2. 安装到 `%LOCALAPPDATA%\BT Market Monitor`（当前用户，无需管理员）。
3. 首次启动：选择要监控的分类 + 确认数据源许可提示 → 开始采集。

卸载：`%LOCALAPPDATA%\BT Market Monitor\uninstall.exe`。

## 升级

直接安装新版本覆盖即可（已实测 1.1.0 → 1.2.0 静默覆盖，exit 0，exe FileVersion 变为 1.2.0）；应用数据（`%APPDATA%\com.bt.marketmonitor`）不受影响。

**数据库**：1.2.0 不新增迁移（仍为 `0001` + `0002`），可直接与 1.1.0 互换。

## 1.2.0 的新增

- **通知被静音时不再"静默丢预警"**：新增 `get_notification_state`，用 `SHQueryUserNotificationState`（勿扰 / 专注助手 / 全屏 / 演示 / 锁屏）+ 通知总开关判断当前能否弹窗；不能弹时预警按钮带角标、预警面板顶部说明原因与开启路径、触发时的应用内 toast 追加"（系统通知已静音，仅应用内提示）"。
- **DPI 验收工具** `tools/check-webview-layout.mjs`：四档缩放 × 三模式测横向滚动与越界（结果见 `docs/screenshots/dpi-report.json`）。
- 专业视图 9 列最小宽度 660 → 636 px，1040×680 默认窗口下不再出现横向滚动条。

## 已知限制

- 无代码签名 → SmartScreen 可能提示"未知发布者"。
- 数据源许可未核（详见 `docs/DATA_SOURCES.md`），仅作个人参考用途。
- 没有来源原生 K 线，图表全部由本机采集记录聚合（界面已标注）。
- 图表"最高/最低"是本机聚合区间的最值，事实栏"最高/最低"是来源当日快照值，两者可能不一致（都标了口径）。
- 专业视图/迷你走势不写数据库：走势只累积本次运行内观察到的价格。
- 无交易日历，不标"休市"，用数据年龄表达陈旧。
- **系统级 DPI 100/125/200% 未在真机切换**（需写 HKLM 并注销），改用 `deviceScaleFactor` 等价验证；Win10 与 24 小时长跑仍未回归。
- 恢复备份需退出并重启应用。
- 自动更新未实现。

## 数据脱敏说明

本仓库与发布包**不包含**：

- 任何 API Key、令牌、密码（本项目当前不依赖任何密钥）；
- 本机数据库、日志、备份、导出文件（`.gitignore` 排除 `*.db` / `logs/` / `backups/` / `exports/`）；
- 本机绝对路径：文档中用 `%APPDATA%`、`%LOCALAPPDATA%` 表示；截图不含路径；
- 个人身份信息：截图只有公开行情与界面本身。

包含的行情数据（`tests/fixtures/sina-live-2026-11-30.json`）是公开市场快照，用于验证字段布局。
