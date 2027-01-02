# Sysinternals Process Monitor (Procmon) Red-Team Audit Guide

**English** · [简体中文](../../docs/zh-CN/PROCMON.md)

`rs-explorer` strictly honors the "no automatic UAC elevation" boundary, so Sysinternals Procmon (which loads the `PROCMON24.sys` kernel driver) is supported via an offline CSV trace analyzer and opt-in local capture integration rather than triggering UAC inside unprivileged CI.

## Recommended Procmon Filters

Configure in `Procmon64.exe` under **Filter -> Filter...**:

1. `Process Name` `is` `rs-explorer.exe` -> **Include**
2. `Operation` `is` `Load Image` -> **Include**
3. `Operation` `is` `CreateFile` -> **Include**
4. `Operation` `is` `Process Create` -> **Include**
5. `Operation` `is` `RegSetValue` -> **Include**

## Analyze Exported CSV Trace

Export logs via **File -> Save... -> Comma-Separated Values (CSV)** and run:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/procmon/analyze-procmon-csv.ps1 -CsvPath .\rs-explorer-trace.csv -AppDir .\target\quick
```

Or run automatic capture + analysis from an elevated terminal via the unified local security suite:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/security-suite.ps1 -Procmon
```

The analyzer automatically flags and fails on:
- `rs-explorer.exe` loading any `.dll`/`.exe` from an untrusted directory (DLL hijacking)
- Suspicious `.dll` `NAME NOT FOUND` probes outside system directories (DLL search-order hijack surface)
- Any write operations targeting native `HKCU\...\Explorer\Advanced\*` keys (violating read-only inheritance)
