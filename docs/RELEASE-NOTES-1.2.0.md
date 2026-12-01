## 1.2.0 — 通知静音时不再丢预警 + DPI 四档验收

### 新增

- **系统通知可用性探测**（新 command `get_notification_state`）：`SHQueryUserNotificationState`（勿扰 / 专注助手 / 全屏独占 / 演示模式 / 锁屏）叠加 `NOC_GLOBAL_SETTING_TOASTS_ENABLED`（通知总开关）。被静音时：
  - 标题栏预警按钮带琥珀色角标，`title` 写明原因；
  - 预警面板顶部横幅说明"为什么弹不出来 + 去哪开"；
  - 预警触发时的应用内 toast 追加"（系统通知已静音，仅应用内提示）"；
  - 后端日志记录 `alert … fired but notifications are suppressed (reason)`。
- **DPI 验收工具** `tools/check-dpi.mjs`：100/125/150/200% × A/D/B，测横向滚动、越界、字体基准，输出 `docs/screenshots/dpi-report.json`。

### 变更

- 专业视图 9 列最小宽度 660 → **636 px**：1040×680 默认窗口下不再出现横向滚动条（更窄窗口仍可滚动，表头同行）。
- 主包 288.86 KB（gzip 88.15 KB）。

### 验证

- `cargo test --lib` 7/7（新增通知状态判定用例，含"未知状态不静音"）。
- DPI 四档 × 三模式：`scrollsX` 全空、`outOfViewport` 全空；B 模式仅剩图表光晕的装饰性溢出（`overflow: visible`，不裁切）。
- 勿扰 UI：`BTMM_NOTIFY_STATE_OVERRIDE=quiet_time` 启动 → 角标 + 面板横幅 + toast 文案全部到位；正常启动 `allowed=true`、角标消失。
- 1.1.0 → 1.2.0 覆盖安装 exit 0，exe FileVersion 1.2.0。

### 安装与校验

- 安装包：`BT.Market.Monitor_1.2.0_x64-setup.exe`，**3,432,035 字节**
- SHA-256：`91A1095F1C142951C87F348834FC509A3B433CA21BFE73E2BA6ADE3202967FE5`
- 静默安装：`/S`；安装到 `%LOCALAPPDATA%\BT Market Monitor`
- 数据库：不新增迁移（仍 `0001` + `0002`），可与 1.1.0 互换

### 已知限制

- 系统级 DPI 100/125/200% 需写 `HKLM` + 注销，本次以 `deviceScaleFactor` 在"窗口逻辑尺寸不变"前提下做等价验证；真实切档待可注销环境补。
- 真实"勿扰"状态需手动开专注助手，UI 分支用验收钩子模拟；探测 API 在正常状态下实测返回可接收。
- Win10 22H2、多屏拔插、24 小时长跑仍未执行，见 `docs/TEST_PLAN.md` §7。
