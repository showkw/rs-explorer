# 更新日志（Changelog）

[English](../../CHANGELOG.md) · **简体中文**

本文件记录 `rs-explorer` 所有重要变更。格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [1.0.0] - 2027-01-02

`rs-explorer` 面向 Windows 10 22H2 与 Windows 11（`x64` / `ARM64`）的首个正式生产版本。后续版本严格遵守语义化版本 2.0.0：Bug 修复合并发布累加第三位（`1.0.x`）、大功能更新累加第二位（`1.x.0`）、架构重构与破坏性更新累加第一位（`x.0.0`）。

### 新增（v1.0.0 正式发布亮点）
- **Windows 全形态多架构安装包（`x64` 与 `ARM64`）**：每个正式版本同时提供 4 种原生 Windows 分发形态——Inno Setup 6 安装向导（`-setup.exe`）、WiX Toolset v5 原生安装程序（`.msi`）、免安装单文件绿色版（`-portable.exe`）与完整便携压缩包（`-portable.zip`），全部附带交叉核验后的统一 `SHA256SUMS.txt`（由 `scripts/package-windows.ps1`、`scripts/install-packaging-tools.ps1` 固定 SHA-256 + Authenticode 校验的 WiX `5.0.2` / Inno Setup `6.7.4` 以及 `.github/workflows/signing.yml` 两阶段内外层代码签名流水线驱动）。
- **零新增依赖纯 Rust SHA-256 远程 OTA 在线更新引擎**：内置工业级应用内更新链路（`crates/rs-explorer-core/src/updater/{sha256,winhttp,winhttp_url,ota,ota_fs,ota_apply}.rs`、`actions/{ota_ops,ota_bar}.rs`）：
  - 纯 Rust FIPS 180-4 流式 SHA-256 与恒定时间比对（`ct_eq_hex`），WinHTTP TLS 1.2+ 禁用自动跳转并逐跳强制校验官方 GitHub CDN 域名白名单（`ALLOWED_DOWNLOAD_HOSTS`）。
  - 强制 SemVer 2.0.0 防降级、跨版本资产与 `SHA256SUMS.txt` 标签精确绑定、`SHGetKnownFolderPath(FOLDERID_LocalAppData)` 私有受保护 DACL 暂存目录、句柄锁定零 TOCTOU 执行前重哈希（`FILE_SHARE_READ`、`nNumberOfLinks == 1`、`FILE_FLAG_OPEN_REPARSE_POINT` 与 NTFS `FileIdentity`）以及跨进程安装互斥锁。
  - 基于隔离注册表标记（`HKCU\Software\rs-explorer\Install\{Msi,Setup}`）自动识别当前运行形态：安装版调用静默 Inno Setup（`/OTA_RELAUNCH`）或 `System32\msiexec.exe /passive OTA_RELAUNCH=1` 升级并自动重启；便携版通过零脚本原子 NTFS `MoveFileExW` 热替换 + 失败显式回滚保护 + `--post-ota-wait=<pid>:<creation_ft>` 身份核验交接完成平滑升级。
  - 设置页「常规与启动」提供「启动时自动检查更新」开关（启动 4 秒后静默检查一次，零遥测，支持取消下载、跳过此版本及关于页完整控制）。
- **无干扰 GitHub 点亮 Star 通知栏**：在第 3 次交互式启动后于状态栏上方展示极简 1 行 Fluent 轻提示条（绝不弹窗、绝不抢焦点、不与更新条叠层、设置页与自动化测试自动静默），提供「前往点亮 Star」（跳转仓库并永久隐藏 + 感谢提示）、「稍后再说」（延后 15 次启动）、「不再提示」及关于页快捷点亮入口；全 7 语外置 JSON 词典同步扩充至 **397 项一致词条**，并沉淀为永久红队与 E2E 防回归门禁。

### 变更（Changed）
- **自由软件协议**：切换至 **GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）**，开放社区 Pull Request 与 GitHub Discussions，并集成自动化 `THIRD-PARTY-NOTICES.txt` 生成与校验（`scripts/notices.ps1`）。
- **CI/CD 与开源治理**：补齐固定 40 位 Commit SHA 的全套 GitHub Actions 工作流（`Check`、`Package` x64 & ARM64、`Release`、`Code Signing`（SignPath.io）、`Nightly`、`Comment Guard`、`Issue & PR Triage`），新增 `deny.toml`（`cargo-deny`）、`.rust-version`、[隐私政策](PRIVACY.md)、[代码签名策略](CODE_SIGNING.md)、[更新说明](guide/settings/updates.md)、[CI/CD 代理规范](GITHUB_AGENTS.md) 与英文主版 + 完整中文镜像文档体系。
- **7 语外置 JSON 词典**：将全部界面文案迁出 Rust 源码，统一存放在 `crates/rs-explorer-core/locales/{en-US,zh-CN,zh-TW,ja-JP,ko-KR,de-DE,ru-RU}.json`，由 CI `scripts/check-locales.ps1` 强制校验键一致性。

### 安全加固（Security）
- **红队 6 项漏洞加固与四层自动化 SAST 纵深防线**：
  - **终端启动命令注入防护（高危）**：移除 `open_in_terminal` 中易受 PowerShell 弯引号（`U+2018`–`U+201B`）与 `$()` 逃逸的字符串拼接，改为纯 `Command::current_dir(dir)` + `-NoExit`（`worker/terminal.rs`），并在目录名含 `;` 或控制字符时自动绕开 `wt.exe` 阻断子命令注入。
  - **归档解压与压缩纵深防护（高危）**：统一 `rs-explorer-shell/src/archive.rs` 与 `worker/archive_dotnet.rs` 防护——使用 `%SystemRoot%\System32\tar.exe` 绝对路径、`escape_bsdtar_glob` 通配符转义、`--no-same-owner --no-same-permissions`、60 秒有界超时强杀、`.NET` 回退前清空目标目录防脏目录软链逃逸、解压后校验（2 GiB / 20 万项 / 零重解析点）以及压缩时迭代栈遍历跳过重解析点。
  - **非 C 盘索引缓存按用户 SID 隔离（高危）**：将非 C 盘 3-Gram 索引快照隔离至 `<Drive>:\.rs-explorer-cache\<sid_hash_16>\indexes\` 并设置非继承 `SYSTEM` + 当前用户 SID DACL，失败时 Fail-Closed 回退至 `%LOCALAPPDATA%\rs-explorer\indexes\`，配合 `CREATE_NEW | FILE_FLAG_OPEN_REPARSE_POINT` 临时写、句柄属主 SID 校验与 `drive_<X>_v2.bin` 卷标强绑定。
  - **单实例 Named Pipe 双向鉴权（中危）**：为 `CreateNamedPipeW` 配置受保护当前用户 SDDL DACL，客户端启用 `SECURITY_SQOS_PRESENT | SECURITY_ANONYMOUS` 防模拟并在 `WriteFile` 前校验服务端 PID（Fail-Closed）。
  - **System32 绝对路径解析与 Applet CWD 劫持防护（中危）**：所有 `rundll32.exe`/`powershell.exe`/`tar.exe`/`wt.exe` 改为 `%SystemRoot%\System32` 绝对解析，地址栏系统工具（`control`/`notepad`/`*.msc` 等）统一走 `ShellRequest::OpenApplet` 且 `lpDirectory = None`。
  - **Everything IPC 边界与发送方校验（低危）**：在 `reply_wnd_proc` 强制实施 32 MiB 上限与目标 HWND/PID 校验。
  - **四层 CI/本地自动化安全套件**：新增 6 门禁红队单测 `e2e_redteam_gates.rs`、隔离红队对抗语料与 `EnumProcessModules` DLL 劫持检测 `e2e_redteam_corpus.rs`、Windows 原生 **LibAFL** 模糊测试工程（`fuzz/`）、5 项 **Kani** 形式化证明与 **Miri** UB 校验（`verify/mod.rs`）、`unsafe` 热点零边界门禁（`scripts/check-unsafe-inventory.ps1`）、Semgrep 规则集 `.semgrep/rs-explorer-security.yml`、离线规则校验 `scripts/check-redteam-rules.ps1`、Sysinternals Procmon 日志分析脚本 `scripts/procmon/analyze-procmon-csv.ps1`、统一安全套件 `scripts/security-suite.ps1` 及 `.github/workflows/security-sast.yml`。

### 新增（Added）
- **内置皮肤名称 7 语实时本地化**：将全部内置皮肤（`Windows 11 原生`、`清爽纯色 (远程优化)`、`深海晴空` 以及系统 `Windows 高对比度 (深色/浅色)`）显示名外置至全部 7 语 JSON 词典（380 项一致词条），通过 `ThemeSkin::display_name()` / `display_name_for()` 在设置页、标题栏换肤浮层与切换提示中随语言免重启即时切换，同时原样保留第三方或用户自定义的 JSON 皮肤名称，并固化为永久 E2E 回归门禁 Gate 11（`e2e_regression_gates.rs`）。
- **剪切粘贴自动消费剪贴板与实时粘贴门控**：剪切并异步移动完成后，经基于 `GetClipboardSequenceNumber()` 防竞态校验的 `ClearClipboardIfUnchanged` 原子清空系统 `CF_HDROP` 剪贴板（绝不误清传输期间用户新复制的内容）；同步为顶部工具栏「粘贴」按钮与空白处右键快捷粘贴栏接入实时 `CF_HDROP` 可用性检测（无文件可贴时自动置灰/隐藏并保持右键零跳动高度），外部清空或改写剪贴板时自动恢复已剪切项半透明状态，并沉淀为永久 E2E 门禁 Gate 12（`e2e_platform_gates.rs`）。
- **零跳动右键菜单、沙箱隔离图标视图实时缩略图与英文主版 + 全套简体中文双语文档**：
  - **零跳动 Layer-1 右键菜单（`0.0px` 绝不移位）**：首帧按预留高度计算并锁定 `(left, top)` 锚点（`compute_locked_menu_geometry`），叠加按目标类型缓存的 `PromotedMenuCache`（`views/context_menu/cache.rs`、`menu_ops.rs`），第 2 次起以完整终态高度与真实图标瞬开且无缝衔接提前点击，彻底根治异步扩展到达后向上顶起菜单导致误点的原生顽疾。
  - **沙箱隔离图片/视频/PDF 图标视图实时缩略图**：在 `shellguard/thumb_worker.rs` 新增独立 `--shellguard` 隔离异步缩略图工作线程（64 项可视优先队列 + 切目录瞬间代际取消），经 `IconKey::Thumbnail` 接入 `IconCache`（256 项有界 GPU 缓存）与 `icon_grid.rs`（全视图 `ObjectFit::Contain` 原比例渲染），并沉淀 E2E Gate 10 永久防回归门禁。
  - **英文主版 + 全仓完整简体中文文档镜像**：根目录 `README.md` 升级为英文主版并嵌入通过质检的暗色性能基准与架构图（`docs/assets/`），全仓全部 14 份文档（含 `CHANGELOG`、`ARCHITECTURE`、`ROADMAP`、`AGENTS`、`CONTRIBUTING`、`SECURITY`、`PRIVACY`、`BUILD`、`THEMING`、`CODE_SIGNING`、`updates`、`Procmon` 等）均配备完整简体中文镜像（`docs/zh-CN/` 与 `docs/i18n/README.zh-CN.md`），关于页文档链接自动按当前界面语言跳转到对应中文或英文版。
- **7 语任务栏应用身份、系统托盘常驻、免 UAC 开机自启、小白搜索技巧与全视图跨窗口原生 OLE 拖放**：
  - **7 语任务栏身份与嵌入 PE `VERSIONINFO`**：全 7 语词典同步至 375 项并新增 `app_display_name`（`RS 文件资源管理器` / `RS File Explorer` 等）；在 `app.rc`/`build.rs` 经 `rc.exe /c65001` 嵌入 7 语 UTF-8 PE 版本资源；在后台 `ShellWorker` COM STA 线程通过 `SHGetPropertyStoreForWindow` 异步写入 `PKEY_AppUserModel_*`（防 `@` 间接字符串注入），窗口关闭时 `VT_EMPTY` 清理防泄漏，切换语言时实时热同步兄弟窗口、Jump List 与系统托盘。
  - **Windows 11 原生系统托盘常驻与免 UAC 开机自启**：新增 `SystemTrayHost`（`worker/tray/`，`Shell_NotifyIconW`、`TaskbarCreated` 自恢复、7 语右键菜单与非阻塞销毁），结合 GPUI `QuitMode::Explicit` 关闭末窗后释放显存并 `< 15 ms` 秒开（`RS_EXPLORER_NO_IPC=1` / `--separate-process` 自动禁用）；新增零 UAC 当前用户 `HKCU\...\Run\RSExplorer` 开机自启管理（`ipc/autostart.rs`，支持 `--background` 静默托盘启动、完整路径属主校验、严格 FIFO 写队列与设置页双开关）。
  - **全视图文件/文件夹与跨窗口原生 COM OLE 拖放**：在详细信息、列表、图标网格/平铺/内容视图接入 6px 阈值 `DoDragDrop` 多选拖出，配合被动帧级 `DropZoneCollector`（`actions/dnd_zones.rs`）与 `ExplorerDropTarget`（`ole_dnd/drop_zones.rs`）精准投递至子文件夹、侧栏快速访问/OneDrive/驱动器/展开树节点、面包屑父目录、其他标签页、跨窗口及外部程序，支持同卷移动/跨卷复制默认规则、fail-closed `canonicalize` 自拖循环防护与异步 OLE RAII 兜底。
  - **纯本地化关于/设置页与小白一键「搜索技巧」**：彻底清除关于、设置与状态栏残留英文硬编码；将搜索栏生涩语法串升级为可展开的 5 项白话一键技巧胶囊与拼音提示；修复 Linux Miri 路径分隔符夹具与 Kani 30 分钟超时，并新增 E2E Gate 09 永久回归门禁。
- **单进程多窗口主宿主、回收站 `Ctrl+Z`/`Ctrl+Y` 还原、任务栏 Jump List、多盘极速搜索与 102 组快捷键全量验证**：
  - **单进程多窗口架构（对齐原生 `explorer.exe`）**：将 Named Pipe IPC 提升至应用级 `WindowHostGlobal`，任务栏中键/`Shift+点击`/`Ctrl+N`/右键新窗口/标签拖出均 `< 15 ms` 阶梯新开独立顶层窗口并零冗余共享全进程内存搜索索引，保留 `--separate-process` 独立进程选项。
  - **真实回收站 `Ctrl+Z` 撤销与 `Ctrl+Y` 重做**：升级 `ShellRequest::Delete` 为 COM `IFileOperation` + `IFileOperationProgressSink::PostDeleteItem` 精确捕获 `$R` 路径，`Ctrl+Z` 经原子非覆盖 `MoveFileExW(0)` 原路还原并清理 `$I` 元数据、通知 Shell，支持 `FileIdentity` 校验 `Ctrl+Y` 重做。
  - **Windows 11 原生任务栏 Jump List**：在独立 `showkw.rs-explorer.Desktop` `AppUserModelID` 下异步同步「已固定」与「常用」目录（带真实系统图标与防参数注入转义）。
  - **多盘全盘搜索提速与 77 动作 / 102 组快捷键全量单测**：内存索引 LRU 扩展至最多 8 盘 / 60 万项，整盘与全部磁盘采用按盘混合热/冷执行并自动落盘每个冷盘 `drive_<X>_v2.bin`，新增实时命中数、可读 `ms`/`s` 耗时、可点击「停止」按钮与 `shortcut_tests.rs` / `shortcut_table.rs` 全量快捷键自动化验证。
- **100% 原生 Win11 快捷键、身份校验撤销栈、单实例 IPC、OLE 拖放接收、ShellBags、多格式归档、媒体元数据、`shellguard` 沙箱、高对比度无障碍与零遥测手动更新器（里程碑 G–J）**：
  - 全 8 视图快捷键、二维方向与离散多选、标签跳转、全类型撤销重做、SID+Session 隔离 Named Pipe 单实例、零 UAC 可逆文件夹接管、窗口级 `IDropTarget` 拖放接收、只读 `BagMRU` ShellBags 导入、Win11 现代 `IExplorerCommand` 扩展直出、`.7z`/`.tar.gz`/`.tar.xz`/`.tar.zst`/`.rar` 零解压直览、纯 Rust WAV/FLAC/MP3/MP4 媒体元数据、`--shellguard` 缩略图独立进程沙箱、系统高对比度 WCAG ≥ 4.5:1 自适应皮肤、WinHTTP TLS 1.2+ 手动 GitHub Releases 更新检查与 `ci-perf-gate.ps1` / `e2e_regression_gates.rs` 永久防回归门禁。
- **内置异步文件传输引擎、20+ 语言语法高亮、JPEG EXIF、原生 Windows 库、`.tar` 直览与自定义列**：
  - 独立后台线程异步复制/移动引擎（同卷原子 `MoveFileExW`、原生 `CopyFileExW` 临时文件原子落盘保留 NTFS ADS 与时间戳、迭代栈防深层溢出、暂停/继续、取消零残留、交互冲突解决与右下角实时 MB/s 速度曲线）；纯 Rust 20+ 语言语法高亮、JPEG EXIF 相机元数据、原生 `*.library-ms` 库与 `Links\*.lnk` 只读继承、`.tar` 零解压直览、右键列头切换「创建日期」「属性」列，以及关于页自定义 Logo、图标网格对齐与 `此电脑.lnk` 应用内直达修复。
- **`desktop.ini` 自定义文件夹图标、零开销 OneDrive 同步徽标、每目录独立视图记忆、搜索历史与图片分辨率解析**。
- **全视图鼠标拉框多选、动态 `ShellNew` 新建菜单、侧栏自动展开到当前目录、标签拖拽重排与窗口几何持久化**。
- **纯 Rust 零解压 `.zip` 穿透浏览、地址栏实时路径自动补全与启动恢复多标签会话**。
- **原生 Windows 11 分组依据（Group By）、`Space` Quick Look 居中快速预览与热路径 SIMD 性能优化**（`System32` **9.80 ms**、10 万项自然排序 **156.8 ms**、10 万项拼音筛选 **19.5 ms**、3-Gram 热搜 **0.35 ms**）。
- **Argus 风格独立双栏设置/关于标签页、标题栏快捷换肤与浅/深色按钮、顶栏独立「选项 ⌄」菜单**。
- **`SHIL_JUMBO` 128px 高 DPI 图标、真正纵向多列「列表」视图、WinUI 3 项目复选框、「此电脑」与磁盘专属右键菜单、面包屑 `>` 下拉、`WM_DEVICECHANGE` 热插拔监听**。
- **四层 Everything + Flow Launcher 极速搜索引擎与高阶查询面板**（NTFS `$MFT` + USN / Everything IPC / 25 万项 3-Gram 扁平内存池优先落盘非 C 盘 / 2–4 线程低优先级流式首条 4 ms 直推）。
- **原生文本选区与失焦提交、地址栏直开网址/`shell:`/系统工具、多分辨率自定义 `.ico` 图标、Windows 11 全侧边栏（图库/OneDrive/快速访问/此电脑/网络/WSL）、双层 Fluent 右键菜单、可调宽预览/详细信息窗格与 Markdown 渲染**。

### 修复（Fixed）
- **Codex 3 轮防御性并发与 UI 零阻塞加固**：清除全部残留 UI 线程磁盘/注册表探测；加固 ZIP64 偏移溢出校验与损坏压缩包显式报错；修复会话恢复重复加载、`List` 横向虚拟化与分组键盘导航、图标网格与拉框多选几何单真源、`.lnk` 按标签隔离导航、`CalendarBounds` DST 安全本地月份分组与 12 字节 BMP 头尺寸解析。
- 修复点击 `.lnk` 文件夹快捷方式误拉起系统 `explorer.exe`、超大图标上方 1px 黑线、列表与小图标重合、复选框字形错位、快速访问混入 `.zip` 流对象、原地重命名图标错位、64 位 GDI `HBITMAP` 符号扩展丢图标、扩展菜单触底裁切、非通栏空白右键、搜索框键盘劫持、`$` 开头目录排序与正斜杠长路径通配符等问题。
