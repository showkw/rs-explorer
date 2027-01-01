# rs-explorer

**原汁原味、极致性能、永不卡死的 Windows 文件资源管理器（Rust + GPUI）**

*A faithful, ultra-fast, never-freezing Windows File Explorer rewritten from scratch in Rust with GPUI.*

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

---

## 为什么做 rs-explorer？ / Why rs-explorer?

Windows 原生资源管理器长期受限于历史 COM/Shell 架构与 WinUI 叠加开销：切目录白屏、右键菜单卡顿、网络盘或损坏 U 盘拖死整个桌面进程、内存持续膨胀。而不少第三方替代品要么套用 WebView/Electron 占用惊人，要么激进劫持任务栏和系统壳导致兼容问题。

`rs-explorer` 只做一件事并做到极致：**用纯 Rust + GPUI（D3D11 / DirectWrite / DirectComposition）重写一个原汁原味、零学习成本、永不卡死、极低资源占用的 Windows 文件浏览器。**

### 核心设计铁律 / Core Principles

- **主线程零阻塞（Never Freeze）**：目录枚举、磁盘查询、实时文件监听、COM Shell 右键菜单与文件操作全部在专用后台线程运行；目录切换通过原子代际令牌（Generation Token）瞬时取消旧任务。
- **高刷满帧与极低内存**：基于 GPUI Direct3D 11 硬件加速与 `uniform_list` 虚拟化列表，大目录分批流式加载，仅渲染可视区域；采用 `FindFirstFileExW` + `FIND_FIRST_EX_LARGE_FETCH` 直调 Win32 API。
- **原汁原味 Windows 11 体验 + 可替换皮肤**：默认严格还原 Windows 11 23H2 资源管理器布局、原生 DWM `MicaAlt` 材质（不破坏远程桌面与录屏）、`Segoe Fluent Icons` 矢量图标与 Win32 真实系统文件图标，自动跟随系统浅/深色主题；同时支持通过 `%APPDATA%\rs-explorer\themes\*.json` 自由替换皮肤。
- **融合 Everything 核心思想的极速双引擎搜索**：支持当前目录 0ms 瞬时筛选，按回车触发深度搜索——在 NTFS 卷具备权限时自动调用 `FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` 构建平坦 FRN 内存索引实现毫秒级检索，无提权或非 NTFS 盘自动无缝回退至 `FindFirstFileExW(LARGE_FETCH)` 代际取消流式搜索，支持空格多关键词、`ext:pdf`/`*.rs` 与中文拼音首字母。
- **克制且干净**：不劫持任务栏，不篡改系统默认关联，不捆绑无关全家桶；配置采用临时文件 + `Flush` + 原子替换 + `.bak` 容灾，避免异常断电丢失配置。
- **安全容错**：Release 构建保留 `unwind`，绝不使用全局 `panic = "abort"`，单个后台工作异常不会拖垮主窗口。

## 架构分层 / Architecture

仓库采用清晰解耦的多 Crate Workspace（详见 [ARCHITECTURE.md](ARCHITECTURE.md)）：

| Crate | 职责 |
| :--- | :--- |
| `crates/rs-explorer-core` | 纯 Win32 流式目录枚举、代际取消异步加载器、实时监听、Windows 自然排序、中文拼音首字母索引、原子配置、可替换 JSON 皮肤引擎、NTFS `$MFT` + 流式双引擎搜索 |
| `crates/rs-explorer-view` | 完全脱离 GPUI 的纯状态机（多标签、前进/后退/向上、面包屑解析、排序/过滤/多选），毫秒级单元测试 |
| `crates/rs-explorer-shell` | 专用 COM STA 隔离工作线程：原生 `IContextMenu` 右键菜单、系统剪贴板（`CF_HDROP`）、回收站/文件操作、属性弹窗、默认打开、Win32 真实文件/磁盘图标提取 |
| `crates/rs-explorer-app` | 极薄的 GPUI D3D11 + DirectComposition 原生 Windows 11 桌面客户端 |
| `tools/bench-probe` | 量化性能探针（目录枚举吞吐、10 万条目自然排序与过滤延迟基准） |

## 快速开始 / Quick Start

### 环境要求 / Prerequisites

- Windows 10 22H2 / Windows 11 (x64)
- Rust `1.100+`（MSVC 工具链）与 Windows SDK

### 本地编译运行 / Build & Run

```powershell
# 开发模式运行（依赖自动启用 opt-level=2，保持高帧率）
cargo run -p rs-explorer-app

# 指定初始路径打开
cargo run -p rs-explorer-app -- C:\Windows

# 运行全部单元测试
cargo test --workspace

# 运行性能探针（测试 10 万条虚拟项自然排序与指定真实目录枚举）
cargo run --release -p bench-probe -- --dir C:\Windows\System32

# 构建发布版
cargo build --release -p rs-explorer-app
```

## 常用快捷键 / Keyboard Shortcuts

| 快捷键 | 功能 |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` | 新建标签页 / 关闭当前标签页 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 切换下一个 / 上一个标签页 |
| `Alt+Left` / `Alt+Right` / `Alt+Up` | 后退 / 前进 / 返回上级目录 |
| `Backspace` | 返回上级目录 |
| `Ctrl+L` / `Alt+D` | 聚焦并编辑地址栏 |
| `Ctrl+F` | 聚焦当前目录瞬时过滤框 |
| `F5` / `Ctrl+R` | 刷新当前目录 |
| `Ctrl+Shift+N` | 新建文件夹 |
| `F2` | 重命名选中项 |
| `Enter` | 进入文件夹或用默认程序打开文件 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 与系统互通的复制 / 剪切 / 粘贴 |
| `Ctrl+A` | 全选当前列表 |
| `Delete` / `Shift+Delete` | 移入回收站 / 永久删除 |
| `Alt+Enter` | 打开 Windows 原生属性对话框 |
| `Ctrl+H` | 切换显示/隐藏隐藏文件 |

## 路线图 / Roadmap

查看 [ROADMAP.md](ROADMAP.md) 了解从 MVP 到完整日常主力替代的详细里程碑。

## 贡献与合规 / Contributing & Clean-Room Policy

欢迎提交 Issue 与 PR！提交前请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md)。本项目严格遵循 Clean-Room 原创实现，不接受从 AGPL/GPL 等不兼容协议项目拷贝的代码。

## 许可证 / License

本项目采用 **MIT + NO CLAUDE License (MITNC-1.0)** 协议开源，详见 [LICENSE](LICENSE)。
