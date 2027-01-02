<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 标志">

# rs-explorer

**原汁原味、极致性能、最丝滑、永不卡死的 Windows 11 文件资源管理器（纯 Rust + GPUI）**

[English](../../README.md) · **简体中文** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · [Русский](README.ru.md)

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![平台](https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](#-系统要求)
[![许可证](https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF%E8%AF%81-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

[性能对比](#-与系统文件资源管理器对比) · [核心特性](#-特性) · [下载](#-下载) · [快捷键](#-快捷键) · [中文文档](#-文档) · [参与贡献](#-参与贡献)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="820" alt="rs-explorer 真机界面：原汁原味 Windows 11 布局、高清图标与右侧预览窗格">
</picture>

</div>

---

`rs-explorer` 采用纯 Rust 直接调用微软官方 [`windows-rs`](https://github.com/microsoft/windows-rs) 原生 Win32/COM 接口，基于 [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）构建硬件加速原生界面。

**为什么选择 `rs-explorer`？**
- **零学习成本、零系统破坏**：只读继承你的 Windows 偏好设置、快速访问、原生库、收藏夹、最近文件、OneDrive 同步徽标、ShellBags 与 WSL 发行版，绝不覆盖原生系统数据。
- **裸机级原生速度，零 WinUI/WebView 臃肿**：`System32` 加载 **9.80 ms**、内置 3-Gram 热搜 **0.35 ms**（无需管理员权限、无需安装 Everything）、约 **65 MB** 常驻内存、**0 ms** 主线程阻塞、**0px** 右键菜单零跳动。
- **自由开源（`AGPL-3.0-or-later`）与零遥测**：纯本地运行，全仓库接入 Kani、Miri、LibAFL、Semgrep、CodeQL 与红队对抗四层自动化安全防线。

## ⚡ 与系统文件资源管理器对比

<div align="center">
  <img src="../assets/benchmark-card.jpg" width="820" alt="rs-explorer Windows 11 性能基准">
</div>

以下数据由仓库内可复现基准工具 [`bench-probe`](../../tools/bench-probe) 发布版（`opt-level = 3`，`lto = "thin"`）与全量桌面 E2E 套件在 Windows 11 (x64) 实测得出：

| 维度 | rs-explorer | 系统文件资源管理器 |
| --- | --- | --- |
| 真实 `C:\Windows\System32` 流式加载（4,726 项） | **9.80 ms**（3 次中位数，10 批流式） | 切页渐进卡顿与列信息延迟填充 |
| 1 万项自然排序 / 中文拼音首字母筛选 | **11.57 ms** / **1.02 ms** | 可感知卡顿；无原生拼音首字母定位 |
| 10 万项自然排序 / 中文拼音首字母筛选 | **156.8 ms** / **19.5 ms**（SIMD 快路径） | 数秒假死或列表无响应 |
| UI 主线程阻塞（枚举、COM、图标、慢速网络盘/U 盘） | **0 ms**（全后台线程 + 代际号瞬时取消） | 历史 COM/Shell 耦合易拖死整个窗口 |
| 空闲 CPU 占用 | **0%**（`crossbeam_channel::Select::ready` 零轮询） | 后台外壳与 WinUI 叠加开销 |
| 桌面端真实常驻内存（E2E 实测 Working Set） | **约 62–73 MB**（纯 D3D11 原生渲染，零 Electron/WebView） | 多进程 `explorer.exe` + XAML Islands |
| 极速全盘搜索（`C:\` 零提权，未安装 Everything） | 首次冷搜首条命中 **4.00 ms**；3-Gram 索引热搜 **0.35 ms**（25 万项，磁盘快照仅 **10.99 MB**） | 依赖系统索引或缓慢递归卡顿 |
| Everything 复合语法 / Flow 模糊首字母（25 万项） | `ext:rs !node_modules` **49.37 ms** / `wprof` **45.56 ms** | 不支持复合排除、范围与模糊首字母 |

随时在你的本机一键复现基准测试：

```powershell
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
cargo run --release -p bench-probe -- --search C:\ .codex
```

## ✨ 特性

<table>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/stream-scroll.gif"><img src="../images/demos/stream-scroll-light.gif" width="380" alt="9.8ms 瞬开 System32 与丝滑滚屏"></picture><br><b>⚡ 永不卡死（9.80 ms 瞬开 System32）</b><br>目录枚举、缩略图、预览与 Shell 扩展全后台异步执行，按标签代际号瞬时取消过期任务，4,726 项 System32 满帧滚屏零卡顿。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/search-studio.gif"><img src="../images/demos/search-studio-light.gif" width="380" alt="0.35ms 全盘搜索与高阶查询面板"></picture><br><b>🔍 0.35 ms 全盘搜索与高阶查询面板</b><br>无需安装 Everything 或管理员权限，内置 3-Gram 索引热搜 0.35 ms；支持 Everything 语法、Flow 模糊首字母、中文拼音与一键小白「搜索技巧」。</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/quicklook.gif"><img src="../images/demos/quicklook-light.gif" width="380" alt="空格键 Quick Look 快速预览"></picture><br><b>👁️ 空格 Quick Look 与实时缩略图预览</b><br>按 <kbd>Space</kbd> 秒看 Markdown 表格、20+ 语言代码高亮、沙箱隔离图标视图实时缩略图与 EXIF/媒体元数据，支持 <kbd>↑</kbd>/<kbd>↓</kbd> 连续切换。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/archive-browse.gif"><img src="../images/demos/archive-browse-light.gif" width="380" alt="免解压直接浏览压缩包内部"></picture><br><b>📦 零解压直览多格式归档</b><br>双击直接穿透浏览 <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> 如同普通文件夹，严防 Zip-Slip，顶栏自动浮现「全部解压缩」。</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/context-menu.gif"><img src="../images/demos/context-menu-light.gif" width="380" alt="零跳动双层 Fluent 右键菜单与 8 种视图"></picture><br><b>🖱️ 零跳动双层右键与 8 种原生视图</b><br>一层常用菜单 0ms 瞬开且锚点锁定 0px 绝不移位（BitLocker、7-Zip、Git、VS、Zed）；支持分组依据、纵向多列列表、拉框多选与 128px 高清图标/缩略图。</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/undo-transfer.gif"><img src="../images/demos/undo-transfer-light.gif" width="380" alt="真实回收站 Ctrl+Z 还原与新建自动重命名"></picture><br><b>♻️ 真实回收站 <code>Ctrl+Z</code> 与异步传输引擎</b><br>支持从真实 Windows 回收站原子还原删除项、新建自动进入原地重命名，以及带实时 MB/s 速度曲线、暂停续传与冲突解决的异步文件传输引擎。</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/settings-themes.gif"><img src="../images/demos/settings-themes-light.gif" width="780" alt="独立双栏设置页、自由换肤与 7 语免重启热切"></picture><br><b>🎨 独立双栏设置、自由换肤与 7 语免重启切换</b><br>标题栏一键切换浅/深色主题与自定义 JSON 皮肤，自动适配高对比度；全画幅设置页免重启即时切换 7 种语言（397 键），并原样只读保留系统原生配置。</td>
</tr>
</table>

<table>
<tr>
<td width="50%" valign="top"><b>🪟 1:1 原生习惯，只读继承零破坏</b><br>原样只读继承你的 Windows 偏好设置、快速访问、原生库、收藏夹、OneDrive 同步徽标、ShellBags 与 WSL 发行版，绝不覆盖任何系统原生数据。</td>
<td width="50%" valign="top"><b>🚀 单进程多窗口、系统托盘常驻与免 UAC 自启</b><br>多窗口 &lt; 15 ms 秒开并零冗余共享内存索引，关闭末窗最小化至原生 Win32 托盘释放显存，支持当前用户零 UAC 开机静默自启（<code>--background</code>）。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🧲 全视图与跨窗口原生 COM OLE 拖放</b><br>支持详细信息/列表/图标全视图 6px 阈值多选拖出，精准投递到子文件夹、侧栏、面包屑、标签页、跨窗口及外部程序，严防目录自拖循环。</td>
<td width="50%" valign="top"><b>🛡️ <code>--shellguard</code> 独立沙箱、四层防线与零遥测</b><br>约 65 MB 低内存常驻，绑定 Job Object 的缩略图独立沙箱隔离缺陷解码器，原子写配置防断电丢失，纯本地运行、零遥测零追踪（<a href="../zh-CN/PRIVACY.md">隐私政策</a>）。</td>
</tr>
</table>

> 想了解四层搜索、异步传输、多格式归档与四层安全防线的完整技术细节，请参阅 [架构设计](../zh-CN/ARCHITECTURE.md) 与 [功能清单](../zh-CN/ROADMAP.md)。

## 📦 下载

从官方 [GitHub Releases](https://github.com/showkw/rs-explorer/releases) 获取全形态 Windows 官方包（`x64` / `ARM64`）与 `SHA256SUMS.txt` 校验文件：

| 安装形态 | 文件名格式 | 适用场景 |
| --- | --- | --- |
| **Windows 原生安装包（`.msi`）** | `rs-explorer-vX.Y.Z-{x64,arm64}.msi` | WiX v5 原生每用户安装、平滑覆盖升级与标准卸载 |
| **安装向导版（`-setup.exe`）** | `rs-explorer-vX.Y.Z-{x64,arm64}-setup.exe` | 经典 Inno Setup 多语言向导，支持开始菜单与可选桌面快捷方式 |
| **免安装单文件版（`-portable.exe`）** | `rs-explorer-vX.Y.Z-{x64,arm64}-portable.exe` | 单个可执行文件，随拷随用，无需安装 |
| **完整便携压缩包（`-portable.zip`）** | `rs-explorer-vX.Y.Z-{x64,arm64}-portable.zip` | 含 `bench-probe.exe`、说明文档与开源许可声明的完整绿色目录 |

- **内置纯 Rust SHA-256 远程 OTA 更新**：自动识别当前安装形态（`.msi` / `-setup.exe` / 绿色便携版），强制核验 `SHA256SUMS.txt` 后一键升级重启（可在「设置 → 常规与启动」自由开关）。
- 官方构建溯源与开源免费代码签名策略：[代码签名策略](../zh-CN/CODE_SIGNING.md)
- 版本递增策略、OTA 校验与升级数据保护：[更新说明](../zh-CN/guide/settings/updates.md)

## 🔒 隐私政策

`rs-explorer` 在本机完成全部文件浏览、索引搜索、预览与配置保存工作，**不含使用遥测、广告追踪或自动崩溃上报**。详情请参阅 [隐私政策](../zh-CN/PRIVACY.md)。

## 💻 系统要求

- **操作系统**：Windows 10 22H2（内部版本 19045）及以上版本或 Windows 11（`x64` 与 `ARM64`）
- **图形设备**：支持 DirectX 11 的显卡与驱动（Direct3D 11 + DirectComposition）

## 🔑 快捷键

| 快捷键 | 功能 |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>N</kbd> | 新建标签页 / 关闭标签页（含 `Ctrl+F4`） / 新建独立窗口 |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>1..9</kbd> / <kbd>F11</kbd> | 循环切标签 / 直达第 1–8 或末标签 / 切换全屏 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1..8</kbd> | 切换全部 8 种视图模式（支持 `Ctrl+Alt+1..8`）；`Ctrl+=` / `Ctrl+Numpad+` 自动适配列宽 |
| <kbd>↑↓←→</kbd> / <kbd>Ctrl</kbd>+<kbd>Space</kbd> / <kbd>Home</kbd>/<kbd>End</kbd>/<kbd>PgUp</kbd>/<kbd>PgDn</kbd> | 二维方向键移动、`Shift` 连选、`Ctrl+方向键`+`Ctrl+Space` 离散多选与分组感知跳转 |
| <kbd>Alt</kbd>+<kbd>Left</kbd> / <kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Alt</kbd>+<kbd>Up</kbd> / <kbd>Backspace</kbd> | 后退 / 前进 / 返回上级目录 |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd> / <kbd>F4</kbd> / <kbd>F6</kbd> | 编辑地址栏 / 切换窗格焦点（`Ctrl+Shift+E` 展开左侧目录树） |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> / <kbd>F3</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> / <kbd>Ctrl</kbd>+<kbd>K</kbd> | 聚焦搜索框 / 展开收起 Everything + Flow 高阶查询面板（即输即搜，`Esc` 退出） |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | 搜索结果直达所在目录 / 以管理员身份运行选中程序 |
| <kbd>F5</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> | 刷新当前目录、侧边栏与皮肤列表 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd> / <kbd>F2</kbd> | 新建文件夹（自动进入重命名） / 原地重命名（支持 `Tab`/`Shift+Tab` 连续重命名） |
| <kbd>Enter</kbd> / <kbd>Shift</kbd>+<kbd>F10</kbd> | 进入文件夹或默认打开 / 键盘打开零跳动 Fluent 右键菜单（支持菜单键） |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | 系统剪贴板复制 / 剪切 / 粘贴（`CF_HDROP`） / 复制文件路径 |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | 全类型身份校验撤销 / 重做（重命名、新建、复制、移动与真实回收站还原） |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | 全选当前可见项目 |
| <kbd>Delete</kbd> / <kbd>Ctrl</kbd>+<kbd>D</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd> | 移入回收站 / 永久删除 |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> / <kbd>Alt</kbd>+双击 | 打开 Windows 原生属性弹窗 |
| <kbd>Alt</kbd>+<kbd>P</kbd> / <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> / <kbd>Space</kbd> | 切换预览窗格 / 详细信息窗格 / 居中 Quick Look 快速预览（支持上下键切换） |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | 切换隐藏文件显示 / 在当前目录打开终端 |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> / <kbd>Ctrl</kbd>+滚轮 | 打开独立「设置」标签页 / 平滑缩放图标视图模式 |

## 📚 文档

仓库全部核心文档均提供**完整简体中文版**与英文主版同步维护：

| 简体中文文档 | 英文主版 | 内容概览 |
| --- | --- | --- |
| [架构设计（ARCHITECTURE）](../zh-CN/ARCHITECTURE.md) | [English](../../ARCHITECTURE.md) | Workspace 分层架构、永不卡死机制与四层安全防线 |
| [功能清单（ROADMAP）](../zh-CN/ROADMAP.md) | [English](../../ROADMAP.md) | Windows 11 原生文件资源管理器逐项功能核对清单 |
| [更新日志（CHANGELOG）](../zh-CN/CHANGELOG.md) | [English](../../CHANGELOG.md) | 历次功能、安全加固与缺陷修复记录 |
| [工程规范（AGENTS）](../zh-CN/AGENTS.md) | [English](../../AGENTS.md) | 工程铁律、按改动验证矩阵与人类/AI 协作规范 |
| [CI/CD 规范（.github/AGENTS）](../zh-CN/GITHUB_AGENTS.md) | [English](../../.github/AGENTS.md) | CI/CD 工作流、SHA 固定、发布与代码签名规则 |
| [构建加速指南（BUILD）](../zh-CN/BUILD.md) | [English](../BUILD.md) | 本地编译加速（`cargo t`、`quick` Profile、`sccache`） |
| [主题与皮肤指南（THEMING）](../zh-CN/THEMING.md) | [English](../THEMING.md) | 可替换 JSON 皮肤 Schema 与热加载指南 |
| [更新说明（updates）](../zh-CN/guide/settings/updates.md) | [English](../guide/settings/updates.md) | 更新通道、签名校验与升级数据安全 |
| [代码签名策略（CODE_SIGNING）](../zh-CN/CODE_SIGNING.md) | [English](../CODE_SIGNING.md) | CI 可复现构建、团队审批角色与 SignPath 开源代码签名策略 |
| [隐私政策（PRIVACY）](../zh-CN/PRIVACY.md) | [English](../../PRIVACY.md) | 本地数据处理与零遥测隐私承诺 |
| [安全策略（SECURITY）](../zh-CN/SECURITY.md) | [English](../../SECURITY.md) | 供应链防线与私密安全漏洞上报流程 |
| [参与贡献（CONTRIBUTING）](../zh-CN/CONTRIBUTING.md) | [English](../../CONTRIBUTING.md) | Pull Request 指南、本地自检与 AGPL 合规说明 |
| [行为准则（CODE_OF_CONDUCT）](../zh-CN/CODE_OF_CONDUCT.md) | [English](../../CODE_OF_CONDUCT.md) | 社区行为准则 |
| [Procmon 红队审计指南](../zh-CN/PROCMON.md) | [English](../../scripts/procmon/README.md) | Sysinternals Procmon 抓包与 DLL/注册表自动化审计 |

## 🔧 从源码构建

```powershell
cargo run -p rs-explorer-app
cargo t
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude rs-explorer-e2e
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
cargo build --release -p rs-explorer-app
```

## 🤝 参与贡献

热烈欢迎提交 Issue、参与 [GitHub Discussions](https://github.com/showkw/rs-explorer/discussions) 讨论或发起 Pull Request 一起共建！提交前请先阅读 [贡献指南](../zh-CN/CONTRIBUTING.md) 与 [工程规范](../zh-CN/AGENTS.md)。发现安全漏洞请通过 [安全策略](../zh-CN/SECURITY.md) 私下报告。

## 🙏 致谢

`rs-explorer` 构建于 [GPUI](https://www.gpui.rs/)、微软 [`windows-rs`](https://github.com/microsoft/windows-rs)、`notify`、`serde`、`crossbeam-channel`、`pinyin` 等 240 个优秀开源项目之上，完整声明见 [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt)。

## ⭐ Star 趋势

<a href="https://www.star-history.com/#showkw/rs-explorer&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date" alt="rs-explorer 的 Star 数量变化">
  </picture>
</a>

## 📄 许可证

`rs-explorer` 是自由软件，依据 [GNU Affero General Public License](../../LICENSE) 第 3 版或任何更高版本（`AGPL-3.0-or-later`）发布。

<div align="center">
<br>
<sub>rs-explorer · 原汁原味高性能 Windows 文件资源管理器 · AGPL-3.0-or-later</sub>
</div>
