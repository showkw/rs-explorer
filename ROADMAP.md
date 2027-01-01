# Roadmap — Windows 11 原生文件资源管理器全量功能核对清单

`rs-explorer` 的唯一目标是用 **纯 Rust + GPUI** 完整重造原汁原味、最强性能、永不卡死、最低资源占用的 Windows 文件资源管理器。

为避免“只做几个主功能就草草收工”，本文件维护一份**逐项拆解的 Windows 11 23H2 文件资源管理器全量原生功能清单**，并按清单逐项落地；每一项勾选 `[x]` 均须同步满足 **代码实现 + 文档更新 + 真实单元测试 / E2E 自动化验证**。

> **核心承诺（原样保留用户全部原始配置与使用痕迹）**：`rs-explorer` 必须原样继承、只读呈现并完整保留用户原本在 Windows 文件资源管理器中的全部文件夹配置、手动固定快速访问、收藏夹、最近使用的文件、每目录视图/排序（ShellBags）、`desktop.ini` 自定义名称与图标等所有历史使用痕迹，严禁覆盖、清空或破坏用户原生 Windows 配置。

---

## 〇、原样保留与继承用户 Windows 原生配置及使用痕迹（最高优先级）
- [x] 只读继承 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` 原生偏好（隐藏文件 `Hidden`、扩展名显隐 `HideFileExt`、紧凑模式 `UseCompactMode`、默认打开位置 `LaunchTo`）
- [x] 只读原样枚举 Windows 真实「快速访问」固定与常用自定义目录（`shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}`），完整保留用户所有手动固定文件夹与父路径标签
- [x] 只读原样枚举 Windows 真实「最近使用的文件」（`shell:::{22877a6d-37a1-461a-91b0-dbda5aaebc99}`），在「主文件夹」按最近访问排序呈现
- [ ] 读取并呈现 Windows 原生「收藏夹 (Favorites)」固定项（与主文件夹「收藏夹」标签页互通）
- [x] 读取并保留每个目录的 `desktop.ini` 自定义显示名称（`LocalizedResourceName` / `SHGFI_DISPLAYNAME`，如 `C:\Users` -> `用户`）与驱动器卷标显示（`本地磁盘 (C:)`）
- [ ] 读取并保留目录 `desktop.ini` 自定义文件夹图标（`IconResource`）与每目录独立视图/排序/列宽记录（`ShellBags` / `BagMRU`）
- [ ] 同步读取用户自定义的文件夹快捷方式、映射网络驱动器、库（Libraries）与 OneDrive/云盘状态图标

## 一、窗口、标题栏与多标签页 (Window, Titlebar & Tabs)
- [x] 原生 Windows 11 DWM 材质（`MicaAlt` / `Mica` / 纯色）与浅色/深色/跟随系统切换
- [x] 一体化多标签栏：新建标签页（`Ctrl+T` / `+`）、切换（`Ctrl+Tab` / `Ctrl+Shift+Tab`）、中键与 `×` 关闭、关闭最后一个标签自动退出
- [x] 标准原生窗口控制按钮（最小化/最大化/还原/关闭）与无边框标题栏拖拽区
- [ ] 标签页右键菜单（复制标签页、关闭其他标签页、关闭右侧标签页）
- [ ] 标签页拖拽排序、拖出分离为独立窗口、拖入另一窗口合并
- [ ] 窗口尺寸/位置/最大化状态与多标签会话恢复（可选开关）
- [ ] 单实例进程唤起与可选、可逆、无侵入的 `Win+E` 快捷键接管

## 二、导航栏、面包屑地址栏与路径解析 (Navigation & Address Bar)
- [x] 后退 / 前进 / 向上（支持 `子目录 -> 父目录 -> 此电脑 -> 主文件夹`）/ 刷新（`F5`）与鼠标侧键 4/5 导航
- [x] 可点击面包屑路径分段与一键进入地址编辑（`Ctrl+L` / `Alt+D`）
- [x] 环境变量展开（`%USERPROFILE%`、`%APPDATA%`）、盘符补全、相对路径、引号路径与 UNC 网络路径
- [ ] 后退 / 前进历史下拉列表与最近访问地址下拉框
- [ ] 面包屑分隔箭头 `>` 点击展开同级子目录菜单
- [ ] 地址栏输入路径实时自动补全下拉建议
- [ ] 地址栏直接输入命令启动（如 `cmd`、`wt`、`powershell`）

## 三、左侧导航窗格 (Navigation Pane / Sidebar)
- [x] 顶部「主文件夹」入口、原样读取用户全部 Windows 真实「快速访问」目录（已知文件夹 + 所有手动固定/常用目录）与真实 Win32 彩色图标 + 固定图钉标识
- [x] 「此电脑」入口与紧凑单行驱动器列表（零侧栏冗余进度条，异步加载真实 Win32 驱动器图标）
- [ ] 左侧目录树任意层级展开/折叠箭头（逐级展开盘符与子文件夹）
- [ ] 快速访问在应用内新增固定/取消固定操作（并安全回写同步 Windows 原生 Quick Access）
- [ ] 「图库 (Gallery)」、「网络 (Network)」、「Linux (WSL 发行版)」、「OneDrive/云存储」节点
- [ ] 可移动设备/U 盘/网络驱动器热插拔（`WM_DEVICECHANGE`）实时自动更新
- [ ] 侧边栏宽度鼠标拖拽调整与持久化、「展开到当前文件夹」选项

## 四、主文件夹、此电脑与多视图布局 (Home, This PC & View Modes)
- [x] 「主文件夹」默认首页：原样展示用户全部快速访问 3 列大图标卡片（32×32 真实 Win32 图标）、真实「最近使用的文件」列表及设备和驱动器容量卡片
- [x] 「此电脑」独立驱动器视图：真实大图标 + 经典蓝/红告警容量进度条（`可用 X，共 Y`）
- [x] 详细信息视图（虚拟化列表、自然排序、文件夹置顶、点击列头切换升降序，遵循用户 Windows 紧凑视图与扩展名显隐设置）
- [ ] 「主文件夹」收藏夹（Favorites）/ 已共享（Shared）页签切换与实时筛选
- [x] 详细信息视图列宽默认比例（`280/150/132/92px`）与列头鼠标拖拽调宽及持久化
- [ ] 自定义显示列（创建日期/作者/分辨率/时长等）与分组依据（Group By）
- [ ] 完整视图模式切换：超大图标 / 大图标 / 中等图标 / 小图标 / 列表 / 平铺 / 内容视图
- [ ] 紧凑视图（Compact View）、项目复选框（Item Checkboxes）、文件扩展名显隐切换
- [ ] 高 DPI 物理像素级 `IImageList` 图标与异步缩略图流水线（图片 DCT 降采样 / 视频 / PDF / LRU 显存缓存）

## 五、选择、键盘交互与拖放 (Selection, Keyboard & Drag-and-Drop)
- [x] 单击选择、Ctrl 反选、`Shift` 范围连选、全选（`Ctrl+A`）、方向键导航与排序翻转保持焦点
- [x] 中文拼音首字母与英文前缀连续循环快速定位
- [ ] 鼠标空白处拉框多选（Rubber-band Selection）与反选（Invert Selection）
- [ ] 完整 Windows OLE 拖放（窗口内/跨标签/跨进程移动复制、Ctrl/Shift/Alt 修饰符、悬停标签/目录自动展开、7-Zip 虚拟文件）
- [ ] `Ctrl+滚轮` 平滑切换图标缩放尺寸

## 六、文件操作、剪贴板与撤销栈 (File Operations, Clipboard & Undo)
- [x] 新建文件夹（`Ctrl+Shift+N` 自动冲突递增编号）
- [x] 原地 `F2` 重命名（智能仅选不含扩展名的主文件名、完整 IME/UTF-8 边界安全、Windows 非法字符与保留设备名校验）
- [x] 系统剪贴板 `CF_HDROP` 互通（复制/剪切/粘贴）与「复制文件地址」
- [x] 真实 Windows 回收站删除（`Delete`）与永久删除（`Shift+Delete`）
- [ ] 「新建」菜单读取系统 `ShellNew` 注册表项（新建文本文档、快捷方式等）
- [ ] 剪切项目半透明视觉标识与 `F2` 重命名时按 `Tab`/`Shift+Tab` 连续重命名下一项
- [ ] 本地操作撤销/重做栈（`Ctrl+Z` / `Ctrl+Y`：撤销新建、重命名、移动、回收站还原）
- [ ] 内置高速多线程异步文件传输引擎（非阻塞进度窗、速度曲线、暂停/恢复、冲突解决：替换/跳过/保留两者）

## 七、右键上下文菜单与系统集成 (Context Menus & Shell Integration)
- [x] 全自绘双层 Windows 11 Fluent 右键菜单：一层瞬开 Fluent 菜单（按目标动态显示快捷图标条 + 打开/新标签页/新窗口/复制路径/终端/属性）+「显示更多选项」在 GPUI 自绘浮层中完整渲染所有 Windows `IContextMenu` 第三方扩展、真实图标与级联子菜单（`7-Zip`/`发送到`等）
- [x] 默认程序打开、系统属性弹窗（`Alt+Enter`）、在 Windows Terminal / PowerShell 中打开、在新窗口中打开
- [ ] 一层右键菜单直出 Windows 11 现代 MSIX/Appx `IExplorerCommand` 扩展项（如 `Open project in ChatGPT`、`通过 Zed 打开`、`上传到迅雷云盘`）及「固定到快速访问」/「压缩到...」
- [ ] 命令栏完整弹出下拉菜单（新建菜单、排序/分组下拉、查看模式下拉、筛选器）
- [ ] 「打开方式 (Open With)」弹窗、「以管理员身份运行」、发送到、创建快捷方式
- [ ] 压缩为 ZIP / 解压缩全部，以及只读穿透浏览压缩包（ZIP / 7z / TAR）如同普通文件夹
- [ ] 独立 `shellguard` 沙箱子进程隔离高危第三方 Shell 缩略图与右键扩展

## 八、极速搜索与筛选 (Everything-Class Search & Filtering)
- [x] 当前目录零分配即时过滤（支持中文拼音首字母）
- [x] 双引擎深度搜索：NTFS `$MFT`（`FSCTL_ENUM_USN_DATA`）紧凑 FRN 索引 + 零提权流式递归搜索（多词、`ext:`、通配符与拼音首字母）
- [ ] NTFS USN Journal 实时增量维护全盘 `$MFT` 索引（含可选提权助手服务）与毫秒级全盘瞬时搜索
- [ ] 高级搜索筛选器语法（`size:>10MB`、`dm:today`、`kind:image`、`path:`、布尔组合与正则）与搜索历史

## 九、预览窗格、详细信息窗格与状态栏 (Preview, Details Pane & Status Bar)
- [x] 底部原生风格状态栏：项目计数、多选数量与总字节数、右下角详细信息/紧凑视图快速切换按钮
- [ ] 右侧「预览窗格 (Preview Pane)」与空格键 Quick Look（文本/代码高亮/图片/PDF/基础音视频）
- [ ] 右侧「详细信息窗格 (Details Pane)」（大图预览、属性/标签/只读/隐藏快捷编辑、EXIF/媒体信息）

## 十、系统语言本地化、皮肤、性能与发布 (Localization, Skins, Performance & Release)
- [x] 所有界面文案与文件夹内提示自动跟随 Windows 系统显示语言（`GetUserDefaultUILanguage` + `RS_EXPLORER_LANG`，支持简中/繁中/英/日/韩/德/俄 7 语）
- [x] 可替换 JSON 皮肤引擎（内置原汁原味 Windows 11 / 清爽纯色 / 深海晴空，支持 `%APPDATA%\rs-explorer\themes\*.json` 异步热加载）
- [x] 原子配置持久化（`.tmp` + `sync_all` + `.bak` + `MoveFileExW`）与损坏自动恢复
- [x] 全量真实 E2E 自动化验证工程（`crates/rs-explorer-e2e` / `cargo e2e`）与 `bench-probe` 性能基准探针
- [ ] 自动化冷启动 / 帧率 / 内存回归门禁接入 CI
- [ ] 完整无障碍支持（Windows UI Automation / 屏幕阅读器 / 高对比度模式）
- [ ] Windows 11 ARM64 原生构建及 MSIX / Winget / 便携版多渠道签名发布
