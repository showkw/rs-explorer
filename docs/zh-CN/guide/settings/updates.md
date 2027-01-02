# 更新说明（Updates）

[English](../../../guide/settings/updates.md) · **简体中文**

本页说明 `rs-explorer` 的版本发布通道、手动零遥测更新检查、下载与校验红线，以及版本升级/降级时对本地配置与用户数据的保护机制。

> [!NOTE]
> **当前阶段说明（v0.1.x）**：当前 `rs-explorer` 通过 [GitHub Releases](https://github.com/showkw/rs-explorer/releases) 发布便携版压缩包与 `SHA256SUMS.txt`，后台**零静默联网**。你可在 **设置 → 关于 → 检查更新** 按需手动触发一次 GitHub Releases 检查（WinHTTP TLS 1.2+、SemVer 2.0.0 防回退与官方仓库 URL 严格校验）。

---

## 1. 更新设置项规划（设置 → 更新）

后续安装版/WinGet 分发渠道上线应用内更新后，所有选项均保持可选并以 `#[serde(default)]` 存入 `%APPDATA%\rs-explorer\config.json`：

- **自动检查更新**：支持一键关闭，仅在用户主动点击**检查更新**时联网（100% 离线可控）。
- **温和提示**：仅在右下角状态栏温和提示一次（支持「此版本不再提醒」），绝不弹窗抢焦点打断文件操作。
- **更新通道**：**稳定版（Stable，默认）** 与 **测试版（Beta）**。
- **下载线路**：默认直连 GitHub Releases，或由用户按需显式配置自定义 HTTPS 镜像/加速代理。

## 2. 版本类型与运行模式

- **开发构建（`dev` / 本地源码编译）**：跳过自动更新检查。
- **便携版（Portable ZIP，当前默认形态）**：发现新版本后展示版本差异与官方发布页链接，由用户手动下载并校验 `SHA256SUMS.txt` 后替换，绝不在后台擅自覆写可执行文件。
- **安装版（规划中，含 MSIX / 安装器 / WinGet）**：支持断点续传下载到 `%LOCALAPPDATA%\rs-explorer\updates\`，验签通过后由用户点击**重启并更新**平滑替换。

## 3. 下载线路与强制校验红线

> [!IMPORTANT]
> 使用第三方加速代理时，代理服务方可获知本机 IP 与公开下载 URL。如需零中转直连，请始终选择直连 GitHub Releases。

所有更新路径无条件执行同一套安全门禁，任一校验失败立即中止并清理损坏缓存：

1. **严格防降级（Anti-Rollback）**：仅接受 SemVer 2.0.0 严格高于当前运行版本的目标包。
2. **SHA-256 完整性校验**：下载完成后比对 `SHA256SUMS.txt` 哈希值。
3. **来源与 Authenticode 校验**：严格校验官方仓库 `https://github.com/showkw/rs-explorer/` 前缀；接入开源免费代码签名后（见 [代码签名策略](../../CODE_SIGNING.md)），同步核验 Windows Authenticode 签名链与 RFC 3161 时间戳。
4. **占用检测与可重试**：若 `rs-explorer.exe` 正被占用，清晰提示原因并安全保留原版本。

## 4. 升级、降级与用户数据安全

- **零破坏升级**：升级 `rs-explorer` 不会修改、清空或覆盖用户原本的 Windows 文件资源管理器设置、快速访问、最近文件、收藏夹或 `desktop.ini` 痕迹。
- **原子配置保留**：`%APPDATA%\rs-explorer\config.json`（含 `.bak` 备份）与 `%APPDATA%\rs-explorer\themes\` 跨版本自动保留并向前兼容。

> [!WARNING]
> 如需手动降级到更早版本，请先备份 `%APPDATA%\rs-explorer\config.json`。旧版本重新保存时可能会丢弃新版本新增的可选字段。

## 5. 当前手动更新与完整性校验步骤

1. 前往官方发布页：[https://github.com/showkw/rs-explorer/releases](https://github.com/showkw/rs-explorer/releases)
2. 下载对应架构（`x86_64-pc-windows-msvc` 或 `aarch64-pc-windows-msvc`）的便携版 `.zip` 与 `SHA256SUMS.txt`。
3. 在 PowerShell 中验证文件哈希一致后解压覆盖旧程序目录：

```powershell
Get-FileHash .\rs-explorer-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```
