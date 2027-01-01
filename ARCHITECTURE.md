# Architecture

`rs-explorer` 的核心架构目标是：**UI 主线程永不阻塞、高刷满帧、极低内存占用、100% Clean-Room 原创实现**。

## 1. 分层边界

```
┌──────────────────────────────────────────────────────────┐
│                 rs-explorer-app (GPUI)                   │
│  薄渲染壳：MicaAlt 窗口 / 虚拟化 uniform_list / 键盘鼠标事件  │
└───────────────┬──────────────────────────┬───────────────┘
                │                          │
                ▼                          ▼
┌────────────────────────────┐  ┌──────────────────────────┐
│     rs-explorer-view       │  │    rs-explorer-shell     │
│  纯 Rust 无 UI 状态机：      │  │  专用 COM STA 后台线程：   │
│  多标签 / 主文件夹·此电脑    │  │  原生右键解析 / 异步图标    │
│  导航栈 / 面包屑 / 排序多选  │  │  回收站 / 剪贴板 / 属性    │
└───────────────┬────────────┘  └──────────────────────────┘
                │
                ▼
┌──────────────────────────────────────────────────────────┐
│                    rs-explorer-core                      │
│  FindFirstFileExW(LARGE_FETCH) 流式枚举 / 代际取消加载器    │
│  系统语言 i18n / 原生 Windows 配置与快速访问·最近文件继承   │
│  ReadDirectoryChangesW 监听 / 自然排序 / 拼音索引 / 原子配置  │
└──────────────────────────────────────────────────────────┘
```

### 为什么把 `rs-explorer-view` 与 GPUI 彻底解耦？

- 所有交互逻辑（多标签生命周期、前进/后退历史截断、自然排序、中文拼音首字母过滤、Shift 范围多选、Ctrl 切换多选、重命名合法性校验、面包屑路径解析）都是纯同步状态机。
- 无需启动 GPU 或 Windows 窗口即可在毫秒内运行全部单元测试，大幅降低回归风险与编译迭代时间。

## 2. 永不卡死（Never Freeze）四大机制

1. **按标签隔离的代际取消流式加载（Per-Tab Generation-Tagged Streaming Loader）**
   - 目录加载器与深度搜索引擎共享全进程唯一单调递增的请求发号器（`next_request_id()`），并按 `tab_id` 独立维护活跃代际，且在标签状态中区分 `TabContentMode::Directory` 与 `DeepSearch`，杜绝多标签互取消及跨引擎代际碰撞。
   - 后台线程使用 `FindFirstFileExW`（`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`）流式拉取条目，每批（512 条）投递并检查代际号；配置原子写入、皮肤扫描及 `DirectoryWatcher` 注册与尾防抖（trailing-edge debounce）全部在后台线程异步执行，主线程零磁盘 I/O。
2. **COM STA 隔离工作线程**
   - Windows Shell API（`IContextMenu`、`SHFileOperationW`、`ShellExecuteExW`、剪贴板 `CF_HDROP`）强依赖单线程套间（STA）且可能被第三方不良扩展阻塞。
   - `rs-explorer-shell` 在独立 STA 线程串行/异步处理 Shell 命令并通过事件通道回传结果，绝不在 GPUI 渲染帧中执行阻塞调用。
   - 后续阶段将把第三方缩略图/右键扩展进一步迁入独立短命子进程（`shellguard`），实现崩溃级物理隔离。
3. **无 `panic = "abort"` 容错策略**
   - Release 构建显式保留 `panic = "unwind"`，确保单个后台 I/O 或解析线程异常不会导致整个资源管理器闪退。
4. **原子配置持久化**
   - 写入配置时先落盘到 `.tmp` 文件并 `sync_all()`，保留上一份完好配置为 `.bak`，再执行原子替换，杜绝系统异常断电或蓝屏后配置被清空。

## 3. 渲染、可替换皮肤与性能基线

- **虚拟化列表与 100% 异步系统图标/文件类型管线**：文件列表采用 GPUI `uniform_list`；所有系统图标与本地化文件类型描述（`SHGFI_ICON | SHGFI_TYPENAME`）统一由独立 COM STA 线程 `IconWorker` 异步提取并缓存为 BGRA `RenderImage`，UI 主线程零 Win32 阻塞调用。
- **全自绘双层 Windows 11 右键菜单**：第一层 Fluent 菜单 0ms 瞬开，后台 STA 线程同步预解析 Windows `IContextMenu` 第三方扩展、级联子菜单（含 `WM_INITMENUPOPUP` 懒加载）与真实菜单图标；点击「显示更多选项」后全部在自有 GPUI 皮肤化窗口内自绘并支持级联展开，点击命令再由 STA 线程调用 `IContextMenu::InvokeCommand`。
- **原样继承用户原生 Windows 配置与使用痕迹 + 系统语言自适应**：通过只读查询 `HKCU\...\Explorer\Advanced`、Windows Shell `Quick Access`（含 `System.Home.IsPinned` 区分固定与常用）、`Recent` 最近文件与 `desktop.ini` 本地化目录名，零破坏复原用户原有使用习惯；所有界面与文件夹提示按 `GetUserDefaultUILanguage`（可由 `RS_EXPLORER_LANG` 覆盖）自动匹配 7 种语言。
- **可替换 JSON 皮肤引擎**：默认 `windows11-native` 皮肤严格遵循 Windows 11 23H2 Fluent 视觉规范（`MicaAltBackdrop` + `Segoe Fluent Icons`），支持自动热加载 `%APPDATA%\rs-explorer\themes\*.json` 外部皮肤并随系统实时切换浅色/深色模式。
- **零侵入窗口材质**：仅使用 GPUI / Windows 11 原生 DWM 材质接口，不劫持屏幕捕获管线（避免破坏远程桌面与录屏工具）。
- **Everything 风格双引擎搜索**：优先采用 NTFS `$MFT` (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA`) 紧凑平坦 `(frn, parent_frn)` 内存索引按需重建路径，并基于 `(journal_id, next_usn)` 通过 `FSCTL_READ_USN_JOURNAL` 自动增量同步创建/删除/重命名；无提权或非 NTFS 卷自动无缝降级为 `FindFirstFileExW(LARGE_FETCH)` 代际取消流式搜索，支持空格多关键词、`ext:` 与中文拼音首字母。
- **零空转事件驱动主循环**：后台加载器、搜索器、目录监听与 COM STA 线程统一经 `crossbeam_channel::Select::ready()` 唤醒 UI，空闲时 0 轮询、0% CPU。
- **编译 Profile 策略**：`dev` 模式下第三方依赖与核心排序/枚举库启用 `opt-level = 2` 且仅保留 `line-tables-only`，保证开发调试即接近发布版流畅度；`test` 保持 `opt-level = 0` 以加快测试编译。
