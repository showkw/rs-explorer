<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="Логотип rs-explorer">

# rs-explorer

**Аутентичный, сверхбыстрый и никогда не зависающий проводник Windows, написанный с нуля на Rust + GPUI.**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · **Русский**

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` напрямую использует официальные привязки Microsoft [`windows-rs`](https://github.com/microsoft/windows-rs) и [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition), обеспечивая привычный интерфейс Windows 11, мгновенный отклик, минимальное потребление памяти и полное отсутствие зависаний.

## ⚡ Замеры производительности (`release` `bench-probe` + E2E)

| Показатель | rs-explorer | Стандартный проводник Windows |
| --- | --- | --- |
| Потоковая загрузка `C:\Windows\System32` (4 726 объектов) | **9,80 мс** (медиана 3 запусков) | Подтормаживания и задержка столбцов |
| Естественная сортировка / фильтр 100 000 объектов | **156,8 мс** / **19,5 мс** | Многосекундные зависания |
| Блокировка главного UI-потока (I/O, COM, SMB/USB) | **0 мс** (фоновые потоки + токены поколений) | Связка с COM/Shell способна повесить окно |
| Нагрузка CPU в простое / память (E2E Working Set) | **0%** / **~62,6 МБ** | Многопроцессность + WinUI overhead |
| Быстрый поиск по `C:\` (без UAC и Everything) | Первый результат **4,00 мс** / 3-Gram индекс **0,35 мс** (10,99 МБ) | Медленная индексация / обход |

## ✨ Ключевые возможности

<table>
<tr>
<td width="50%" valign="top"><b>⚡ Никаких зависаний</b><br>Чтение каталогов, миниатюр, предпросмотра и расширений Shell выполняется в фоне — медленные и сетевые диски никогда не блокируют окно.</td>
<td width="50%" valign="top"><b>🪟 Точность Windows 11</b><br>Только чтение ваших настроек Проводника, Быстрого доступа, Библиотек, статусов OneDrive и дистрибутивов WSL без изменения системных данных.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 Поиск быстрее 1 мс</b><br>Без прав администратора и сторонних программ: встроенный компактный индекс с синтаксисом Everything и нечётким ранжированием.</td>
<td width="50%" valign="top"><b>🖱️ Двухуровневое меню Fluent и вкладки</b><br>Мгновенное меню за 0 мс и полные расширения Win32 (BitLocker, 7-Zip, Git) в «Показать дополнительные параметры», отсоединение вкладок и переходы по <code>.lnk</code>.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 Архивы без распаковки и быстрая передача</b><br>Открывайте <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> как обычные папки; встроенное фоновое копирование и перемещение с паузой, конфликтами и графиком скорости.</td>
<td width="50%" valign="top"><b>👁️ 8 режимов и богатый предпросмотр</b><br>Группировка, выделение рамкой и чёткие иконки 128px; EXIF, метаданные медиа, подсветка 20+ языков кода, Markdown и быстрый просмотр по <kbd>Space</kbd>.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 Темы, настройки и 7 языков</b><br>Переключатель светлой/тёмной темы и JSON-скинов в заголовке с авто-поддержкой высокой контрастности и сменой языка без перезапуска.</td>
<td width="50%" valign="top"><b>🛡️ Лёгкость, надёжность и ноль телеметрии</b><br>Около 65 МБ ОЗУ, песочница миниатюр от сбоев кодеков, атомарное сохранение настроек и полностью локальная работа (<a href="../../PRIVACY.md">Приватность</a>).</td>
</tr>
</table>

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
