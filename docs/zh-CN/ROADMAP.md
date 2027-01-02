# Roadmap — Windows 11 原生文件资源管理器全量功能核对清单

[English](../../ROADMAP.md) · **简体中文**

`rs-explorer` 的唯一目标是用 **纯 Rust + GPUI + 微软官方 `windows-rs`** 完整重造原汁原味、最强性能、最丝滑、永不卡死、最低资源占用的自由开源 Windows 文件资源管理器（`AGPL-3.0-or-later`）。

本文件维护一份**逐项拆解的 Windows 11 23H2 文件资源管理器全量原生功能清单**，并按清单逐项落地；每一项勾选 `[x]` 均须同步满足 **代码实现 + 文档更新 + 真实单元测试 / E2E 自动化验证**。

> **核心承诺（原样保留用户全部原始配置与使用痕迹）**：`rs-explorer` 必须原样继承、只读呈现并完整保留用户原本在 Windows 文件资源管理器中的全部文件夹配置、手动固定快速访问、收藏夹、最近使用的文件、每目录视图/排序（ShellBags）、`desktop.ini` 自定义名称与图标等所有历史使用痕迹，严禁覆盖、清空或破坏用户原生 Windows 配置。

---

## 〇、原样保留与继承用户 Windows 原生配置及使用痕迹（最高优先级）
- [x] 只读继承 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` 原生偏好（隐藏文件 `Hidden`、受保护系统文件 `ShowSuperHidden`、扩展名显隐 `HideFileExt`、紧凑模式 `UseCompactMode`、默认打开位置 `LaunchTo`）
- [x] 只读原样枚举 Windows 真实「快速访问」固定与常用自定义目录（`shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}`），完整保留用户所有手动固定文件夹（实心图钉图标）与父路径标签
- [x] 只读原样枚举 Windows 真实「最近使用的文件」（`shell:::{22877a6d-37a1-461a-91b0-dbda5aaebc99}`），在「主文件夹」按最近访问排序呈现
- [x] 只读检测用户本地 OneDrive 目录与已安装 WSL Linux 发行版（`HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`，零进程拉起直连 `\\wsl.localhost\<Distro>`）
- [x] 读取并保留每个目录的 `desktop.ini` 自定义显示名称（`LocalizedResourceName` / `SHGFI_DISPLAYNAME`，如 `C:\Users` -> `用户`）与驱动器卷标显示（`本地磁盘 (C:)`）
- [x] 读取并保留目录 `desktop.ini` 自定义文件夹图标（零额外普通目录 I/O，基于 `READONLY`/`SYSTEM` 标记异步加载原生路径图标）与每目录独立视图/排序/分组记忆（本地有界 128 目录持久化，绝不篡改系统 ShellBags）
- [x] 零开销解码 Windows Cloud Files / OneDrive 云端同步状态徽标（直接从 `FindFirstFileExW` 属性位识别仅云端 `☁` / 本地可用 `✓` / 始终保留 `●✓`，0 额外系统调用）
- [x] 只读原样继承 Windows 原生「库 (Libraries)」(`%APPDATA%\Microsoft\Windows\Libraries\*.library-ms` 与注册表 `System.IsPinnedToNameSpaceTree` 显示偏好) 及 `%USERPROFILE%\Links\*.lnk` 原生收藏夹链接
- [x] 只读导入系统原生二进制 ShellBags 注册表视图记录（`BagMRU`/`Bags\*\Shell` 完整解析 `0xBEEF0004` 长文件名与视图模式，设置页一键只读导入且绝不覆盖用户已有配置）

## 一、窗口、标题栏与多标签页 (Window, Titlebar & Tabs)
- [x] 原生 Windows 11 DWM 材质（`MicaAlt` / `Mica` / 纯色）、浅色/深色/跟随系统切换，以及零依赖嵌入原生多分辨率应用图标（`.ico` 资源 + `WM_SETICON` 任务栏/窗口图标）
- [x] 一体化多标签栏：新建标签页（`Ctrl+T` / `+`）、切换（`Ctrl+Tab` / `Ctrl+Shift+Tab`）、中键与 `×` 关闭、关闭最后一个标签自动退出（或启用托盘常驻时转入后台）
- [x] 标准原生窗口控制按钮（最小化/最大化/还原/关闭）、无边框标题栏拖拽区，以及窗口按钮紧靠左侧的快捷皮肤选择与浅/深色主题切换按钮
- [x] 标签页右键菜单（复制标签页、关闭其他标签页、关闭右侧标签页、关闭标签页）、标签页栏左键拖拽平滑重排顺序与可选「启动时恢复上次打开的标签页」会话恢复开关
- [x] 窗口位置、尺寸与最大化状态持久化（含多显示器安全可见性校验，最大化时不覆盖窗口还原几何）
- [x] 标签页垂直拖出分离为独立窗口与标签右键「移至新窗口」
- [ ] 跨窗口拖拽合并标签页
- [x] 单进程多窗口主宿主（1:1 对齐原生 `explorer.exe`：SID+Session 隔离 Named Pipe 原子选主，无参重开/任务栏中键/`Shift+点击`/`Ctrl+N`/右键新窗口/拖出标签页均 `< 15 ms` 秒开独立顶层窗口并共享内存搜索索引，窗口位置阶梯错开 `+28px`，同时保留 `--separate-process` 独立进程选项）与零 UAC 可选、可逆、无侵入的 HKCU 默认文件夹接管（设置页一键切换与崩溃可恢复还原）
- [x] 原生 Windows 11 任务栏右键跳转列表（Jump List）：通过独立 `AppUserModelID` 与 COM `ICustomDestinationList` 在后台 STA 线程自动同步「已固定」与「常用」文件夹（带系统真实图标、防命令行参数注入转义，绝不污染原生 `explorer.exe`）；嵌入 7 语 PE `VERSIONINFO` 并通过 `SHGetPropertyStoreForWindow` 异步绑定 7 语任务栏应用名（「RS 文件资源管理器」/「RS File Explorer」）
- [x] 后台系统托盘常驻与免 UAC 开机自启：原生 Win32 `Shell_NotifyIconW` 托盘图标（`TaskbarCreated` 崩溃自恢复、7 语右键菜单、关闭最后窗口释放显存并 `< 15 ms` 秒开）+ 写入当前用户 `HKCU\...\Run` 的开机自启与 `--background` 静默托盘启动开关
- [x] 全场景原生 Windows COM OLE 文件/文件夹拖放与跨窗口拖拽：支持详细信息/列表/图标全视图 6px 阈值多选拖出（`DoDragDrop` + `CF_HDROP`），并精准投递到子文件夹、侧栏快速访问/驱动器/目录树、面包屑父目录、其他标签页、跨 `rs-explorer` 窗口及外部应用（同卷默认移动、跨卷默认复制、`Ctrl`/`Shift`/`Alt` 修饰键实时切换，fail-closed 严防目录自拖入死循环）

## 二、导航栏、面包屑地址栏与路径解析 (Navigation & Address Bar)
- [x] 后退 / 前进 / 向上（支持 `子目录 -> 父目录 -> 此电脑 -> 主文件夹`）/ 刷新（`F5`）与鼠标侧键 4/5 导航
- [x] 可点击面包屑路径分段与一键进入地址编辑（`Ctrl+L` / `Alt+D`）
- [x] 环境变量展开（`%USERPROFILE%`、`%APPDATA%`）、`~` 与 `file:///` 解码、盘符补全、正反斜杠规范化、相对路径、引号路径、UNC 网络路径，以及鼠标左键拖选/双击选词/三击全选/失焦退回面包屑
- [x] 后退 / 前进历史下拉列表（右键后退/前进按钮展开并跳转）
- [x] 地址栏原生命令与网址直达（`https://`/`www.*`/域名直开浏览器、`shell:`/`ms-settings:`、`cmd`/`wt`/`powershell`/`control`/`taskmgr`/`regedit`/`*.msc`/`*.cpl`，以及直接输入文件路径自动用默认程序打开）
- [x] 面包屑分隔箭头 `>` 点击展开同级/下级子目录菜单（支持此电脑驱动器与异步子目录加载）
- [x] 地址栏输入路径实时自动补全下拉建议（后台零阻塞枚举匹配子目录，支持键盘 `↑`/`↓` 选中与 `Enter`/点击一键跳转）

## 三、左侧导航窗格 (Navigation Pane / Sidebar)
- [x] 顶部「主文件夹」、「图库 (Gallery)」、「OneDrive」入口，以及原样读取用户全部 Windows 真实「快速访问」目录与实心图钉标识
- [x] 「此电脑」可折叠入口、紧凑单行驱动器列表，以及「网络 (Network)」、「Linux (WSL 发行版)」虚拟节点
- [x] 左侧目录树任意层级异步展开/折叠箭头（逐级展开 OneDrive、驱动器与子文件夹，后台线程防阻塞）
- [x] 快速访问在应用内固定/取消固定操作（并安全持久化应用内固定偏好）
- [x] 侧边栏宽度鼠标拖拽调整与持久化
- [x] 可移动设备/U 盘/网络驱动器热插拔（零轮询 `WM_DEVICECHANGE`）实时自动更新
- [x] 左侧导航窗格「展开到当前文件夹」选项（只读继承 Windows 注册表 `NavPaneExpandToCurrentFolder`，导航时后台异步逐级展开父目录树，可在设置页自由切换）
- [ ] 同步回写 Windows 原生 Quick Access 自定义排序元数据

## 四、主文件夹、此电脑与多视图布局 (Home, This PC & View Modes)
- [x] 「主文件夹」默认首页：原样展示用户全部快速访问大图标卡片（32×32 真实 Win32 图标）、真实「最近使用的文件」列表、收藏夹/已共享页签切换与实时筛选
- [x] 「此电脑」独立驱动器视图：真实大图标 + 经典蓝/红告警容量进度条（`可用 X，共 Y`）
- [x] 详细信息视图：非通栏 4 列命中区 + 左侧留白 + 右侧空白右键区、自然排序（`$` 开头置顶、按修改日期严格倒序、遵循本地化名称）、列宽默认比例与鼠标拖拽调宽持久化、窄窗自适应防截断
- [x] 完整 8 种视图模式切换：超大图标 / 大图标 / 中等图标 / 小图标 / 列表（真正纵向多列流式，区别于小图标）/ 详细信息 / 平铺 / 内容视图（含 8 种独立 Fluent 图标与 `SHIL_JUMBO` 128px 高清图标）
- [x] 紧凑视图（Compact View）、原汁原味 WinUI 3 项目复选框（表头全选/半选 + 行悬停/选中独立勾选）、文件扩展名显隐切换
- [x] 原生 Windows 11 **分组依据（Group By）**：支持按名称（含中文拼音首字母分段）/ 修改日期（今天·昨天·本周早些时候·上周·本月·上月·今年·更早）/ 类型 / 大小（7 档原生容量分段）分组，虚拟化列表内可点击折叠/展开
- [x] 详细信息视图右键列头动态开关可选列（创建日期 `ftCreationTime` 零额外系统调用 + 排序、属性 `R H S L`），持续扩展更多媒体元数据列
- [x] 高 DPI 物理像素级 `SHGetImageList(SHIL_JUMBO)` 128×128 图标（含 1px 透明防采样边界与旧图标自动回退）及异步缩略图流水线（`IShellItemImageFactory` 图片/视频/PDF）

## 五、选择、键盘交互与拖放 (Selection, Keyboard & Drag-and-Drop)
- [x] 单击选择、点击空白取消选择、Ctrl 反选、`Shift` 范围连选、全选（`Ctrl+A`）、反选、方向键导航与排序翻转保持焦点
- [x] 中文拼音首字母与英文前缀连续循环快速定位（`Explorer && !TextField` 上下文隔离，绝不拦截输入框按键）
- [x] 原生 Windows 11 100% 快捷键全覆盖（`Ctrl+Shift+1..8`/`Ctrl+Alt+1..8` 全 8 视图、二维方向键与 `Ctrl+方向键`/`Ctrl+Space` 离散多选、`Home`/`End`/`PageUp`/`PageDown`、`Ctrl+1..9`、`Ctrl+PageUp/Down`、`Ctrl+N`/`Ctrl+F4`/`Ctrl+D`、`Ctrl+Shift+C`/`E`/`Enter`、`Shift+F10`/菜单键、`F3`/`F4`/`F6`/`Shift+F6`/`F11`、`Alt+双击`、`Ctrl+=`/`Ctrl+Numpad+` 自动适配列宽，含 7 语分类快捷键页与全量 77 动作 / 102 组快捷键逐项自动化验证套件）
- [x] 鼠标空白处拉框多选（Rubber-band Selection，基于 GPUI 真实视口几何精确支持详细信息/分组/纵向列表/图标网格全部视图、`Ctrl` 增量反选与滚屏防越界）
- [x] 全场景原生 Windows COM OLE 拖放接收与拖出（窗口级 `IDropTarget` 接收 `CF_HDROP` UTF-16 中文路径、非阻塞 `QueryGetData` 悬停、同卷 Optimized Move / 跨卷复制 / `Ctrl`/`Shift`/`Alt` 修饰符反馈、虚拟目录禁放保护、Fluent 悬浮提示条，以及详细信息/列表/图标全视图 6px 阈值多选 `DoDragDrop` 拖出至子文件夹、侧栏、面包屑、标签、跨窗口及外部程序）
- [ ] 拖放悬停自动展开折叠树/切换标签与 7-Zip 虚拟文件拖出
- [x] `Ctrl+滚轮` 平滑切换图标缩放尺寸与 `Ctrl+X` 剪切项目半透明视觉标识

## 六、文件操作、剪贴板与撤销栈 (File Operations, Clipboard & Undo)
- [x] 原生 5 项「新建」菜单（文件夹、快捷方式向导、BMP 图像、文本文档、压缩 ZIP 文件夹）与 `Ctrl+Shift+N`，**新建完成立即自动选中并触发原地重命名**
- [x] 原地 `F2` 重命名（智能仅选不含扩展名的主文件名、完整 IME/UTF-8 边界安全、鼠标拖选与点空白处失焦自动保存、删空/仅剩扩展名自动还原默认名、Windows 非法字符与保留设备名校验、`Tab`/`Shift+Tab` 连续重命名下一项）
- [x] 系统剪贴板 `CF_HDROP` 互通（复制/剪切/粘贴）与「复制文件地址」
- [x] 真实 Windows 回收站删除（`Delete`）与永久删除（`Shift+Delete`）
- [x] 本地全类型操作撤销/重做栈（`Ctrl+Z` / `Ctrl+Y`：重命名、新建安全回收入回收站、复制副本撤销、移动还原，以及**真实 Windows 回收站删除还原**——经 COM `IFileOperationProgressSink` 精确捕获 `$R` 路径、原子非覆盖 `MoveFileExW(0)` 原路还原并清理 `$I` 元数据，基于 `FileIdentity` 预校验与单在途锁严防误删误覆）
- [x] 「新建」菜单动态读取系统 `ShellNew` 注册表扩展类型（后台只读解析 `PostSetup\ShellNew` 与 `HKCR\.ext\ShellNew` 的 `TemplateFile`/`Data`/`NullFile`，拒绝 `Command` 注入，带系统真实扩展名图标且创建后自动触发原地重命名）
- [x] 剪切项目半透明视觉标识（0.46 不透明度）
- [x] 内置高速多线程异步文件传输引擎（独立后台线程零阻塞、同卷原子秒级移动、原生 Win32 `CopyFileExW` 临时文件原子落盘完整保留 NTFS ADS 与属性/时间戳、显式迭代栈免疫深层目录溢出、实时 MB/s 速度曲线、协同暂停/继续、即时取消零残留、交互式冲突解决：替换/跳过/保留两者 + 应用于所有剩余冲突、防循环子目录拷贝）

## 七、右键上下文菜单与系统集成 (Context Menus & Shell Integration)
- [x] 全自绘双层 Windows 11 Fluent 右键菜单：一层瞬开菜单（含快捷图标条、打开/打开方式/以管理员运行/固定到快速访问/收藏/压缩 ZIP/解压缩全部/复制路径/终端/属性，并自动前置多达 7 项常用第三方应用扩展）+「显示更多选项」在 GPUI 自绘浮层中完整渲染所有 Windows `IContextMenu` 扩展、真实 64 位 GDI/DIB 图标、像素级对齐级联子菜单与安全底部边距防裁切
- [x] 顶部原生命令栏：并列「新建 ⌄ / 排序 ⌄ / 查看 ⌄ / 选项 ⌄」下拉菜单（含唤起 Windows 原生文件夹选项与关于入口）、右侧独立「预览」与「设置」（`Ctrl+,`）按钮，以及「此电脑」与各磁盘独立右键菜单（映射/断开网络驱动器、展开/折叠及完整系统扩展「显示更多选项」）
- [x] 默认程序打开、`.lnk` 文件夹快捷方式 COM 解析直达应用内导航（不拉起 `explorer.exe`）、「打开方式 (Open With)」弹窗、「以管理员身份运行」、系统属性弹窗（`Alt+Enter`）、在 Windows Terminal / PowerShell 中打开、在新窗口中打开
- [x] 压缩为 ZIP / 解压缩全部（调用系统内置 `tar.exe` / libarchive，支持中文路径）
- [x] 一层右键菜单直出 Windows 11 现代 MSIX/Appx `IExplorerCommand` 扩展项（严格 `{GUID}` 校验与去重，COM STA 线程安全调用）
- [x] 只读穿透浏览 `.zip` 压缩包如同普通文件夹（纯 Rust 零解压读取 ZIP/ZIP64 中央目录、防 Zip-Slip、双击内部单文件安全提取打开、顶部自动显示「全部解压缩」）
- [x] 扩展只读穿透浏览至 `.tar` / `.7z` / `.tar.gz` / `.tgz` / `.tar.xz` / `.tar.zst` / `.rar` 多格式归档（纯 Rust USTAR/GNU/PAX + 系统内置 `bsdtar`/`libarchive` 零解压读取、防 Tar-Slip/通配符注入与安全单成员提取打开）
- [x] 独立 `shellguard` 沙箱子进程隔离第三方 Shell 缩略图解码（`--shellguard` 二进制帧通信、超时强杀、连续崩溃熔断与干净退出回收）
- [ ] 扩展 `shellguard` 隔离高危第三方 `IContextMenu` 右键扩展

## 八、极速搜索与筛选 (Everything + Flow Launcher 超越级搜索)
- [x] 普通目录、主文件夹与「此电脑」全覆盖实时筛选（支持中文拼音首字母与快捷清除/深度搜索按钮）
- [x] 四层自动级联搜索引擎（零 UAC、零外部依赖）：NTFS `$MFT` + USN 增量（覆盖子目录） / 可选 Everything IPC / 内置纯 Rust 单区扁平内存池 + 3-Gram 倒排索引（热搜 `< 1 ms`，原子落盘快照 ~10 MB，全进程多窗口共享最多 8 盘 / 60 万项内存 LRU 上限，全部磁盘逐盘混合命中并落盘每个冷盘快照） / 2–4 线程低优先级零分配优先扫描（整盘冷扫跳过缓存垃圾子树、首条 `4 ms` 直推、实时命中数 + 可读耗时 + 可点击「停止」按钮）
- [x] Everything + Flow Launcher 高阶查询面板（`Ctrl+Shift+F` / `Ctrl+K`）：范围切换（当前目录/当前磁盘/全部磁盘）、一键类型/大小/时间筛选标签、完整语法（`ext:rs;md`、`!排除`、`a|b`、`"精确短语"`、`*`/`?`、`size:1mb..50mb`、`dm:today|thisweek|thismonth|thisyear`、`file:`/`folder:`、`path:`、`case:`、`regex:`）、面向普通用户的一键「搜索技巧」胶囊、Flow 模糊首字母相关性打分、结果行内联父目录路径与 `Ctrl+Enter` 直达所在目录
- [x] 深度搜索历史快捷记录条（持久化最近 12 条去重查询，一键回填重搜与清除）
- [ ] NTFS USN Journal 常驻可选提权助手服务

## 九、预览窗格、详细信息窗格与状态栏 (Preview, Details Pane & Status Bar)
- [x] 底部原生风格状态栏：项目计数、多选数量与总字节数、右下角「详细信息 / 大图标」原生视图快速切换按钮
- [x] 右侧「预览窗格 (Preview Pane, `Alt+P`)」：支持左边缘拖拽调宽持久化、后台异步原生缩略图预览（`IShellItemImageFactory` 支持 PNG/JPG/WEBP/BMP/GIF/HEIC/视频/PDF）、零依赖图片头真实像素分辨率读取（PNG/JPEG/GIF/BMP/WebP）、Markdown 富文本渲染（标题/表格/代码块/列表/加粗/行内代码）与带行号的等宽纯文本/代码预览
- [x] 右侧「详细信息窗格 (Details Pane, `Alt+Shift+P`)」（顶部缩略图预览、真实图片分辨率、文件类型、大小、时间、路径、属性摘要）
- [x] 空格键 **Quick Look 快速预览浮层**（`Space` 瞬开，复用异步 `PreviewState` 零重复解码，支持图片/视频/PDF/Markdown/纯文本及上下键连续切图、`Esc`/`Space` 关闭）
- [x] 预览窗格与 Quick Look 零依赖纯 Rust 20+ 语言代码语法高亮（浅/深色自适应）、详细信息窗格零依赖 JPEG EXIF 相机元数据与纯 Rust 音视频媒体元数据解析（WAV/FLAC/MP3/MP4 时长、比特率、标题、艺术家、唱片集，总 I/O ≤ 256 KiB）；持续扩展 PDF 翻页与音视频播放

## 十、多语言、皮肤、开源治理、性能与发布 (i18n, Skins, Governance & Release)
- [x] 全部界面文案外置为 7 语独立 JSON 词典（`crates/rs-explorer-core/locales/*.json`，397 项零代码内嵌翻译），自动跟随 Windows 系统显示语言（`GetUserDefaultUILanguage` / `RS_EXPLORER_LANG`）并支持在独立「设置」页内免重启即时切换语言，由 CI 自动校验键一致性
- [x] 参考 Argus 风格的独立双栏「设置」与「关于」标签页（语言与外观 / 常规与启动 / 文件与查看 / 搜索与索引 / 快捷键 / 数据与重置 / 含脱敏诊断复制与 AGPL 声明的关于页）
- [x] 可替换 JSON 皮肤引擎（内置原汁原味 Windows 11 / 清爽纯色 / 深海晴空，支持 `%APPDATA%\rs-explorer\themes\*.json` 异步热加载）
- [x] 原子配置持久化（`.tmp` + `sync_all` + `.bak` + `MoveFileExW`）与损坏自动恢复
- [x] 全量真实 E2E 自动化验证工程（`crates/rs-explorer-e2e` / `cargo e2e`）与 `bench-probe` 性能基准探针
- [x] 自由开源 `AGPL-3.0-or-later` 协议、自动生成与校验 `THIRD-PARTY-NOTICES.txt`、[隐私政策](PRIVACY.md)、[代码签名策略](CODE_SIGNING.md)、[更新说明](guide/settings/updates.md)、完整中英双语文档体系及全套 CI/CD 工作流
- [x] 内置零新增依赖纯 Rust SHA-256 远程 OTA 更新引擎（WinHTTP TLS 1.2+ 白名单逐跳校验、SemVer 2.0.0 防降级、句柄锁定零 TOCTOU 重校验、`.msi`/`-setup.exe`/原子 NTFS 便携版热替换）与无干扰 GitHub Star 提示栏
- [x] Windows 多形态双架构发布（`x64` 与 `ARM64`：`.msi`、`-setup.exe`、`-portable.exe`、`-portable.zip` 与交叉核验 `SHA256SUMS.txt`）
- [ ] 接入 SignPath Foundation 免费开源 Authenticode 代码签名与 WinGet / Scoop / MSIX 多渠道分发
- [x] 自动化性能/内存、四层 SAST/Miri/Kani/LibAFL/红队安全与全历史缺陷防回归门禁接入 CI（`scripts/ci-perf-gate.ps1` + `e2e_regression_gates.rs` + `e2e_redteam_gates.rs` + `e2e_redteam_corpus.rs`）
- [x] 系统高对比度无障碍模式自动检测与 WCAG ≥ 4.5:1 系统色自适应皮肤（`SPI_GETHIGHCONTRAST` + `GetSysColor`）
- [ ] Windows UI Automation 树与屏幕阅读器完整语义标注
