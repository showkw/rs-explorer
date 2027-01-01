<div align="center">

# rs-explorer

**Аутентичный, сверхбыстрый и никогда не зависающий Проводник Windows, написанный с нуля на Rust + GPUI.**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Deutsch](README.de.md) | **Русский**

</div>

---

## Зачем нужен rs-explorer?

Встроенный Проводник Windows страдает от многолетней связанности COM/Shell и накладных расходов WinUI: белые экраны при переключении вкладок, медленное контекстное меню, зависание окна при обращении к медленным сетевым дискам или флешкам и медленный поиск. Многие альтернативы используют тяжёлый WebView/Electron либо агрессивно подменяют панель задач и системную оболочку.

У `rs-explorer` одна цель: **воссоздать привычный, максимально отзывчивый, не зависающий и предельно лёгкий Проводник Windows на чистом Rust + GPUI (Direct3D 11 / DirectWrite / DirectComposition).**

## Ключевые инженерные принципы

- **Никаких зависаний (0 блокировок в UI-потоке)**: чтение каталогов, опрос дисков, наблюдение за файлами, запись конфигурации, сканирование тем и вызовы COM/Shell полностью вынесены в фоновые потоки. Токены поколений по каждой вкладке мгновенно отменяют устаревшие запросы, а `crossbeam_channel::Select::ready` обеспечивает 0 % нагрузки на CPU в простое.
- **Максимальная производительность и минимум памяти**: потоковое перечисление через Win32 `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) и виртуализация списка `uniform_list` обеспечивают плавную прокрутку даже в папках со 100 000+ файлами.
- **Аутентичный UI Windows 11 23H2 + сменные скины**: нативный DWM `MicaAlt` (не ломает удалённый рабочий стол и запись экрана), `Segoe Fluent Icons`, кэшированные реальные системные значки Win32, встроенная панель вкладок, редактируемая строка пути с «хлебными крошками», индикаторы заполнения дисков и автопереключение светлой/тёмной темы. Пользовательские JSON-скины загружаются из `%APPDATA%\rs-explorer\themes\` ([docs/THEMING.md](../THEMING.md)).
- **Двухдвижковый поиск в стиле Everything**: мгновенная фильтрация текущей папки и глубокий поиск по `Enter`. При наличии прав на чтение тома NTFS используется компактный индекс `$MFT` (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + инкрементальная синхронизация `FSCTL_READ_USN_JOURNAL`) в памяти; без прав администратора или на exFAT/SMB поиск автоматически переключается на потоковый рекурсивный обход с мгновенной отменой (поддержка нескольких слов, `ext:pdf` / `*.rs`).
- **Сдержанность и отказоустойчивость**: не захватывает панель задач и файловые ассоциации; конфигурация сохраняется атомарно (`.tmp` + `sync_all` + `.bak`); в Release-сборках сохраняется `panic = "unwind"`, чтобы сбой фоновой задачи никогда не закрывал главное окно.

## Архитектура Workspace

Подробности см. в [ARCHITECTURE.md](../../ARCHITECTURE.md) и [AGENTS.md](../../AGENTS.md).

| Crate | Назначение |
| :--- | :--- |
| `crates/rs-explorer-core` | Потоковое перечисление Win32, загрузчик по вкладкам, trailing-edge watcher, естественная сортировка, атомарный конфиг, скины, поиск NTFS `$MFT` + рекурсивный |
| `crates/rs-explorer-view` | Чистая машина состояний без GPUI (вкладки, история, путь, сортировка/фильтрация, множественное выделение) с быстрыми модульными тестами |
| `crates/rs-explorer-shell` | Выделенный поток COM STA: системное меню `IContextMenu`, буфер обмена `CF_HDROP`, Корзина/удаление, Свойства, запуск терминала, извлечение значков Win32 |
| `crates/rs-explorer-app` | Тонкий десктопный клиент Windows на GPUI D3D11 + DirectComposition |
| `crates/rs-explorer-e2e` | Полный автоматический E2E-набор (FS, поиск, COM STA буфер обмена/удаление/значки, запуск реального окна, память и `WM_CLOSE`) |
| `tools/bench-probe` | Инструмент замера пропускной способности чтения каталогов и задержки сортировки/фильтрации 100 тыс. элементов |

## Быстрый старт

- Требования: Windows 10 22H2 / Windows 11 (x64), Rust `1.100+` (MSVC) и Windows SDK (ускорение сборки: [docs/BUILD.md](../BUILD.md)).

```powershell
cargo run -p rs-explorer-app
cargo t
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
cargo build --release -p rs-explorer-app
```

## Горячие клавиши

| Сочетание | Действие |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` | Новая вкладка / Закрыть вкладку / Следующая вкладка |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | Назад / Вперёд / Вверх на уровень |
| `Ctrl+L` / `Alt+D` / `Ctrl+F` | Редактировать адресную строку / Фильтр и глубокий поиск |
| `F5` / `Ctrl+Shift+N` / `F2` / `Enter` | Обновить / Новая папка / Переименовать (без расширения) / Открыть |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | Копировать / Вырезать / Вставить (`CF_HDROP`) / Выделить всё |
| `Delete` / `Shift+Delete` / `Alt+Enter` | В Корзину / Удалить навсегда / Свойства |
| `Ctrl+H` / `Ctrl+Shift+T` | Показать/скрыть скрытые файлы / Открыть терминал здесь |

## Дорожная карта, участие и лицензия

- Дорожная карта: [ROADMAP.md](../../ROADMAP.md) · Руководство участника: [CONTRIBUTING.md](../../CONTRIBUTING.md)
- Распространяется по лицензии **MIT + NO CLAUDE License (MITNC-1.0)** — полный текст в [LICENSE](../../LICENSE).
