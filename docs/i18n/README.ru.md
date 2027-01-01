<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="Логотип rs-explorer">

# rs-explorer

**Аутентичный, сверхбыстрый и никогда не зависающий проводник Windows, написанный с нуля на Rust + GPUI.**

[简体中文](../../README.md) · [English](README.en.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · **Русский**

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](README.en.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` напрямую использует официальные привязки Microsoft [`windows-rs`](https://github.com/microsoft/windows-rs) и [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition), обеспечивая привычный интерфейс Windows 11, мгновенный отклик, минимальное потребление памяти и полное отсутствие зависаний.

## ⚡ Замеры производительности (`release` `bench-probe` + E2E)

| Показатель | rs-explorer | Стандартный проводник Windows |
| --- | --- | --- |
| Потоковая загрузка `C:\Windows\System32` (4 730 объектов) | **11,55 мс** (медиана 3 запусков) | Подтормаживания и задержка столбцов |
| Естественная сортировка / фильтр 100 000 объектов | **200,4 мс** / **36,0 мс** | Многосекундные зависания |
| Блокировка главного UI-потока (I/O, COM, SMB/USB) | **0 мс** (фоновые потоки + токены поколений) | Связка с COM/Shell способна повесить окно |
| Нагрузка CPU в простое / память (E2E Working Set) | **0%** / **~62,6 МБ** | Многопроцессность + WinUI overhead |
| Быстрый поиск по `C:\` (без UAC и Everything) | Первый результат **4,00 мс** / 3-Gram индекс **0,48 мс** (10,99 МБ) | Медленная индексация / обход |

## ✨ Ключевые возможности

- **Никаких зависаний**: `FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)`, `ReadDirectoryChangesW`, выделенный COM STA-поток и мгновенная отмена устаревших загрузок по токену поколения.
- **Точность Windows 11 и сохранение системных настроек**: Только чтение ваших настроек Проводника, Быстрого доступа, Недавних файлов, OneDrive и дистрибутивов Linux (WSL). 8 режимов просмотра, панели предпросмотра и сведений, двухуровневое контекстное меню GPUI и 7 внешних JSON-словарей локализации.
- **4-уровневый поиск в духе Everything + Flow Launcher**: NTFS `$MFT` + опциональный Everything IPC + встроенный Rust 3-Gram индекс (`< 1 мс`) + параллельный обход с пониженным приоритетом; панель расширенного поиска (`Ctrl+Shift+F`/`Ctrl+K`) с `ext:`, `!исключение`, `a|b`, `size:`, `dm:`, `path:`, `regex:` и нечётким ранжированием.
- **Сменные JSON-темы и приватность**: Нативный `MicaAlt`, ноль телеметрии ([PRIVACY.md](../../PRIVACY.md)), [политика подписи кода](../../docs/CODE_SIGNING.md), [руководство по обновлениям](../../docs/guide/settings/updates.md), [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt).

## 🔧 Сборка и тестирование

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 Лицензия

`rs-explorer` — свободное ПО под лицензией [GNU Affero General Public License](../../LICENSE) версии 3.0 или выше (`AGPL-3.0-or-later`). Приветствуем Issue и Pull Request ([CONTRIBUTING.md](../../CONTRIBUTING.md)).
