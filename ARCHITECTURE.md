# Architecture

`rs-explorer` 的核心架构目标是：**UI 主线程永不阻塞、高刷满帧、极低内存占用、1:1 原生 Windows 11 体验、自由开源（`AGPL-3.0-or-later`）**。

## 1. 分层边界

```
┌──────────────────────────────────────────────────────────────┐
│                   rs-explorer-app (GPUI)                     │
│  薄渲染壳：MicaAlt 窗口 / 嵌入原生图标 / 虚拟化列表与 8 视图  │
│  全自绘双层右键 / 预览与详细信息窗格 / 键盘上下文隔离         │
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
│  7 语外置 JSON i18n / 原生 Windows 配置·快速访问·WSL 只读继承 │
│  ReadDirectoryChangesW 监听 / 自然排序 / 拼音 / 原子配置      │
│  可替换 JSON 皮肤 / NTFS $MFT + 流式双引擎搜索               │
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
   - Windows Shell API（`IContextMenu`、`SHFileOperationW`、`ShellExecuteExW`、`SHOpenWithDialog`、剪贴板 `CF_HDROP`）强依赖 STA 套间且可能被第三方不良扩展阻塞。
   - `rs-explorer-shell` 在独立 STA 线程异步处理 Shell 命令并通过事件通道回传结果；`menu_bitmap.rs` 使用无符号 `usize` 校验 64 位 GDI `HBITMAP`、兼容 `MIIM_CHECKMARKS` 与 `HBMMENU_CALLBACK` DIB 绘制，彻底杜绝半数系统菜单图标丢失；应用启动时通过 `apply_embedded_window_icon` 同步窗口与任务栏大/小图标。
   - 后续阶段将把第三方缩略图/右键扩展进一步迁入独立短命子进程（`shellguard`），实现崩溃级物理隔离。
3. **无 `panic = "abort"` 容错策略**
   - Release 构建显式保留 `panic = "unwind"`，确保单个后台 I/O 或解析线程异常不会导致整个资源管理器闪退。
4. **原子配置持久化**
   - 写入配置时先落盘到 `.tmp` 文件并 `sync_all()`，保留上一份完好配置为 `.bak`，再执行原子替换，杜绝系统异常断电或蓝屏后配置被清空；所有配置字段带 `#[serde(default)]` 保障升级向后兼容。

## 3. 渲染、多语言、可替换皮肤与性能基线

- **虚拟化列表、非通栏行命中区与 100% 异步图标管线**：详细信息视图采用 GPUI `uniform_list`，精确还原 Windows 11 原生左侧留白 + 4 列命中区 + 右侧空白右键区；支持全部 8 种视图模式与右侧预览/详细信息窗格；系统图标与本地化文件类型（`SHGFI_ICON | SHGFI_TYPENAME`）统一由独立 COM STA `IconWorker` 异步提取并带代际清理缓存为 BGRA `RenderImage`。
- **全自绘双层 Windows 11 右键菜单与单真源几何（`menu_geom.rs`）**：第一层 Fluent 菜单 0ms 瞬开并前置高频第三方扩展；点击「显示更多选项」后在 GPUI 浮层内完整绘制所有 `IContextMenu` 项、真实图标与像素级对齐级联子菜单，强制保留上下安全边距避免触底裁切。
- **原样继承用户原生 Windows 配置与痕迹 + 外置 7 语 JSON 词典**：只读查询 `HKCU\...\Explorer\Advanced`（含 `Hidden` 与 `ShowSuperHidden`）、Windows Shell `Quick Access`、`Recent`、OneDrive、WSL `Lxss` 注册表与 `desktop.ini` 本地化目录名；全部界面文案统一存放在 `crates/rs-explorer-core/locales/*.json`（7 种语言，经 `OnceLock` 零每帧分配加载），按 `GetUserDefaultUILanguage` / `RS_EXPLORER_LANG` 自动切换。
- **键盘上下文隔离**：所有列表快捷键绑定于 `Explorer && !TextField`，保证搜索框、地址栏与原地重命名输入框完全不受列表快捷键劫持。
- **Everything 风格双引擎搜索**：优先采用 NTFS `$MFT` (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA`) 紧凑平坦 `(frn, parent_frn)` 内存索引按需重建路径，并基于 `(journal_id, next_usn)` 通过 `FSCTL_READ_USN_JOURNAL` 增量同步；无提权或非 NTFS 卷自动无缝降级为 `FindFirstFileExW(LARGE_FETCH)` 流式搜索，支持多词、`ext:`、`kind:`、`size:` 与中文拼音首字母。
- **零空转事件驱动主循环**：后台加载器、搜索器、目录监听与 COM STA 线程统一经 `crossbeam_channel::Select::ready()` 唤醒 UI，空闲时 0 轮询、0% CPU。
