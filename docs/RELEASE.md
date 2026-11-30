# RELEASE — V1.0.0

- 日期：2026-12-01
- 版本：`1.0.0`
- 目标平台：Windows 11 x64（已验证）；Windows 10 22H2 尚未回归
- 构建环境：Node 24.21.0 · Rust 1.99.1 (MSVC) · VS Build Tools 2026 · WebView2 158.0.4370.45 · NSIS 3.13

## 产物

| 文件 | 大小 | SHA-256 |
|---|---|---|
| `BT Market Monitor_1.0.0_x64-setup.exe` | 3,588,853 字节 | `7479CBE249B3A485A6A0793D7604064DFF488A1D321989CD12669AA11EFC9FCF` |
| `bt-market-monitor.exe`（安装后） | 8,499,200 字节 | — |

安装包通过 GitHub Release 附件分发（`.exe` 不进仓库）：

<https://github.com/Originium-Clearing-House/Market_Monitor/releases/tag/v1.0.0>

## 安装

1. 双击 `BT Market Monitor_1.0.0_x64-setup.exe`（静默：`/S`）。
2. 安装到 `%LOCALAPPDATA%\BT Market Monitor`（当前用户，无需管理员）。
3. 首次启动：选择要监控的分类 + 确认数据源许可提示 → 开始采集。

卸载：`%LOCALAPPDATA%\BT Market Monitor\uninstall.exe`。

## 升级

直接安装新版本覆盖即可；应用数据（`%APPDATA%\com.bt.marketmonitor`）不受影响。

## 已知限制

- 无代码签名 → SmartScreen 可能提示"未知发布者"。
- 数据源许可未核（详见 `docs/DATA_SOURCES.md`），仅作个人参考用途。
- 没有来源原生 K 线，图表全部由本机采集记录聚合（界面已标注）。
- 无交易日历，不标"休市"，用数据年龄表达陈旧。
- 恢复备份需退出并重启应用。
- 自动更新未实现。

## 数据脱敏说明

本仓库与发布包**不包含**：

- 任何 API Key、令牌、密码（本项目当前不依赖任何密钥）；
- 本机数据库、日志、备份、导出文件（`.gitignore` 排除 `*.db` / `logs/` / `backups/` / `exports/`）；
- 本机绝对路径：文档中用 `%APPDATA%`、`%LOCALAPPDATA%` 表示；截图不含路径；
- 个人身份信息：截图只有公开行情与界面本身。

包含的行情数据（`tests/fixtures/sina-live-2026-11-30.json`）是公开市场快照，用于验证字段布局。


