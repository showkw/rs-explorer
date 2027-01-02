# Sysinternals Process Monitor (Procmon) 红队审计指南

[English](../../scripts/procmon/README.md) · **简体中文**

`rs-explorer` 遵守「不自动提权」红线，因此 Sysinternals Procmon（需加载内核驱动 `PROCMON24.sys`）提供仓库内置分析脚本与按需本地抓包集成，不强制在普通无提权 CI 中弹出 UAC。

## 推荐过滤规则

在 `Procmon64.exe` 的 **Filter -> Filter...** 中配置：

1. `Process Name` `is` `rs-explorer.exe` -> **Include**
2. `Operation` `is` `Load Image` -> **Include**
3. `Operation` `is` `CreateFile` -> **Include**
4. `Operation` `is` `Process Create` -> **Include**
5. `Operation` `is` `RegSetValue` -> **Include**

## 一键分析导出日志

在 Procmon 中选择 **File -> Save... -> Comma-Separated Values (CSV)** 导出日志后，运行：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/procmon/analyze-procmon-csv.ps1 -CsvPath .\rs-explorer-trace.csv -AppDir .\target\quick
```

或直接在管理员终端使用本地统一安全套件自动抓包并分析：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/security-suite.ps1 -Procmon
```

分析器会自动检测并阻断：
- `rs-explorer.exe` 从非信任目录加载任何 `.dll`/`.exe`（DLL 劫持）
- 在非系统目录产生可疑 `.dll` `NAME NOT FOUND` 探测（搜索顺序劫持面）
- 对系统原生 `HKCU\...\Explorer\Advanced\*` 注册表的任何写操作（违背只读继承铁律）
