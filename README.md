<div align="center">

<img src="assets/rs-explorer.png" width="112" height="112" alt="rs-explorer 标志">

# rs-explorer

**原汁原味、极致性能、最丝滑、永不卡死的 Windows 文件资源管理器（Rust + GPUI）**

**简体中文** · [English](docs/i18n/README.en.md) · [繁體中文](docs/i18n/README.zh-TW.md) · [日本語](docs/i18n/README.ja.md) · [한국어](docs/i18n/README.ko.md) · [Deutsch](docs/i18n/README.de.md) · [Русский](docs/i18n/README.ru.md)

[![最新版本](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![平台](https://img.shields.io/badge/%E5%B9%B3%E5%8F%B0-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](#-系统要求)
[![许可证](https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF%E8%AF%81-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](LICENSE)

[性能对比](#-与系统文件资源管理器对比) · [核心特性](#-特性) · [下载](#-下载) · [快捷键](#-快捷键) · [文档](#-文档) · [参与贡献](#-参与贡献)

</div>

---

`rs-explorer` 采用纯 Rust 直接调用微软官方 [`windows-rs`](https://github.com/microsoft/windows-rs) 原生 Win32/COM 接口，基于 [GPUI](https://www.gpui.rs/)（Direct3D 11 / DirectWrite / DirectComposition）构建硬件加速原生界面。我们的唯一目标是：**重造一个原汁原味、零学习成本、最强响应、最丝滑、永不卡死、最低资源占用，且完整只读保留用户原生 Windows 配置与使用痕迹的自由开源文件资源管理器。**

## ⚡ 与系统文件资源管理器对比

以下数据由仓库内可复现基准工具 [`bench-probe`](tools/bench-probe) 发布版（`opt-level = 3`，`lto = "thin"`）与全量桌面 E2E 套件在 Windows 11 (x64) 实测得出：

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

随时在你的本机一键复现基准测试（支持目录枚举、10 万项排序与全盘搜索实测）：

```powershell
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
cargo run --release -p bench-probe -- --search C:\ .codex
```

## ✨ 特性

<table>
<tr>
<td width="50%" valign="top"><b>永不卡死（UI 主线程零阻塞）</b><br>目录枚举（<code>FindFirstFileExW</code> + <code>FIND_FIRST_EX_LARGE_FETCH</code>）、目录监听（<code>ReadDirectoryChangesW</code>）、驱动器容量、系统图标提取、文本预览、配置落盘与 Windows COM/Shell 调用全部在后台线程完成；按标签原子代际号瞬时取消过期加载。</td>
<td width="50%" valign="top"><b>1:1 还原 Windows 11 与原生痕迹只读继承</b><br>原样只读继承你的 Windows 资源管理器偏好（隐藏文件、受保护系统文件、扩展名显隐、紧凑视图、默认启动位置、自动展开树、导航窗格「显示库」）、全部快速访问固定与常用目录、原生「库 (Libraries)」（<code>*.library-ms</code>）、<code>Links\*.lnk</code> 收藏夹、最近使用的文件、<code>desktop.ini</code> 本地化名称与自定义文件夹图标、零开销 OneDrive 云端同步状态徽标（<code>☁</code>/<code>✓</code>）、每目录独立视图/排序/分组记忆与 Linux (WSL) 发行版，绝不覆盖或清空原生数据。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>全自绘双层 Windows 11 Fluent 右键菜单与 <code>.lnk</code> 原生直达</b><br>覆盖文件/目录、目录空白、「此电脑」（含映射/断开网络驱动器）与各磁盘右键菜单；一层菜单 0ms 瞬开并自动前置高频第三方扩展，「显示更多选项」在 GPUI 内完整渲染全部 Windows <code>IContextMenu</code> 扩展（BitLocker、7-Zip、Defender、Git、格式化等）与级联子菜单；原生解析文件夹与系统虚拟位置（含「此电脑」）<code>.lnk</code> 快捷方式，直接在应用内丝滑跳转。</td>
<td width="50%" valign="top"><b>超越 Everything + 融合 Flow Launcher 的四层极速搜索</b><br>内置纯 Rust <b>四层自动级联引擎</b>（无需管理员权限、无需安装第三方软件）：① NTFS <code>$MFT</code> + USN 增量；② 可选 Everything IPC 零提权直连；③ <b>内置扁平内存池 + 3-Gram 倒排索引</b>（单盘 ≤25 万常用项、仅占约 10 MB 磁盘且优先存放非 C 盘固定卷隐藏缓存目录，热搜 <b>&lt; 1 ms</b>，首次冷搜自动建索引并带友好实时提示）；④ 2–4 线程低优先级零分配优先扫描（首条 <b>4 ms</b> 直推）。附带独立可折叠<b>高阶查询面板</b>（<kbd>Ctrl+Shift+F</kbd>/<kbd>Ctrl+K</kbd>）：范围切换（当前目录/当前磁盘/全部磁盘）、一键类型/大小/时间标签、完整 Everything 语法（<code>ext:rs;md</code>、<code>!排除</code>、<code>a|b</code>、<code>size:1mb..50mb</code>、<code>dm:today</code>、<code>path:</code>、<code>regex:</code>）、Flow Launcher 智能模糊首字母排序、结果内联所在路径与 <kbd>Ctrl+Enter</kbd> 直达目录。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>完整导航、多格式压缩包零解压直浏览、媒体元数据、OLE 拖放与进程隔离</b><br>一体化多标签页（左键拖拽重排 + 拖出分离独立窗口 + 单实例 Named Pipe 唤起 + 可逆零 UAC 文件夹接管）、左侧「展开到当前文件夹」、原生 Windows COM OLE 拖放（支持 <code>Ctrl</code>/<code>Shift</code>/<code>Alt</code> 复制/移动/快捷方式与中文 <code>CF_HDROP</code>）、只读导入 Windows ShellBags 视图记录、双击 <code>.zip</code>/<code>.tar</code>/<code>.7z</code>/<code>.tar.gz</code>/<code>.tar.xz</code>/<code>.tar.zst</code>/<code>.rar</code> 零解压穿透浏览（防 Zip-Slip/Tar-Slip + 顶部「全部解压缩」）、一层右键直出 Win11 现代 <code>IExplorerCommand</code> 扩展、独立 <code>--shellguard</code> 沙箱子进程隔离第三方缩略图解码、右键列头自定义列（创建日期/属性）、全视图拉框多选、<code>SHIL_JUMBO</code> 128px 高清图标 8 视图、20+ 语言代码语法高亮、JPEG EXIF 与 WAV/FLAC/MP3/MP4 媒体元数据、系统高对比度无障碍模式自适应与 <kbd>Space</kbd> Quick Look。</td>
<td width="50%" valign="top"><b>独立双栏设置/关于页、手动零遥测更新检查与 7 语免重启切换</b><br>窗口控制按钮紧靠左侧一键切换皮肤与浅/深色主题；命令栏并列呈现「选项 ⌄」与独立「设置」（<kbd>Ctrl+,</kbd>）按钮，在全画幅双栏设置与关于页中集中管理 7 语即时切换（336 项完整本地化键）、启动与单实例/ShellBags 导入、非 C 盘索引缓存、100% Windows 11 原生快捷键速查、手动按需 GitHub Releases 更新检查（SemVer 防回退 + 官方链接校验）及脱敏诊断信息复制。</td>
</tr>
<tr>
<td width="50%" valign="top"><b>内置高速异步文件传输引擎与原生肌肉记忆</b><br>独立后台线程异步复制/移动引擎（同卷原子秒移、原生 Win32 <code>CopyFileExW</code> 临时文件原子落盘完整保留 NTFS ADS 与属性/时间戳、显式迭代栈免疫深层目录溢出、源/目标 <code>FileIdentity</code> 防覆盖校验、右下角非阻塞进度浮窗与实时 MB/s 速度曲线、协同暂停/继续、取消零残留、替换/跳过/保留两者交互式冲突解决）、系统剪贴板 <code>CF_HDROP</code> 互通、真实回收站与永久删除、5 项原生 + 动态 <code>ShellNew</code>「新建」菜单且新建立即原地重命名、<kbd>F2</kbd> 主文件名智能选中与 <kbd>Tab</kbd> 连续重命名、确认制本地撤销/重做（<kbd>Ctrl+Z</kbd>/<kbd>Ctrl+Y</kbd>）。</td>
<td width="50%" valign="top"><b>克制、抗崩与隐私优先</b><br>不劫持任务栏、不篡改文件关联；配置经 <code>.tmp</code> + <code>sync_all</code> + <code>.bak</code> 原子写入防蓝屏丢失；Release 保留 <code>panic = "unwind"</code> 单任务异常不拖垮主窗；零遥测、零追踪（<a href="PRIVACY.md">隐私政策</a>）。</td>
</tr>
</table>

## 📦 下载

从官方 [GitHub Releases](https://github.com/showkw/rs-explorer/releases) 获取 Windows 便携版压缩包（`x64` / `ARM64`）与 `SHA256SUMS.txt` 校验文件。

- 官方构建溯源与开源免费代码签名策略：[代码签名策略](docs/CODE_SIGNING.md)
- 更新通道、下载线路、签名校验与升级数据保护：[更新说明](docs/guide/settings/updates.md)

## 🔒 隐私政策

`rs-explorer` 在本机完成全部文件浏览、索引搜索、预览与配置保存工作，**不含使用遥测、广告追踪或自动崩溃上报**。详情请参阅[隐私政策](PRIVACY.md)。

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
| <kbd>Enter</kbd> / <kbd>Shift</kbd>+<kbd>F10</kbd> | 进入文件夹或默认打开 / 键盘打开 Fluent 右键菜单（支持菜单键） |
| <kbd>Ctrl</kbd>+<kbd>C</kbd> / <kbd>Ctrl</kbd>+<kbd>X</kbd> / <kbd>Ctrl</kbd>+<kbd>V</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> | 系统剪贴板复制 / 剪切 / 粘贴（`CF_HDROP`） / 复制文件路径 |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | 全类型身份校验撤销 / 重做（重命名、新建、复制、移动） |
| <kbd>Ctrl</kbd>+<kbd>A</kbd> | 全选当前可见项目 |
| <kbd>Delete</kbd> / <kbd>Ctrl</kbd>+<kbd>D</kbd> / <kbd>Shift</kbd>+<kbd>Delete</kbd> | 移入回收站 / 永久删除 |
| <kbd>Alt</kbd>+<kbd>Enter</kbd> / <kbd>Alt</kbd>+双击 | 打开 Windows 原生属性弹窗 |
| <kbd>Alt</kbd>+<kbd>P</kbd> / <kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> / <kbd>Space</kbd> | 切换预览窗格 / 详细信息窗格 / 居中 Quick Look 快速预览（支持上下键切换） |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | 切换隐藏文件显示 / 在当前目录打开终端 |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> / <kbd>Ctrl</kbd>+滚轮 | 打开独立「设置」标签页 / 平滑缩放图标视图模式 |

## 📚 文档

| 文档 | 内容概览 |
| --- | --- |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Workspace 分层架构、永不卡死机制与渲染管线 |
| [ROADMAP.md](ROADMAP.md) | Windows 11 原生文件资源管理器逐项功能核对清单 |
| [AGENTS.md](AGENTS.md) | 工程铁律、按改动验证矩阵与人类/AI 协作规范 |
| [docs/BUILD.md](docs/BUILD.md) | 本地编译加速（`cargo t`、`quick` Profile、`sccache`） |
| [docs/THEMING.md](docs/THEMING.md) | 可替换 JSON 皮肤 Schema 与热加载指南 |
| [docs/guide/settings/updates.md](docs/guide/settings/updates.md) | 更新通道、下载线路、签名校验与升级数据安全 |
| [docs/CODE_SIGNING.md](docs/CODE_SIGNING.md) | CI 可复现构建、团队审批角色与 SignPath 开源代码签名策略 |
| [PRIVACY.md](PRIVACY.md) | 本地数据处理与零遥测隐私承诺 |
| [CHANGELOG.md](CHANGELOG.md) | 历次变更记录 |

## 🔧 从源码构建

### 环境要求

- Windows 10 22H2 / Windows 11（`x64` 或 `ARM64`）
- Rust `1.100+`（MSVC 工具链，锁定在 [`.rust-version`](.rust-version)）与 Windows SDK（`rc.exe` 用于嵌入原生应用图标）

```powershell
# 开发模式运行（依赖默认开启 opt-level=2，调试即流畅）
cargo run -p rs-explorer-app

# 秒级核心/状态机/Shell 单元测试（跳过 GPUI 链接）
cargo t

# 全仓格式化、零警告 Clippy 与单元测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude rs-explorer-e2e

# 校验 7 语外置 JSON 词典与第三方组件许可声明
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check

# 运行全量自动化 E2E 验证套件
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# 运行量化性能探针
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000

# 构建发布版可执行程序
cargo build --release -p rs-explorer-app
```

## 🤝 参与贡献

热烈欢迎提交 Issue、参与 [GitHub Discussions](https://github.com/showkw/rs-explorer/discussions) 讨论或发起 Pull Request 一起共建！提交前请先阅读[贡献指南](CONTRIBUTING.md)与 [AGENTS.md](AGENTS.md)。发现安全漏洞请通过[安全策略](SECURITY.md)私下报告。

## 🙏 致谢

`rs-explorer` 构建于以下优秀开源项目之上，谨致谢忱：

| 项目 | 用途 |
| --- | --- |
| [GPUI](https://www.gpui.rs/) | GPU 硬件加速原生桌面界面框架（Direct3D 11 / DirectWrite） |
| [windows-rs](https://github.com/microsoft/windows-rs) | 微软官方 Win32 与 COM 接口 Rust 绑定 |
| [notify](https://github.com/notify-rs/notify) | 原生 `ReadDirectoryChangesW` 目录变动监听 |
| [serde](https://serde.rs/) / [serde_json](https://github.com/serde-rs/json) | 配置、可替换皮肤与 7 语外置 JSON 词典序列化 |
| [crossbeam-channel](https://github.com/crossbeam-rs/crossbeam) | 零空转 `Select::ready` 事件驱动异步通道 |
| [pinyin](https://github.com/mozillazg/rust-pinyin) | 中文拼音首字母快速定位与筛选 |

全部 240 个第三方依赖组件及其去重许可证文本见 [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)。

## ⭐ Star 趋势

如果 `rs-explorer` 让你的 Windows 文件管理更快、更顺手，欢迎在 GitHub 上点亮 Star 支持项目发展！

<a href="https://www.star-history.com/#showkw/rs-explorer&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=showkw/rs-explorer&type=Date" alt="rs-explorer 的 Star 数量变化">
  </picture>
</a>

## 📄 许可证

`rs-explorer` 是自由软件，依据 [GNU Affero General Public License](LICENSE) 第 3 版或任何更高版本（`AGPL-3.0-or-later`）发布。

<div align="center">
<br>
<sub>rs-explorer · 原汁原味高性能 Windows 文件资源管理器 · AGPL-3.0-or-later</sub>
</div>
