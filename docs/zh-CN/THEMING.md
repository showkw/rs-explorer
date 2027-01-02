# 主题与可替换 JSON 皮肤指南

[English](../THEMING.md) · **简体中文**

`rs-explorer` 默认内置原汁原味的 **Windows 11 23H2** 皮肤（`windows11-native`），同时允许用户与主题作者通过外部 JSON 皮肤文件自由定制每一处色彩、表面透明度、DWM 材质、字体与圆角。

## 皮肤目录

将任意 `*.json` 皮肤文件放入：

```text
%APPDATA%\rs-explorer\themes\
```

首次启动时，`rs-explorer` 会自动生成一份完整参考模板：

```text
%APPDATA%\rs-explorer\themes\windows11-native.example.json
```

点击标题栏右上角窗口控制按钮左侧的快捷 **换肤（`🎨`）** 按钮，或在 **设置 → 语言与外观** 中选择皮肤（按 `F5` 可热重载目录内新增皮肤），全程无需重启。

## 皮肤 JSON Schema

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `id` | `string` | 唯一标识；与内置皮肤 `id` 相同时可覆写内置皮肤。 |
| `name` | `string` | 界面中显示的皮肤名称。 |
| `author` | `string` | 作者名或 GitHub 账号。 |
| `version` | `string` | SemVer 语义化版本号。 |
| `backdrop` | `"mica-alt" \| "mica" \| "opaque"` | 原生 Windows DWM 窗口材质（远程桌面场景推荐 `opaque`）。 |
| `metrics.ui_font` | `string` | 界面字体族（中文默认 `Microsoft YaHei UI`）。 |
| `metrics.icon_font` | `string` | Fluent 图标字体族（默认 `Segoe Fluent Icons`）。 |
| `metrics.row_height` | `number` | 列表行高（DIP，`24.0`–`44.0`，默认 `30.0`）。 |
| `metrics.corner_radius` | `number` | 控件圆角（DIP，`0.0`–`12.0`，默认 `6.0`）。 |
| `metrics.tab_radius` | `number` | 顶部标签圆角（DIP，`0.0`–`12.0`，默认 `8.0`）。 |
| `light` / `dark` | `SkinPalette` | 完整 `#RRGGBB` 或 `#RRGGBBAA` 浅/深色配色表，自动跟随系统主题或手动切换。 |
