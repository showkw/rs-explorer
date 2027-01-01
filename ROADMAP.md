# Roadmap

`rs-explorer` 坚持“先做稳、做快、做原汁原味，再按需渐进扩展”，拒绝功能堆砌和系统破坏性侵入。

## Phase 1 — 可用且丝滑的核心 MVP（当前阶段）
- [x] Clean-Room 分层 Workspace 架构与 MITNC-1.0 开源治理 + CI/CD
- [x] Win32 `FindFirstFileExW(LARGE_FETCH)` 流式目录枚举 + 代际取消加载器
- [x] `ReadDirectoryChangesW` 实时目录监听与自动防抖刷新
- [x] Windows 自然排序（文件夹置顶）+ 中文拼音首字母定位 + 即时过滤
- [x] 原汁原味 Windows 11 23H2 Fluent GPUI 界面（`MicaAlt`、`Segoe Fluent Icons`、真实 Win32 系统文件图标、自动浅/深色、一体化多标签栏、可编辑面包屑地址栏、左侧快速访问/驱动器容量条、虚拟化列表）
- [x] 可替换 JSON 皮肤主题引擎（默认原汁原味 Windows 11，支持内置皮肤切换与 `%APPDATA%\rs-explorer\themes\*.json` 热加载）
- [x] 融合 Everything 核心做法的 NTFS `$MFT` (`FSCTL_ENUM_USN_DATA`) 紧凑 FRN 索引 + 零提权流式递归双引擎搜索（支持多词、`ext:` 与中文拼音首字母）
- [x] 专用 COM STA 线程集成：默认打开、原生右键菜单、系统剪贴板互通（复制/剪切/粘贴）、回收站与永久删除、重命名、新建文件夹、系统属性弹窗
- [x] 原子配置持久化与 `bench-probe` 性能探针

## Phase 2 — 原生深度打磨与极致视觉体验
- [ ] 高 DPI 物理像素级系统文件图标提取与 LRU 纹理缓存（`SHGetFileInfoW` / `IImageList`）
- [ ] 网格视图（大/中/小图标、平铺视图）与异步缩略图流水线（JPEG DCT 降采样直解）
- [ ] 鼠标框选（Rubber-band Selection）、完整 Windows OLE 拖放（支持跨进程及 7-Zip 虚拟文件）
- [ ] 内置高速文件操作引擎（独立进度条、暂停/恢复、冲突解决弹窗、复制/移动吞吐优化）
- [ ] 独立 `shellguard` 沙箱子进程隔离第三方 Shell 缩略图与右键扩展

## Phase 3 — 极速搜索与高频效率能力
- [ ] NTFS `$MFT` / USN Journal 瞬时全盘搜索（可选提权助手，非强制）
- [ ] 内置快速预览窗格 / 空格 Quick Look（文本/代码/图片/PDF/基础音视频）
- [ ] 只读浏览常见压缩包（ZIP / 7z / TAR）如同普通文件夹
- [ ] 可选、可逆、无侵入的 `Win+E` 快捷键接管与单实例唤起

## Phase 4 — 生态打磨与稳定 1.0
- [ ] Windows 11 ARM64 原生构建与发布
- [ ] 自动化 UI 帧率/冷启动/内存回归门禁（接入 CI）
- [ ] 完整无障碍支持（UI Automation / 键盘焦点可见性）
- [ ] MSIX / Winget / 便携版多渠道签名发布
