<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer Logo">

# rs-explorer

**Ein originalgetreuer, ultraschneller, niemals einfrierender Windows-Datei-Explorer — in reinem Rust + GPUI neu geschrieben.**

[简体中文](../../README.md) · [English](README.en.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · **Deutsch** · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](README.en.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` ruft native Windows-APIs direkt über Microsofts offizielles [`windows-rs`](https://github.com/microsoft/windows-rs) auf und rendert mit [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition) eine 1:1-Windows-11-Oberfläche mit minimalem Speicherbedarf und 0 ms UI-Thread-Blockierung.

## ⚡ Leistungsmessung (`release` `bench-probe` + E2E)

| Metrik | rs-explorer | Standard-Windows-Explorer |
| --- | --- | --- |
| Streaming-Load `C:\Windows\System32` (4.730 Einträge) | **11,55 ms** (Median aus 3 Läufen) | Spürbares Stocken & verzögerte Spalten |
| Natürliche Sortierung / Filter bei 100.000 Einträgen | **200,4 ms** / **36,0 ms** | Mehrssekündige Hänger |
| UI-Hauptthread-Blockierung (I/O, COM, SMB/USB) | **0 ms** (vollständig asynchron + Generation-Token) | COM/Shell-Kopplung blockiert das Fenster |
| Leerlauf-CPU / Desktop-RAM (E2E Working Set) | **0 %** / **ca. 62,6 MB** | Mehrere Prozesse + WinUI-Overhead |
| `C:\` Vollsuche ohne Admin/Everything | Erster Treffer **4,00 ms** / 3-Gram-Index **0,48 ms** (10,99 MB) | Langsamer Indexdienst / Rekursion |

## ✨ Kernfunktionen

- **Niemals einfrieren**: `FindFirstFileExW(FIND_FIRST_EX_LARGE_FETCH)`, `ReadDirectoryChangesW`, dedizierter COM-STA-Thread und sofortiger Generation-Token-Abbruch pro Tab.
- **1:1 Windows-11-Treue & schreibgeschützte Übernahme**: Übernimmt bestehende Windows-Einstellungen, Schnellzugriff, Zuletzt verwendet, OneDrive und WSL-Distributionen unverändert. 8 Ansichtsmodi, Vorschau-/Detailbereich, 2-stufiges GPUI-Kontextmenü und 7 externe JSON-Sprachdateien.
- **4-stufige Everything- & Flow-Launcher-Suche**: NTFS-`$MFT` + optionales Everything IPC + eingebauter Rust-3-Gram-Index (`< 1 ms`) + paralleler Low-Priority-Scanner; erweitertes Suchpanel (`Ctrl+Shift+F`/`Ctrl+K`) mit `ext:`, `!not`, `a|b`, `size:`, `dm:`, `path:`, `regex:` und Fuzzy-Scoring.
- **Austauschbare JSON-Skins & Datenschutz**: Natives `MicaAlt`, keinerlei Telemetrie ([PRIVACY.md](../../PRIVACY.md)), [Code-Signing-Richtlinie](../../docs/CODE_SIGNING.md), [Update-Leitfaden](../../docs/guide/settings/updates.md), [THIRD-PARTY-NOTICES.txt](../../THIRD-PARTY-NOTICES.txt).

## 🔧 Kompilieren & Testen

```powershell
cargo run -p rs-explorer-app
cargo t
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo run --release -p bench-probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 📄 Lizenz

`rs-explorer` ist freie Software unter der [GNU Affero General Public License](../../LICENSE) v3.0 oder neuer (`AGPL-3.0-or-later`). Beiträge und Pull Requests sind herzlich willkommen ([CONTRIBUTING.md](../../CONTRIBUTING.md)).
