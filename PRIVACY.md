# 隐私政策 / Privacy Policy

[简体中文](#简体中文) · [English](#english)

---

## 简体中文

`rs-explorer` 在用户本机完成全部目录浏览、文件搜索（含 NTFS `$MFT` 与流式搜索）、图标提取、缩略图/文本预览、皮肤渲染与设置保存工作。

- **零遥测与零追踪**：`rs-explorer` 不包含任何使用行为遥测、广告 SDK、设备指纹采集或自动崩溃上报。
- **数据完全留在本机**：应用配置（`%APPDATA%\rs-explorer\config.json`）、自定义皮肤（`%APPDATA%\rs-explorer\themes\`）、本地极速搜索索引快照（优先存放在非 C 盘固定卷隐藏目录 `<Drive>:\.rs-explorer-cache\indexes\`，单盘环境回退 `%LOCALAPPDATA%\rs-explorer\indexes\`）与收藏列表全部保存在本机，绝不自动上传您的文件名、目录路径、文件内容、账户名或使用历史。
- **只读继承 Windows 原生痕迹**：`rs-explorer` 仅在本地只读读取 Windows 资源管理器的公开设置、快速访问与最近使用记录用于还原熟悉体验，不篡改、不清空、不对外传输这些数据。

### 联网功能与用户控制

| 功能 | 何时联网、访问对象与发送内容 | 控制方式 |
| --- | --- | --- |
| 日常文件浏览与本地搜索 | **完全不联网**（仅访问用户主动打开的本地路径或局域网 UNC/SMB 共享路径）。 | 默认完全离线运行。 |
| 外部链接与反馈 | 仅在用户主动点击项目主页、GitHub Releases、Issues 或 Discussions 链接时，由系统默认浏览器访问对应网页。提交 Issue 或日志附件时，公开内容受 GitHub 隐私政策约束。 | 完全由用户手动触发；上传诊断信息前可自行检查并删除敏感路径。 |
| 版本更新检查（规划中 / 可选） | 详见 [docs/guide/settings/updates.md](docs/guide/settings/updates.md)。正式启用应用内更新后，仅请求 GitHub Releases 或用户显式选择的下载线路/镜像，接收方仅可见常规 HTTP 请求信息（IP、请求时间、资源 URL 与 User-Agent），不附带任何本地文件或用户标识。 | 支持关闭自动检查更新，或选择「仅连接 GitHub」避免经过第三方加速代理。 |

相关第三方服务隐私声明：
- GitHub 仓库、Releases 与 Issues：[GitHub General Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)

如对隐私政策有疑问，可通过 [GitHub Issues](https://github.com/showkw/rs-explorer/issues) 联系维护者；涉及安全漏洞或敏感信息请使用[私密安全报告](https://github.com/showkw/rs-explorer/security/advisories/new)。

---

## English

`rs-explorer` performs all directory browsing, file search (including NTFS `$MFT` and streaming search), icon extraction, preview rendering, skin loading, and settings persistence strictly on your local machine.

- **Zero Telemetry & Zero Tracking**: `rs-explorer` contains no usage analytics, advertising trackers, device fingerprinting, or automatic crash uploads.
- **Local-Only Data**: Application settings (`%APPDATA%\rs-explorer\config.json`), custom skins (`%APPDATA%\rs-explorer\themes\`), compact local search index snapshots (stored on a non-`C:` fixed drive at `<Drive>:\.rs-explorer-cache\indexes\` whenever available, falling back to `%LOCALAPPDATA%\rs-explorer\indexes\` on `C:`-only hosts), and favorites stay strictly on your device. File names, directory paths, file contents, account names, and browsing history are never uploaded.
- **Read-Only Inheritance of Windows Preferences**: `rs-explorer` reads native Windows Explorer preferences, Quick Access items, and Recent files locally in read-only mode to preserve your familiar setup without altering or transmitting them.

### Network Features and Controls

| Feature | When it connects, recipients, and data sent | Controls |
| --- | --- | --- |
| Everyday browsing & local search | **No internet connection** (only accesses local drives or LAN UNC/SMB paths explicitly opened by the user). | Runs completely offline by default. |
| External links & issue reports | Only when the user manually clicks project links (GitHub repository, Releases, Issues, Discussions) in their browser. Public issues and attachments are governed by GitHub's privacy policy. | Strictly user-initiated; review and redact any personal paths before posting diagnostics. |
| Update checks (planned / opt-in) | See [docs/guide/settings/updates.md](docs/guide/settings/updates.md). When in-app update checks are enabled, requests contact only GitHub Releases or the user-selected route/mirror, exposing only standard HTTP request metadata (IP, timestamp, asset URL, User-Agent) and never any local filenames or identifiers. | Can be disabled for manual-only checks, or restricted to GitHub-only without proxies. |

Third-party privacy statements:
- GitHub hosting, Releases, and Issues: [GitHub General Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)

Questions about privacy can be raised via [GitHub Issues](https://github.com/showkw/rs-explorer/issues), or privately through [GitHub Security Advisories](https://github.com/showkw/rs-explorer/security/advisories/new).
