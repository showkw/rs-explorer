# Architecture

`rs-explorer` 的核心架构目标是：**UI 主线程永不阻塞、高刷满帧、极低内存占用、1:1 原生 Windows 11 体验、自由开源（`AGPL-3.0-or-later`）**。

## 1. 分层边界

```
┌──────────────────────────────────────────────────────────────┐
│                   rs-explorer-app (GPUI)                     │
│  薄渲染壳：MicaAlt 窗口 / 嵌入原生图标 / 虚拟化列表与 8 视图  │
│  全自绘双层右键 / 预览与详细信息窗格 / 高阶搜索面板 / 键鼠隔离│
└───────────────┬──────────────────────────────┬───────────────┘
                │                              │
                ▼                              ▼
┌──────────────────────────────┐  ┌────────────────────────────┐
│       rs-explorer-view       │  │     rs-explorer-shell      │
│  纯 Rust 无 UI 状态机：       │  │  专用 COM STA 后台线程：    │
│  多标签 / 主文件夹·此电脑·    │  │  IContextMenu + 64位图标   │
│  网络·Linux / 导航与历史      │  │  异步 IconWorker / 回收站  │
│  8 视图 / 过滤排序 / 多选     │  │  剪贴板 / 打开方式 / ZIP   │
└───────────────┬──────────────┘  └────────────────────────────┘
                │
                ▼
┌──────────────────────────────────────────────────────────────┐
│                      rs-explorer-core                        │
│  FindFirstFileExW(LARGE_FETCH) 流式枚举 / 代际取消加载器      │
│  7 语外置 JSON i18n / 原生 Windows 配置·快速访问·库·WSL 继承 │
│  异步文件传输引擎 / ZIP·TAR 零解压穿透 / 代码高亮与 EXIF 解析  │
│  ReadDirectoryChangesW 监听 / 自然排序 / 拼音 / 原子配置      │
│  可替换 JSON 皮肤 / 四层极速搜索（MFT + IPC + 3-Gram + 并行） │
└──────────────────────────────────────────────────────────────┘
```

### 为什么把 `rs-explorer-view` 与 GPUI 彻底解耦？

- 所有交互逻辑（多标签生命周期、前进/后退历史栈、虚拟位置 `Home`/`ThisPc`/`Network`/`Linux`、自然排序、中文拼音首字母与 `ext:`/`kind:`/`size:` 筛选、Shift 范围多选、Ctrl 切换多选、重命名合法性校验、面包屑路径解析）都是纯同步状态机。
- 无需启动 GPU 或 Windows 窗口即可在 2 秒内运行 `cargo t` 全部核心单测，大幅降低回归风险与编译迭代时间。

## 2. 永不卡死（Never Freeze）四大机制

1. **按标签隔离的代际取消流式加载（Per-Tab Generation-Tagged Streaming Loader）**
   - 目录加载器、左侧多级目录树异步展开（`LoadCommand::LoadTreeChildren`）与深度搜索引擎共享全进程唯一单调递增发号器（`next_request_id()`），并按 `tab_id` 独立维护活跃代际，杜绝多标签互取消及跨引擎代际碰撞。
   - 后台线程使用 `FindFirstFileExW`（`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`，对正/反斜杠规范化后支持 `\\?\` 超长路径）流式分批投递；配置原子写入、皮肤扫描、预览文本读取及 `DirectoryWatcher` 尾防抖（trailing-edge debounce）全部在后台执行，主线程零磁盘 I/O。
2. **COM STA 隔离工作线程**
   - Windows Shell API（`IContextMenu`、`IFileOperation` + `IFileOperationProgressSink`、`ICustomDestinationList` 任务栏 Jump List、`ShellExecuteExW`、`SHOpenWithDialog`、剪贴板 `CF_HDROP`）强依赖 STA 套间且可能被第三方不良扩展阻塞。
   - `rs-explorer-shell` 在独立 STA 线程异步处理 Shell 命令并通过事件通道回传结果（含 Windows 11 现代 `IExplorerCommand` 严格 `{GUID}` 校验调用、原生 COM OLE `IDropTarget`/`IDataObject`/`IDropSource` 双向与跨窗口精确定位拖放、回收站 `$R` 捕获与原子非覆盖 `MoveFileExW(0)` `Ctrl+Z` 还原、独立 `showkw.rs-explorer.Desktop` `AppUserModelID` 任务栏 Jump List、`SHGetPropertyStoreForWindow` 7 语任务栏应用身份以及 `Shell_NotifyIconW` 原生系统托盘常驻宿主）；`menu_bitmap.rs` 使用无符号 `usize` 校验 64 位 GDI `HBITMAP`、兼容 `MIIM_CHECKMARKS` 与 `HBMMENU_CALLBACK` DIB 绘制，彻底杜绝半数系统菜单图标丢失；应用启动时通过 `apply_embedded_window_icon` 与 `apply_window_taskbar_identity` 同步窗口与任务栏大/小图标及本地化名称，并在 `on_window_should_close` 清理窗口属性防泄漏。
   - **独立 `shellguard` 进程级沙箱**：`crates/rs-explorer-shell/src/shellguard/` 以 `current_exe --shellguard` 独立子进程隔离第三方 Shell 缩略图解码（8 MiB 二进制帧协议、4s 超时强杀、连续崩溃熔断与干净退出回收），防止缺陷编解码器拖垮主界面。
3. **无 `panic = "abort"` 容错策略**
   - Release 构建显式保留 `panic = "unwind"`，确保单个后台 I/O 或解析线程异常不会导致整个资源管理器闪退。
4. **原子配置持久化**
   - 写入配置时先落盘到 `.tmp` 文件并 `sync_all()`，保留上一份完好配置为 `.bak`，再执行原子替换，杜绝系统异常断电或蓝屏后配置被清空；所有配置字段带 `#[serde(default)]` 保障升级向后兼容。

## 3. 渲染、多语言、可替换皮肤与性能基线

- **虚拟化列表、拉框多选、原生分组、Quick Look 与高 DPI 图标管线**：详细信息视图采用 GPUI `uniform_list`（拆分为 `file_list/{mod.rs, row.rs, quick_look.rs}`），支持原汁原味 Windows 11 **分组依据（Group By）**（`rs-explorer-view/src/grouping.rs`，本地日历分段与折叠）、**`Space` Quick Look** 居中快速预览浮层、基于 GPUI 真实视口/滚动偏移几何的**全视图鼠标空白处拉框多选**（`explorer_ops/marquee_ops.rs`，支持 `Ctrl` 反选与滚屏防越界）、WinUI 3 表头全选/半选与行悬停独立复选框、非通栏 4 列命中区与 `Ctrl+X` 剪切半透明状态；核心枚举与排序引入预小写 ASCII 自然排序快路径、零 `Path::join` 路径拼接与 `memchr` SIMD 匹配（`System32` 9.80 ms，10 万项排序 156.8 ms / 拼音筛选 19.5 ms）；`icon_grid.rs` 为「列表」视图实现真正的纵向多列流式布局并支持 `Ctrl+滚轮` 缩放；`IconWorker` 大图标采用 `SHGetImageList(SHIL_JUMBO)` 256→128 2×2 Alpha 加权降采样与 1px 透明防采样边界；`device_watch.rs` 以零轮询隐藏窗监听 `WM_DEVICECHANGE` 实现 U 盘与网络驱动器热插拔即时刷新；`shell_ext.rs` 在 COM STA 线程解析 `.lnk` 目标目录，点击文件夹快捷方式直接在 `rs-explorer` 内跳转而不拉起 `explorer.exe`。
- **独立双栏设置/关于页、标签拖拽与窗口几何持久化**：顶部标题栏支持多标签左键拖拽平滑排序，窗口控制按钮紧靠左侧提供快捷皮肤选择与浅/深色切换，窗口位置/尺寸/最大化状态经多显示器可见性校验后原子持久化；命令栏并列呈现「新建 ⌄」（除原生 5 项外，后台只读读取 Windows `ShellNew` 注册表扩展类型，拒绝 `Command` 注入，创建后自动原地重命名）、「排序 ⌄」「查看 ⌄」「选项 ⌄」（含唤起 Windows 原生文件夹选项）与右侧独立「设置」按钮（`Ctrl+,`），以 `TabLocation::Settings` 独立标签页承载参考 Argus 风格的双栏设置与关于页面，并支持免重启 7 语即时切换。
- **纯 Rust 零解压 `.zip`/`.tar` 直浏览、内置异步文件传输与地址栏自动补全**：`crates/rs-explorer-core/src/archive_fs/{mod.rs, tar.rs}` 仅读取 ZIP/ZIP64 中央目录与 POSIX USTAR / GNU LongName / PAX TAR 文件头（零解压列出嵌套目录并阻断 Zip-Slip/Tar-Slip，支持纯 Rust 零外部进程单文件提取）；`crates/rs-explorer-core/src/transfer/` 提供独立后台线程异步复制/移动引擎（同卷原子 `MoveFileExW` 快路径、原生 `CopyFileExW` 临时文件原子落盘完整保留 NTFS ADS/属性/时间戳、显式迭代栈免疫超深目录栈溢出、源/目标 `FileIdentity` 防覆盖保护、协同 `Condvar` 暂停/继续、取消清理、循环子目录与软链防护、交互式替换/跳过/保留两者冲突解决），经右下角非阻塞 `transfer_panel.rs` 浮窗展示实时 MB/s 速度曲线；`crates/rs-explorer-core/src/preview/` 提供 20+ 语言纯 Rust 语法高亮（后台线程预计算缓存）与 JPEG APP1 EXIF 相机元数据解析；`crates/rs-explorer-core/src/win_profile/libraries.rs` 只读继承原生 Windows `*.library-ms` 库与 `%USERPROFILE%\Links\*.lnk` 收藏夹；详细信息视图支持右键列头自定义显示「创建日期（零额外系统调用 `ftCreationTime`）」「属性」列。
- **全自绘双层 Windows 11 右键菜单与单真源几何（`menu_geom.rs`）**：覆盖普通文件/目录、目录空白处、「此电脑」（含映射/断开网络驱动器与 `::{20D04FE0-...}` 系统扩展）与各磁盘（含 BitLocker/Defender/7-Zip/格式化等完整 `IContextMenu`）；第一层 0ms 瞬开，「显示更多选项」在 GPUI 浮层内完整渲染所有真实图标与像素级对齐级联子菜单，强制保留上下安全边距避免触底裁切。
- **原样继承用户原生 Windows 配置与痕迹 + 外置 7 语 JSON 词典**：只读查询 `HKCU\...\Explorer\Advanced`（含 `Hidden`、`ShowSuperHidden` 与 `NavPaneExpandToCurrentFolder`）、Windows Shell `Quick Access`、`Recent`、OneDrive、WSL `Lxss` 注册表、`desktop.ini` 本地化目录名与自定义文件夹图标、零开销 OneDrive 云端同步属性位徽标（`CloudOnly`/`LocallyAvailable`/`AlwaysPinned`），以及本地有界 128 目录的独立视图/排序/分组记忆；全部界面文案统一存放在 `crates/rs-explorer-core/locales/*.json`（7 种语言，经 `OnceLock` 零每帧分配加载），按 `GetUserDefaultUILanguage` / `RS_EXPLORER_LANG` 自动切换。
- **键盘上下文隔离**：所有列表快捷键绑定于 `Explorer && !TextField`，保证搜索框、地址栏与原地重命名输入框完全不受列表快捷键劫持。
- **四层极速搜索架构（Everything + Flow Launcher 融合，零 UAC 零外部依赖）**：
  1. **L1 NTFS `$MFT` + USN Journal**（`search_mft.rs`）：有卷读取权限时支持整盘与任意子目录增量检索。
  2. **L2 Everything IPC**（`search/everything.rs`）：本机已运行 Everything 时零提权 `WM_COPYDATA` (`EVERYTHING_IPC_QUERY2`) 直连；未安装时 0.01ms 无感跳过。
  3. **L3 纯 Rust 单区 UTF-8 扁平池 + 3-Gram 倒排索引**（`search/instant_index.rs` + `index_io.rs`）：单盘严格上限 25 万用户/应用项（跳过 `WinSxS`/浏览器缓存防内存与磁盘膨胀，单盘快照约 10 MB 且**优先存放在非 C 盘固定卷隐藏目录** `<Drive>:\.rs-explorer-cache-<sid>\indexes\`，仅单盘主机回退 `%LOCALAPPDATA%`，支持 `RS_EXPLORER_INDEX_DIR` 覆盖，进程内多窗口经 `OnceLock<Mutex<EngineState>>` 零冗余共享最多 8 盘 / 60 万项内存 LRU），整盘与「全部磁盘」按盘混合命中（热盘 `< 20 ms` 瞬出，冷盘并行扫完自动落盘 `drive_<X>_v2.bin`），叠加 Flow Launcher 模糊首字母相关性打分。
  4. **L4 2–4 线程 `THREAD_PRIORITY_BELOW_NORMAL` 零分配优先级扫描**（`search/walker.rs` + `walker_scan.rs`）：无 `desktop.ini` I/O，ASCII 栈小写匹配零堆分配，整盘冷扫跳过深层缓存子树，**首条命中 0ms 立即推送**，提供实时命中数、可读 `ms`/`s` 耗时、可点击「停止」按钮与按需折叠的 `? 语法` 帮助栏。
- **高阶搜索查询面板与原生输入体验**：`search_ui/mod.rs` 提供零显存额外占用的极薄纯平查询工作室面板（`Ctrl+Shift+F`/`Ctrl+K`），支持范围切换、模糊/路径/大小写/正则开关、一键类型/大小/时间标签及 `Ctrl+Enter` 直达父目录；`input/mod.rs` 支持鼠标左键拖选、双击选词、三击全选、失焦自动保存重命名（空/仅剩扩展名还原默认名）及地址栏直开网址、`shell:`/`ms-settings:` 与系统工具命令。
- **纯 Rust 多格式归档穿透、媒体元数据、单实例 IPC、ShellBags、高对比度与手动更新器**：`crates/rs-explorer-core/src/archive_fs/` 支持 `.zip`/`.tar` 纯 Rust 与 `.7z`/`.tar.gz`/`.tgz`/`.tar.xz`/`.tar.zst`/`.rar` 系统 `bsdtar` 零解压直浏览及安全单成员提取；`crates/rs-explorer-core/src/preview/` 提供 20+ 语言语法高亮、JPEG EXIF 与 ≤256 KiB 有界 I/O 的 WAV/FLAC/MP3/MP4 媒体元数据解析；`crates/rs-explorer-core/src/ipc/` 提供 SID+Session 隔离 Named Pipe 单实例选主与零 UAC 可逆 HKCU 文件夹接管；`crates/rs-explorer-core/src/win_profile/shellbags.rs` 只读解析 Windows `BagMRU`/`0xBEEF0004` 视图记录；`crates/rs-explorer-core/src/skin/high_contrast.rs` 自动感知系统高对比度无障碍主题（WCAG ≥ 4.5:1）；`crates/rs-explorer-core/src/updater/` 提供严格按需、零遥测的 GitHub Releases 更新检查（WinHTTP TLS 1.2+ + SemVer 防回退 + 官方仓库 URL 校验）。
- **四层自动化安全验证、全历史缺陷防回归与性能门禁**：CI 工作流（`.github/workflows/{ci.yml, security-sast.yml}`）与本地统一安全套件（`scripts/security-suite.ps1`）形成完整四层防线：① 静态规则与 SAST（`scripts/check-redteam-rules.ps1`、`.semgrep/rs-explorer-security.yml` 与 Windows CodeQL Rust）；② Rust 内存与 `unsafe` 边界验证（`scripts/check-unsafe-inventory.ps1` 锁定 `rs-explorer-view`/`rs-explorer-app`/`bench-probe` 与全部纯解析模块 0 `unsafe`、Linux `Miri` 纯 Rust UB 校验及 `crates/rs-explorer-core/src/verify/mod.rs` 中的 5 项 `Kani` 形式化边界证明）；③ 独立 Windows 原生 **LibAFL** 覆盖引导 Fuzzer（`fuzz/`，覆盖路径消毒、搜索查询、皮肤/ShellBags 与 EXIF/媒体/归档解析）；④ 隔离红队对抗样本与 DLL 搜索顺序劫持实测（`e2e_redteam_gates.rs` + `e2e_redteam_corpus.rs` 覆盖 >310 字符 `\\?\` 超长路径、NTFS ADS、Shell 元字符、NTFS Junction 闭环与 `EnumProcessModules` 零诱饵 DLL 断言，并配套 Sysinternals Procmon CSV 自动分析脚本 `scripts/procmon/analyze-procmon-csv.ps1`）。同时运行 `scripts/ci-perf-gate.ps1` 与 `e2e_regression_gates.rs`/`e2e_platform_gates.rs`（15 项全历史回归断言）。
