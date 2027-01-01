<div align="center">

# rs-explorer

**原汁原味、极致性能、永不卡死的 Windows 文件资源管理器（Rust + GPUI）**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | **简体中文** | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Deutsch](README.de.md) | [Русский](README.ru.md)

</div>

---

## 为什么做 rs-explorer？

Windows 原生资源管理器长期受限于历史 COM/Shell 耦合与 WinUI 叠加开销：切标签白屏、右键菜单卡顿、慢速网络盘或 U 盘拖死整个桌面、搜索迟缓。而许多第三方替代品要么套用沉重的 WebView/Electron 运行时，要么激进劫持任务栏和系统外壳。

`rs-explorer` 只有一个唯一目标：**用纯 Rust + GPUI（Direct3D 11 / DirectWrite / DirectComposition）从底层重造一个原汁原味、零学习成本、最强响应、永不卡死、极低资源占用的 Windows 文件资源管理器。**

## 核心工程特性

- **永不卡死（UI 主线程零阻塞）**：目录枚举、驱动器查询、目录监听、配置落盘、皮肤扫描与 COM/Shell 调用全部在后台线程异步执行。按标签独立代际号（Generation Token）瞬时取消过期加载，基于 `crossbeam_channel::Select::ready` 实现空闲 0% CPU 零轮询唤醒。
- **极致性能与极低内存**：直调 Win32 `FindFirstFileExW`（`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`）流式分批加载，配合 GPUI `uniform_list` 虚拟化渲染，10 万级目录依然满帧顺滑。
- **原汁原味 Windows 11 23H2 界面 + 可替换皮肤**：默认严格还原 Windows 11 原生 `MicaAlt` 材质（不破坏远程桌面与录屏）、`Segoe Fluent Icons` 矢量图标、Win32 真实缓存文件/磁盘图标、一体化多标签栏、可编辑面包屑地址栏、驱动器容量条及系统浅/深色跟随；支持将自定义 JSON 皮肤放入 `%APPDATA%\rs-explorer\themes\` 随时热切换（详见 [docs/THEMING.md](../THEMING.md)）。
- **融合 Everything 核心做法的极速双引擎搜索**：当前目录 0ms 瞬时筛选，按 `Enter` 触发深度搜索——具备卷读权限时自动调用 NTFS `$MFT`（`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + `FSCTL_READ_USN_JOURNAL` 增量同步）构建紧凑平坦 FRN 内存索引实现毫秒级检索；普通非提权态、exFAT U 盘或网络盘自动无缝回退流式递归搜索。支持空格多关键词、`ext:pdf` / `*.rs` 与中文拼音首字母。
- **克制且安全容灾**：不劫持任务栏、不篡改默认文件关联；配置采用 `.tmp` + `sync_all` + `.bak` 原子写入防蓝屏清空；Release 构建保留 `panic = "unwind"`，单工作线程异常绝不闪退主窗口。

## Workspace 分层架构

详见 [ARCHITECTURE.md](../../ARCHITECTURE.md) 与面向所有开源贡献者的统一规范 [AGENTS.md](../../AGENTS.md)。

| Crate | 职责 |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32 流式枚举、按标签代际加载器、尾防抖目录监听、自然排序、中文拼音首字母、原子配置、可替换皮肤引擎、NTFS `$MFT` + 流式双引擎搜索 |
| `crates/rs-explorer-view` | 零 GPUI 依赖纯状态机（多标签、导航历史、面包屑、过滤排序、多选），毫秒级单元测试 |
| `crates/rs-explorer-shell` | 专用 COM STA 线程：原生 `IContextMenu` 右键菜单、系统剪贴板（`CF_HDROP`）、真实回收站/永久删除、属性弹窗、终端启动、Win32 真实图标提取 |
| `crates/rs-explorer-app` | 极薄 GPUI D3D11 + DirectComposition 原生 Windows 桌面端 |
| `crates/rs-explorer-e2e` | 自动化全量 E2E 验证工程（覆盖大目录/长路径/监听/排序搜索/COM STA 剪贴板删除图标/配置皮肤及真实桌面窗口与内存/优雅退出） |
| `tools/bench-probe` | 量化性能探针（真实目录流式枚举吞吐与 10 万条排序/筛选延迟基准） |

## 快速开始

### 环境要求

- Windows 10 22H2 / Windows 11 (x64)
- Rust `1.100+`（MSVC 工具链）与 Windows SDK

### 编译、测试与基准探针

更多编译提速技巧（`cargo t`、`quick` Profile、`sccache`）见 [docs/BUILD.md](../BUILD.md)。

```powershell
# 开发模式运行（依赖默认开启 opt-level=2，调试即流畅）
cargo run -p rs-explorer-app

# 指定目录启动
cargo run -p rs-explorer-app -- C:\Windows

# 秒级核心/状态机/Shell 单元测试（跳过 GPUI 链接）
cargo t

# 全仓格式化、零警告静态检查与单元测试
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# 运行全量自动化 E2E 真实测试套件
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e

# 运行量化性能探针
cargo probe -- --dir C:\Windows\System32 --synthetic 100000

# 构建 Release 发布版
cargo build --release -p rs-explorer-app
```

## 常用快捷键

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` | 新建标签页 / 关闭当前标签页 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 下一个 / 上一个标签页 |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | 后退 / 前进 / 返回上级目录 |
| `Ctrl+L` / `Alt+D` | 编辑地址栏（支持 `%ENV%` 环境变量展开） |
| `Ctrl+F` | 聚焦实时筛选与深度搜索（`Enter` 深度搜索，`Esc` 退出） |
| `F5` / `Ctrl+R` | 刷新当前目录、侧边栏与皮肤列表 |
| `Ctrl+Shift+N` / `F2` | 新建文件夹 / 原地重命名（自动仅选中主文件名不含扩展名） |
| `Enter` | 进入文件夹或使用系统默认程序打开文件 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 与系统互通的剪贴板复制 / 剪切 / 粘贴（`CF_HDROP`） |
| `Ctrl+A` | 全选当前可见项目 |
| `Delete` / `Shift+Delete` | 移入回收站 / 永久删除 |
| `Alt+Enter` | 打开 Windows 原生属性弹窗 |
| `Ctrl+H` / `Ctrl+Shift+T` | 切换显示隐藏文件 / 在当前目录打开终端 |

## 路线图与参与贡献

- 查看 [ROADMAP.md](../../ROADMAP.md) 了解后续阶段规划（网格视图与缩略图、OLE 拖放、`shellguard` 进程隔离、ARM64 构建）。
- 提交 PR 前请先阅读 [AGENTS.md](../../AGENTS.md) 与 [CONTRIBUTING.md](../../CONTRIBUTING.md)，严格遵守 Clean-Room 原创与**文档/代码/测试完全同步**规范。

## 许可证

本项目采用 **MIT + NO CLAUDE License (MITNC-1.0)** 协议开源，完整条款见 [LICENSE](../../LICENSE)。
