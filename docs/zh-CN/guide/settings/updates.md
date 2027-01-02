# 更新说明（Updates）

[English](../../../guide/settings/updates.md) · **简体中文**

本页说明 `rs-explorer` 的语义化版本递增规则、内置纯 Rust SHA-256 远程 OTA 更新引擎、Windows 多形态安装包、强制安全校验门禁及本地配置保护机制。

> [!NOTE]
> **v1.0.0+ 内置应用内 SHA-256 OTA 更新**：`rs-explorer` 在 [GitHub Releases](https://github.com/showkw/rs-explorer/releases) 同时发布 `x64` 与 `ARM64` 架构的 4 种 Windows 安装/便携形态（`.msi`、`-setup.exe`、`-portable.exe`、`-portable.zip`）与统一 `SHA256SUMS.txt`。应用零遥测，且**仅在您主动点击确认后**才会下载与安装更新。

---

## 1. 语义化版本号策略（SemVer 2.0.0）

自 **`v1.0.0`** 正式版起，版本号严格遵循 [SemVer 2.0.0](https://semver.org/lang/zh-CN/) 规则：

- **修订号（第三位 `1.0.x`）**：Bug 修复合并发布、稳定性补丁与安全修复。
- **次版本号（第二位 `1.x.0`）**：向下兼容的大功能更新与核心能力迭代。
- **主版本号（第一位 `x.0.0`）**：重大架构重构或破坏性变更更新。

## 2. 更新设置项（设置 → 常规与启动 / 关于）

所有更新偏好均以 `#[serde(default)]` 本地保存于 `%APPDATA%\rs-explorer\config.json`：

- **启动时自动检查更新**：正式版交互式启动 4 秒后仅向 GitHub Releases 发起一次零遥测静默检查；可在 **设置 → 常规与启动** 随时一键关闭保持 100% 离线，仍可通过 **设置 → 关于 → 检查更新** 手动触发。
- **无干扰更新提示条**：发现新版本后仅在状态栏上方展示 1 行极简 Fluent 提示条（提供「下载更新」「查看发布页」「跳过此版本」与关闭），绝不弹窗、绝不抢焦点。
- **开发与测试隔离**：Debug 构建、`RS_EXPLORER_NO_IPC=1` 与 `--separate-process` 模式自动跳过启动检查。

## 3. 多形态安装识别与 OTA 无缝升级

`rs-explorer` 在后台线程通过隔离注册表标记（`HKCU\Software\rs-explorer\Install\{Msi,Setup}`）自动识别当前运行形态（渲染帧零磁盘/注册表调用）：

- **Inno Setup 安装版（`-setup.exe`）**：下载同架构 `-setup.exe`，通过 SHA-256 校验后以 `/SILENT /SP- /CLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /OTA_RELAUNCH` 静默更新并自动重启应用。
- **Windows Installer 原生安装包（`.msi`）**：下载同架构 `.msi`，通过 SHA-256 校验后调用受信任 `System32\msiexec.exe /i <msi> /passive OTA_RELAUNCH=1` 升级并自动重启。
- **绿色便携版（`-portable.exe` / `-portable.zip`）**：下载同架构 `-portable.exe`，通过 SHA-256 校验后采用零 `.bat`/PowerShell 脚本的原子 NTFS `MoveFileExW` 热替换（失败自动回滚并保留恢复文件），随后经 `--post-ota-wait=<pid>:<creation_ft>` 身份核验等待旧进程退出并自动清理 `.rs-explorer-ota.old`。

## 4. 强制安全校验红线（Fail-Closed）

所有 OTA 路径均强制执行同一套闭环校验，任一环节失败立即中止并清理 `.part` 临时文件：

1. **严格防降级与跨版本绑定**：仅接受 SemVer 2.0.0 严格高于当前运行版本的发布，且资产文件名与下载 URL（含 `SHA256SUMS.txt`）必须精确绑定至同一 `tag_name`。
2. **TLS 1.2+ 与逐跳域名白名单**：WinHTTP 开启 `WINHTTP_OPTION_REDIRECT_POLICY_NEVER` 禁用自动跳转，逐跳校验重定向目标仅允许官方 GitHub 域（`github.com`、`api.github.com`、`objects.githubusercontent.com`、`release-assets.githubusercontent.com`、`github-releases.githubusercontent.com`）。
3. **强制纯 Rust SHA-256 完整性校验**：文件流式下载至经 `SHGetKnownFolderPath(FOLDERID_LocalAppData)` 定位且具受保护私有 DACL 的 `%LOCALAPPDATA%\rs-explorer\updates\<tag>` 目录，与 `SHA256SUMS.txt` 进行恒定时间比对。
4. **句柄锁定零 TOCTOU 执行前重校验**：执行安装器或便携替换前，以 `FILE_SHARE_READ | FILE_FLAG_OPEN_REPARSE_POINT` 锁定文件句柄、断言 `nNumberOfLinks == 1` 与当前用户私有 DACL，并基于同一锁定句柄重算 SHA-256。

## 5. 升级、降级与用户数据安全

- **零破坏升级**：升级绝不修改、清空或覆盖用户原本的 Windows 文件资源管理器设置、快速访问、最近文件、收藏夹或 `desktop.ini` 痕迹。
- **原子配置保留**：`%APPDATA%\rs-explorer\config.json`（含 `.bak` 备份）与 `%APPDATA%\rs-explorer\themes\` 跨版本自动向前兼容。

> [!WARNING]
> 如需手动降级到更早版本，请先备份 `%APPDATA%\rs-explorer\config.json`，旧版本重新保存时可能会丢弃新版本新增的可选字段。

## 6. 手动下载与哈希校验

1. 打开官方发布页：[https://github.com/showkw/rs-explorer/releases](https://github.com/showkw/rs-explorer/releases)
2. 按需下载 `x64` 或 `arm64` 对应的 `-setup.exe`、`.msi`、`-portable.exe` 或 `-portable.zip`，并下载 `SHA256SUMS.txt`。
3. 在 PowerShell 中验证 SHA-256 一致：

```powershell
Get-FileHash .\rs-explorer-v1.0.0-x64.msi -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```
