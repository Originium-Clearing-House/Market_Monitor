# 自动更新

BT Market Monitor 使用 Tauri updater：应用检查 GitHub Releases 上的 `latest.json`，
下载更新包并用**内置公钥**校验签名，校验失败不会安装。

## 用户看到什么

- 启动 30 秒后静默检查一次，不弹窗；有更新时设置面板「版本更新」显示「下载并安装 x.y.z」。
- 设置 → 版本更新 →「检查更新」可手动检查；下载完成后自动重启。
- 没有更新时显示「已是最新版本」；网络失败只显示原因，不影响行情功能。

## 密钥

| 文件 | 位置 | 是否入库 |
|---|---|---|
| 私钥 | `%USERPROFILE%\.tauri\btmm-updater.key` | **绝对不入库** |
| 公钥 | `%USERPROFILE%\.tauri\btmm-updater.key.pub` | 已写入 `tauri.conf.json` 的 `plugins.updater.pubkey` |

当前密钥**没有密码**（生成时使用空密码），所以构建只需指定私钥路径。请立刻把私钥备份到
安全位置（密码管理器 / 离线介质）。**私钥丢失后无法再发布可被现有用户接受的更新。**

如果以后想给私钥加密码：

```powershell
# 用新密码重新生成（旧密钥将失效，需要所有用户手动重装一次）
corepack pnpm tauri signer generate -w "$env:USERPROFILE\.tauri\btmm-updater.key" -p "你的密码"
# 然后把新的 .pub 内容更新到 tauri.conf.json
```

构建时设置：

```powershell
$env:TAURI_SIGNING_PRIVATE_KEY = "$env:USERPROFILE\.tauri\btmm-updater.key"
$env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
```

## 构建

`tauri.conf.json` 已设置 `bundle.createUpdaterArtifacts: true`，构建会额外产出
`.nsis.zip` 与 `.sig`。产物位于：

```
src-tauri/target/release/bundle/nsis/
  BT Market Monitor_1.3.0_x64-setup.exe
  BT Market Monitor_1.3.0_x64-setup.nsis.zip
  BT Market Monitor_1.3.0_x64-setup.nsis.zip.sig
  latest.json
```

> `tauri build` 只产出安装器与 `.sig`，不会生成 `latest.json`。用脚本生成，避免手写 URL 出错：

```powershell
node tools\make-latest-json.mjs --version 1.3.0 --tag v1.3.0 --notes "本次更新说明"
```

脚本会读取同目录的 `.sig` 并写入 `latest.json`，`url` 指向
`https://github.com/<repo>/releases/download/<tag>/<asset>`（空格已转义）。

## 发布步骤

1. 改版本号（`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 三处一致）。
2. 构建（见上）。
3. 在 GitHub 创建 Release（tag 例如 `v1.3.0`），上传：
   - `BT.Market.Monitor_1.3.0_x64-setup.exe`（给新用户，也是更新包本体）
   - `BT.Market.Monitor_1.3.0_x64-setup.exe.sig`
   - `latest.json`（`url` 指向上面的 exe）

   GitHub 会把上传文件名里的空格替换成点号，`tools/make-latest-json.mjs` 与
   `tools/publish-release.ps1` 都按点号名生成/上传，保证清单里的 URL 与实际资产一致。
   也可以一步完成：

   ```powershell
   pwsh tools\publish-release.ps1 -Version 1.3.0 -Notes "本次更新说明"
   ```
4. 已安装用户下次启动会在设置里看到更新。

## 安全边界

- 更新包签名由 Tauri updater 在安装前校验；公钥写死在配置里，替换更新源无法绕过。
- 应用**不会**在没有用户点击的情况下下载或安装更新，也不会静默重启。
- 更新只覆盖应用文件；用户数据库、日志、备份留在原位置，升级不迁移、不清理。
- 回滚：重新发布一个版本号更高的旧功能版本即可；没有自动回滚机制。
