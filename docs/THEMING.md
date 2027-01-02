# Theming & Replaceable Skins Guide

**English** · [简体中文](zh-CN/THEMING.md)

`rs-explorer` ships with a faithful **Windows 11 23H2** skin (`windows11-native`) by default, while letting users and theme authors customize every color, surface transparency, backdrop material, font, and corner radius via JSON skin files.

## Skin Directory

Place any `*.json` skin file in:

```text
%APPDATA%\rs-explorer\themes\
```

On first launch, `rs-explorer` automatically writes a complete reference template at:

```text
%APPDATA%\rs-explorer\themes\windows11-native.example.json
```

Click the quick **Skin (`🎨`)** button in the top-right titlebar (or choose a skin in **Settings -> Language & appearance**, or press `F5` to hot-reload) to switch skins without restarting.

## Skin JSON Schema

| Field | Type | Description |
| :--- | :--- | :--- |
| `id` | `string` | Unique identifier. Matching a built-in id overrides that built-in skin. |
| `name` | `string` | Display name shown in the UI. |
| `author` | `string` | Theme author name or GitHub handle. |
| `version` | `string` | SemVer version string. |
| `backdrop` | `"mica-alt" \| "mica" \| "opaque"` | Native Windows DWM backdrop material (`opaque` is ideal for remote desktop). |
| `metrics.ui_font` | `string` | System UI font family (default `Microsoft YaHei UI`). |
| `metrics.icon_font` | `string` | System Fluent icon font family (default `Segoe Fluent Icons`). |
| `metrics.row_height` | `number` | List row height in DIP (`24.0`–`44.0`, default `30.0`). |
| `metrics.corner_radius` | `number` | Control corner radius in DIP (`0.0`–`12.0`, default `6.0`). |
| `metrics.tab_radius` | `number` | Top tab corner radius in DIP (`0.0`–`12.0`, default `8.0`). |
| `light` / `dark` | `SkinPalette` | Full `#RRGGBB` or `#RRGGBBAA` hex color sets selected automatically from Windows system theme or manual toggle. |
