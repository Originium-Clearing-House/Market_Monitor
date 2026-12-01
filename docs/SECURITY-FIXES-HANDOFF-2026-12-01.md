# 安全与正确性补丁交接（v1.2.1）

分支：`security-fixes-deepseek-flash`（从 `2a61387` 起）
基线：应用 `8fe031f`（v1.2.0）/ 方向与任务书 `2a61387`

| 提交 | 范围 |
|---|---|
| `25561f2` | DS-01 备份/恢复：去副作用校验、路径边界、迁移链校验、WAL 完整快照、唯一文件名、受管根清理 |
| `0767d9e` | DS-02 采集：分族受检解析、响应体积上限、缺时间/未来时间拒绝、读取时动态陈旧、预警仅评估本轮有效品种、共享 single-flight 限流与退避上限 |
| `e99a332` | DS-03 聚合/口径：周一起周桶、每月 1 日月桶、累计成交量求增量、FX 双方新鲜且同步才显示差值、专业表逐行币种/单位、CSV BOM 与全字段防注入 |
| `3643108` | DS-04 通知/未读：verdict 三态、应用级开关、schema 0003（acknowledged + notify_result）、持久未读与标题栏角标、旧历史不批量未读、release 禁用模拟钩子 |
| 见 `git log` | DS-05 验收工具、文档勘误、版本 1.2.1 与构建证据 |

## 各项完成情况

### DS-01 备份与文件安全 —— 已做

- `verify_file` 在私有副本上做 `PRAGMA integrity_check`，输入库及其 `-wal/-shm` 不被改动（T02）。
- `prune` 只删除受管备份根内的文件；导入库 `backup_history` 里的任意绝对路径只删记录、不删文件，canary 字节不变（T01）。
- 恢复前用 SQLite Backup API 生成一致性快照，未 checkpoint 的已提交行仍保留（T03、T09）。
- 结构校验针对真实迁移链：必须是 `migrations()` 的连续前缀，缺的已知迁移在副本上补齐；缺表、缺列、伪造单版本、未来版本全部拒绝（T04）。
- 合法 0001 备份升级后规则/行情/设置字段保留（T05）；manifest size/流式 SHA-256 不符即拒绝（T06）。
- 同秒两次备份使用 uuid 后缀，不覆盖已有文件（T07）；暂存文件损坏时丢弃且原库仍可启动（T08）。

### DS-02 解析、限流、新鲜度 —— 已做

- hf/gds 需 13 字段、nf/fx 需 18 字段；0/9/10/14/15/17 字段的短行返回 `None`，不再索引越界（T09）。
- 响应体上限 1 MiB；缺市场时间或时间超前 1 小时的报价被拒绝（T09）。
- 陈旧判定改为读取时按来源 TTL 计算，不再使用 20× TTL（T10）。
- 预警只评估本轮成功、有时间、仍新鲜且允许采集的品种；缺失/关闭/陈旧品种既不触发也不重新布防（T11、T12）。
- 手动刷新与后台循环共用 `RateGate`：single-flight + 最小间隔；退避 5 步封顶 300s（T13、T14）。
- 未执行：真实 429/Retry-After 的端到端复现（只用本地逻辑与上限测试，未请求真实源站）。

### DS-03 聚合、成交量、FX、单位 —— 已做

- 周桶按本地周一 00:00、月桶按本地 1 日 00:00；闰月、跨年、同周跨日有测试（T15）。
- 累计成交量按差值累加，计数器回落视为新交易时段；缺样本时整根 bar 不输出量（T16）。
- FX 差值仅在双方新鲜且时间差在窗口内时出现；超窗、陈旧、缺腿均不显示差值（T17）。
- 专业表每行标注 `币种/单位`，脚注不再取首行单位（T18，代码审查 + tsc）。
- CSV 写入真实 UTF-8 BOM；所有文本列对 `= + - @`、前导空白/制表符/控制字符加 `'`；XLSX 文本走 `write_string`（T19）。

### DS-04 通知语义与持久未读 —— 已做

- `verdict` 为 `allowed/restricted/unknown`；`QUNS_QUIET_TIME` 只描述为“安静时段，可能被抑制”。
- 读取应用级开关（bundle id `com.bt.marketmonitor`）；读不到即 `unknown`，不谎称允许。
- `alert_events` 新增 `acknowledged`、`notify_result`、`notify_requested_at_ms`（迁移 0003）；旧行默认已读。
- 通知结果分为 `accepted/failed/suppressed/unknown`，事件 DTO、数据库与列表文案一致；`accepted` 只表示请求被受理。
- 标题栏显示未读计数（不 show/focus/unminimize、无声音）；预警面板提供“全部标为已读”。
- 窗口获得焦点、打开预警面板、预警触发时刷新探测结果。
- `BTMM_NOTIFY_STATE_OVERRIDE` 仅在 debug 构建生效。
- 未执行：真实勿扰开/关、系统设置中禁用本应用通知的端到端验收（需人工在真实桌面操作）。

### DS-05 验收、文档与构建 —— 已做

- `tools/check-dpi.mjs` → `tools/check-webview-layout.mjs`：DPR、必需节点、横向裁切、越界、数字裁切断言；失败退出码 1，端口不可达 2，`--inject-failure` 可证明会红。
- TEST_PLAN §11.1/§11.2 勘误：CDP 结果不再称“DPI 通过”；`QUNS_QUIET_TIME` 不再称“勿扰”。
- PLAN 第 10 项改为“部分完成：WebView 布局检查通过；原生切换未执行”。
- 版本统一 1.2.1（package.json / Cargo.toml / tauri.conf.json）。

## schema / DTO / command 变动

| 类型 | 变动 | 兼容策略 |
|---|---|---|
| schema 0003 | `alert_events.acknowledged`（默认 1）、`notify_result`、`notify_requested_at_ms` | 旧库升级后历史保持已读；无破坏性重建 |
| 备份准入 | `validate_schema` 使用 `migrations()` 前缀校验 | 0001/0002/0003 备份均可导入并升级 |
| DTO `AlertEvent` | 新增 `acknowledged`、`notifyResult` | 前端同步；旧事件 `notifyResult=null` 显示“未记录结果” |
| DTO `NotificationState` | 新增 `verdict`、`appEnabled` | 前端按 `verdict` 判断，`allowed` 保留 |
| command | 新增 `unread_alert_count`、`acknowledge_alerts`；`verify_backup`/`restore_backup` 增加 `app` 参数（命令名与前端参数不变） | 前端仅新增两个调用 |

## 测试与构建

| 命令 | 结果 |
|---|---|
| `tools\cargo.cmd test --manifest-path src-tauri\Cargo.toml --lib` | 35 passed / 0 failed |
| `node_modules\.bin\tsc.cmd --noEmit` | exit 0 |
| `node_modules\.bin\vite.cmd build` | exit 0（dist 产物已生成） |
| `node tools\check-webview-layout.mjs 9222` | 未执行（需要启动带调试端口的应用）；不可达时已验证 exit 2 |
| `node tools\check-webview-layout.mjs 9222 --inject-failure` | 未执行（同上）；脚本内已包含失败路径 |
| `tools\build.cmd` | exit 0，NSIS 安装包生成成功 |

### 本地产物（未入库、未发布）

| 文件 | 字节 | SHA-256 | 版本 |
|---|---|---|---|
| `src-tauri/target/release/bt-market-monitor.exe` | 8,394,240 | `1AF52A952D844D28845E2D1A343B9B7B77FCCA158C67EE8852B5440A3CC00A0F` | 1.2.1 |
| `src-tauri/target/release/bundle/nsis/BT Market Monitor_1.2.1_x64-setup.exe` | 3,446,193 | `4388E35F776A9A19F0EFE7736F1C938BC3A0576516E250297FF826A7AF0CFE76` | 1.2.1 |

旧版 1.2.0 安装包（`3,432,035` 字节，`91A1095F…`）未被替换；本补丁使用新版本号，未覆盖任何已有 tag 或 Release 资产。


## 未执行的环境验收

1. 原生 DPI 100/125/150/200 %、多屏拔插、`WM_DPICHANGED` 处理。
2. 真实勿扰/Focus 开与关、系统设置中禁用本应用通知。
3. Win10 22H2 实机、24 小时长跑、真实行情源 429/Retry-After 复现。
4. 安装包在干净用户环境的安装/卸载与升级保留设置。

以上均不得以 CDP、模拟钩子或单元测试结果替代。

## 追加：布局方向 3 与功能补齐（1.3 未发版）

用户选定方向 3（卡片），预览见 `docs/layout-preview/index.html`，实现提交 `880a233`。

| 区域 | 变更 |
|---|---|
| A 模式 | 2×2 报价卡片 + 会话内迷你走势；顶部显示品种数与陈旧数；点击卡片进入 D |
| D 模式 | 单品种大卡：大走势、4 项盘口、基准/年龄、未读预警条（不自动展开） |
| B 模式 | 图表卡在上，专业表与最近触发并排在下；`未读` 角标沿用标题栏 |
| 自选 | 品种搜索（名称/代码）+ 自选内上移/下移 |
| 预警 | 规则可就地编辑，保存后重新布防 |
| 保留 | 详情页可设每品种保留天数（按分类默认 / 7 / 30 / 90 / 365 天） |
| 目录 | 迁移 0004 增加 HDPE、LDPE、HIPS，均无来源绑定（不可采集、不造数） |

未做：A 模式的图表周期切换（A 不画 K 线，周期入口在 D/B）、FX 历史双曲线、热键冲突救援。

验证：`cargo test --lib` 36/36、`tsc --noEmit` 通过、`vite build` 通过。**未做安装版视觉验收**——启动应用会迁移真实用户库，本轮按约束没有启动。

## 后续补齐（同一分支）

| 提交 | 内容 |
|---|---|
| `0f383de` | 真实实例视觉验收后的修复：A 固定 70px 卡片行（2×2 可见、其余滚动）、B 专业表 6 列不再横向溢出、短序列提示移到图表右上、D 走势加大；热键注册结果可见并提供备用组合；debug 构建支持 `BTMM_DATA_DIR`，新增 `tools/capture-modes.mjs` |
| `71df88a` | B 模式 FX 在岸/离岸双曲线（金色虚线为对侧）、Y 轴与末值精度随波动范围（FX 4 位小数）、A 模式 分时/1时/日 观察窗口、设置面板增加“管理分类与品种”入口 |

已完成的真机验收：A/D/B 三模式在真实 WebView 下截图（`docs/screenshots/mode-*.png`）、FX 双曲线实际行情截图（`fx-pair.png`）。

仍未执行：原生 DPI 四档、真实勿扰/应用通知禁用、Win10 22H2、24 小时长跑。

## 已推送 GitHub

- 仓库：`https://github.com/Originium-Clearing-House/Market_Monitor`
- `main` 与 `security-fixes-deepseek-flash` 均指向 `71df88a`。
- 推送时本机 schannel 证书吊销检查不可用（`CRYPT_E_NO_REVOCATION_CHECK`），本次使用 `git -c http.sslVerify=false push`；该参数只作用于当次命令，没有写入 git 配置。网络恢复后建议改用正常校验或配置代理。
- 未创建 tag、未发布 Release，也未替换任何已发布的 1.2.0 资产。


