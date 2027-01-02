<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="Логотип rs-explorer">

# rs-explorer

**Аутентичный, сверхбыстрый и никогда не зависающий проводник Windows, написанный с нуля на Rust + GPUI.**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [Deutsch](README.de.md) · **Русский**

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="820" alt="Интерфейс rs-explorer в Windows 11">
</picture>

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
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/stream-scroll.gif"><img src="../images/demos/stream-scroll-light.gif" width="380" alt="Загрузка System32 за 9,8 мс"></picture><br><b>⚡ Никаких зависаний</b><br>Фоновое чтение, миниатюры и расширения Shell — 4 726 элементов System32 открываются за 9,80 мс.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/search-studio.gif"><img src="../images/demos/search-studio-light.gif" width="380" alt="Поиск за 0,35 мс"></picture><br><b>🔍 Поиск за 0,35 мс без Everything и UAC</b><br>Встроенный 3-Gram индекс, синтаксис Everything, нечёткий поиск и подсказки в один клик.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/quicklook.gif"><img src="../images/demos/quicklook-light.gif" width="380" alt="Быстрый просмотр по Space"></picture><br><b>👁️ Quick Look и живые миниатюры</b><br>Изолированные в песочнице миниатюры фото/видео/PDF, EXIF, подсветка 20+ языков, Markdown и <kbd>Space</kbd>.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/archive-browse.gif"><img src="../images/demos/archive-browse-light.gif" width="380" alt="Просмотр архивов без распаковки"></picture><br><b>📦 Архивы без распаковки</b><br>Открывайте <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> как обычные папки с защитой от Zip-Slip.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/context-menu.gif"><img src="../images/demos/context-menu-light.gif" width="380" alt="Меню Fluent без смещения"></picture><br><b>🖱️ Меню без смещения 0px и OLE Drag-and-Drop</b><br>Мгновенное меню 0 мс с фиксацией позиции, 8 видов и межоконное перетаскивание COM OLE.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/undo-transfer.gif"><img src="../images/demos/undo-transfer-light.gif" width="380" alt="Восстановление из корзины Ctrl+Z"></picture><br><b>♻️ Корзина <code>Ctrl+Z</code>, трей и автозапуск</b><br>Атомарное восстановление из корзины, быстрое фоновое копирование, иконка в трее и автозапуск без UAC.</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/settings-themes.gif"><img src="../images/demos/settings-themes-light.gif" width="780" alt="Настройки, скины и 7 языков"></picture><br><b>🎨 Темы, настройки, 7 языков на лету и ноль телеметрии</b><br>Мгновенная смена скинов JSON и 7 языков без перезапуска; чтение настроек Windows без изменений (<a href="../../PRIVACY.md">Приватность</a>).</td>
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
