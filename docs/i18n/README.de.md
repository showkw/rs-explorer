<div align="center">

# rs-explorer

**Ein originalgetreuer, extrem schneller und niemals einfrierender Windows-Datei-Explorer — von Grund auf neu in Rust mit GPUI geschrieben.**

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-blue.svg)](../../LICENSE)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)

[English](../../README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | **Deutsch** | [Русский](README.ru.md)

</div>

---

## Warum rs-explorer?

Der klassische Windows-Datei-Explorer leidet unter jahrzehntealter COM/Shell-Kopplung und mehrschichtigem WinUI-Overhead: weiße Tabs beim Verzeichniswechsel, träge Kontextmenüs, eingefrorene Fenster bei langsamen Netzlaufwerken oder USB-Sticks und langsame Suche. Viele Alternativen setzen entweder auf speicherhungriges WebView/Electron oder greifen invasiv in die Windows-Taskleiste ein.

`rs-explorer` verfolgt genau ein Ziel: **einen originalgetreuen, sofort vertrauten, reaktionsschnellen, niemals einfrierenden und äußerst ressourcenschonenden Windows-Datei-Explorer in reinem Rust + GPUI (Direct3D 11 / DirectWrite / DirectComposition).**

## Zentrale Architekturprinzipien

- **Niemals einfrieren (Zero UI-Thread Blocking)**: Verzeichnis-Enumeration, Laufwerksabfragen, Dateisystem-Überwachung, Konfigurationsspeicherung, Skin-Scans und Windows-COM/Shell-Aufrufe laufen vollständig außerhalb des GPUI-Render-Threads. Pro-Tab-Generation-Tokens brechen veraltete Ladevorgänge sofort ab; `crossbeam_channel::Select::ready` sorgt für 0 % CPU-Last im Leerlauf.
- **Maximale Geschwindigkeit & minimaler Speicher**: Direkte Win32-Streaming-Aufrufe via `FindFirstFileExW` (`FindExInfoBasic` + `FIND_FIRST_EX_LARGE_FETCH`) kombiniert mit `uniform_list`-UI-Virtualisierung halten selbst Ordner mit über 100.000 Einträgen butterweich.
- **Originalgetreue Windows-11-23H2-Oberfläche + austauschbare Skins**: Natives DWM `MicaAlt` (kompatibel mit Remote-Desktop und Bildschirmaufnahmen), `Segoe Fluent Icons`, zwischengespeicherte echte Win32-Datei-/Laufwerkssymbole, integrierte Tableiste, editierbare Breadcrumb-Adressleiste, Laufwerks-Belegungsbalken und automatischer Hell-/Dunkelmodus. Eigene JSON-Skins lassen sich in `%APPDATA%\rs-explorer\themes\` ablegen und im Betrieb wechseln ([docs/THEMING.md](../THEMING.md)).
- **Dual-Engine-Suche nach dem Everything-Prinzip**: Sofortige Ordnerfilterung plus Tiefensuche per `Enter` — nutzt bei vorhandenen Volume-Leserechten einen kompakten NTFS-`$MFT`-Index (`FSCTL_QUERY_USN_JOURNAL` + `FSCTL_ENUM_USN_DATA` + inkrementelles `FSCTL_READ_USN_JOURNAL`) im Speicher und fällt ohne Admin-Rechte oder auf exFAT/SMB nahtlos auf eine abbrechbare Streaming-Rekursivsuche zurück (Mehrwort-UND, `ext:pdf` / `*.rs`).
- **Zurückhaltend & absturzsicher**: Keine Übernahme der Taskleiste oder Dateizuordnungen. Konfigurationen werden atomar (`.tmp` + `sync_all` + `.bak`) gespeichert; Release-Builds behalten `panic = "unwind"`, sodass ein Worker-Fehler niemals das Hauptfenster beendet.

## Workspace-Struktur

Details zu Modul- und Qualitätsregeln finden sich in [ARCHITECTURE.md](../../ARCHITECTURE.md) und [AGENTS.md](../../AGENTS.md).

| Crate | Verantwortung |
| :--- | :--- |
| `crates/rs-explorer-core` | Win32-Streaming-Enumeration, Pro-Tab-Loader, Trailing-Edge-Watcher, natürliche Sortierung, atomare Config, austauschbare Skins, NTFS-`$MFT`- & Streaming-Suche |
| `crates/rs-explorer-view` | GPUI-freie Zustandsmaschine (Tabs, Verlauf, Breadcrumbs, Sortierung/Filter, Mehrfachauswahl) mit Millisekunden-Unit-Tests |
| `crates/rs-explorer-shell` | Dedizierter COM-STA-Thread: natives `IContextMenu`, `CF_HDROP`-Zwischenablage, Papierkorb/Löschen, Eigenschaften, Terminal-Start, Win32-Icon-Extraktion |
| `crates/rs-explorer-app` | Schlanke GPUI-D3D11 + DirectComposition Windows-Desktop-App |
| `crates/rs-explorer-e2e` | Vollständige automatisierte E2E-Testsuite (FS, Suche, COM-STA-Zwischenablage/Löschen/Icons, echter Fensterstart/Speicher/`WM_CLOSE`) |
| `tools/bench-probe` | Quantitative Benchmark-Sonde für echte Verzeichnis-Enumeration und 100k-Sortier-/Filter-Latenz |

## Schnellstart

- Voraussetzungen: Windows 10 22H2 / Windows 11 (x64), Rust `1.100+` (MSVC) und Windows SDK (siehe [docs/BUILD.md](../BUILD.md)).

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

## Wichtige Tastenkürzel

| Tastenkürzel | Aktion |
| :--- | :--- |
| `Ctrl+T` / `Ctrl+W` / `Ctrl+Tab` | Neuer Tab / Tab schließen / Nächster Tab |
| `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` | Zurück / Vorwärts / Übergeordneter Ordner |
| `Ctrl+L` / `Alt+D` / `Ctrl+F` | Adressleiste bearbeiten / Filter & Tiefensuche fokussieren |
| `F5` / `Ctrl+Shift+N` / `F2` / `Enter` | Aktualisieren / Neuer Ordner / Umbenennen (ohne Dateiendung) / Öffnen |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+A` | Kopieren / Ausschneiden / Einfügen (`CF_HDROP`) / Alles auswählen |
| `Delete` / `Shift+Delete` / `Alt+Enter` | In den Papierkorb / Dauerhaft löschen / Eigenschaften |
| `Ctrl+H` / `Ctrl+Shift+T` | Versteckte Elemente umschalten / Terminal hier öffnen |

## Roadmap, Beiträge & Lizenz

- Roadmap: [ROADMAP.md](../../ROADMAP.md) · Beitragsrichtlinien: [CONTRIBUTING.md](../../CONTRIBUTING.md)
- Lizenziert unter **MIT + NO CLAUDE License (MITNC-1.0)** — vollständiger Text in [LICENSE](../../LICENSE).
