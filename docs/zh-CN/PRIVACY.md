# 隐私政策（Privacy Policy）

[English](../../PRIVACY.md) · **简体中文**

`rs-explorer` 在用户本机完成全部目录浏览、极速搜索（含 NTFS `$MFT`、3-Gram 本地索引与流式搜索）、图标与缩略图提取、内容预览、皮肤渲染与设置保存工作。

- **零遥测与零追踪**：`rs-explorer` 不包含任何使用行为遥测、广告 SDK、设备指纹采集或自动崩溃上报。
- **数据完全留在本机**：应用配置（`%APPDATA%\rs-explorer\config.json`）、自定义皮肤（`%APPDATA%\rs-explorer\themes\`）、按当前用户 SID 隔离的极速搜索索引快照（优先存放在非 C 盘固定卷隐藏目录 `<Drive>:\.rs-explorer-cache\<sid_hash_16>\indexes\`，单盘环境回退 `%LOCALAPPDATA%\rs-explorer\indexes\`）与收藏列表全部保存在本机，绝不上传您的文件名、目录路径、文件内容、账户名或使用历史。
- **只读继承 Windows 原生痕迹**：`rs-explorer` 仅在本地只读读取 Windows 资源管理器的公开设置、快速访问、最近使用文件、原生库与 ShellBags 用于还原熟悉体验，不篡改、不清空、不对外传输这些数据。

## 联网功能与用户控制

| 功能 | 何时联网、访问对象与发送内容 | 控制方式 |
| --- | --- | --- |
| 日常文件浏览与本地搜索 | **完全不联网**（仅访问用户主动打开的本地路径或局域网 UNC/SMB 共享路径）。 | 默认 100% 离线运行。 |
| 外部链接与反馈 | 仅在用户主动点击项目主页、GitHub Releases、Issues 或 Discussions 链接时，由系统默认浏览器访问对应网页。关于页「复制诊断信息」已自动脱敏。 | 完全由用户手动触发。 |
| 手动检查更新（`关于 -> 检查更新`） | 仅在用户**手动点击检查更新按钮**时经 WinHTTP TLS 1.2+ 请求 GitHub Releases 接口（`https://api.github.com/repos/showkw/rs-explorer/releases/latest`），仅暴露常规 HTTP 请求元数据（IP、时间、User-Agent），不附带任何本地文件或用户标识。详见 [更新说明](guide/settings/updates.md)。 | 后台绝不静默联网；不点击即 100% 离线。 |

相关第三方服务隐私声明：
- GitHub 仓库、Releases 与 Issues：[GitHub General Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)

如对隐私政策有疑问，可通过 [GitHub Issues](https://github.com/showkw/rs-explorer/issues) 联系维护者；涉及安全漏洞或敏感信息请使用 [私密安全报告](https://github.com/showkw/rs-explorer/security/advisories/new)。
