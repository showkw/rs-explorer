<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer Logo">

# rs-explorer

**Ein originalgetreuer, ultraschneller, niemals einfrierender Windows-Datei-Explorer — in reinem Rust + GPUI neu geschrieben.**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · **Deutsch** · [Русский](README.ru.md)

[![Release](https://img.shields.io/github/v/release/showkw/rs-explorer?include_prereleases&sort=semver&label=Release&color=2f80ed)](https://github.com/showkw/rs-explorer/releases)
[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)

</div>

---

`rs-explorer` ruft native Windows-APIs direkt über Microsofts offizielles [`windows-rs`](https://github.com/microsoft/windows-rs) auf und rendert mit [GPUI](https://www.gpui.rs/) (Direct3D 11 / DirectWrite / DirectComposition) eine 1:1-Windows-11-Oberfläche mit minimalem Speicherbedarf und 0 ms UI-Thread-Blockierung.

## ⚡ Leistungsmessung (`release` `bench-probe` + E2E)

| Metrik | rs-explorer | Standard-Windows-Explorer |
| --- | --- | --- |
| Streaming-Load `C:\Windows\System32` (4.726 Einträge) | **9,80 ms** (Median aus 3 Läufen) | Spürbares Stocken & verzögerte Spalten |
| Natürliche Sortierung / Filter bei 100.000 Einträgen | **156,8 ms** / **19,5 ms** | Mehrssekündige Hänger |
| UI-Hauptthread-Blockierung (I/O, COM, SMB/USB) | **0 ms** (vollständig asynchron + Generation-Token) | COM/Shell-Kopplung blockiert das Fenster |
| Leerlauf-CPU / Desktop-RAM (E2E Working Set) | **0 %** / **ca. 62,6 MB** | Mehrere Prozesse + WinUI-Overhead |
| `C:\` Vollsuche ohne Admin/Everything | Erster Treffer **4,00 ms** / 3-Gram-Index **0,35 ms** (10,99 MB) | Langsamer Indexdienst / Rekursion |

## ✨ Kernfunktionen

<table>
<tr>
<td width="50%" valign="top"><b>⚡ Niemals einfrieren</b><br>Verzeichnislisten, Miniaturbilder, Vorschauen und Shell-Erweiterungen laufen komplett im Hintergrund — langsame Laufwerke blockieren das Fenster nie.</td>
<td width="50%" valign="top"><b>🪟 1:1 Windows-11-Treue</b><br>Übernimmt deine Explorer-Einstellungen, Schnellzugriff, Bibliotheken, OneDrive-Statussymbole und WSL-Distributionen rein lesend ohne Daten zu verändern.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🔍 Suche unter 1 ms</b><br>Ohne Adminrechte oder Drittanbieter-Tools: eingebauter Leichtgewichts-Index mit Everything-Syntax, unscharfer Suche und Sofort-Treffern.</td>
<td width="50%" valign="top"><b>🖱️ Zweistufiges Fluent-Kontextmenü</b><br>0ms-Sofortmenü plus vollständige Win32-Erweiterungen (BitLocker, 7-Zip, Git) unter „Weitere Optionen“, abdockbare Tabs und direkte <code>.lnk</code>-Navigation.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>📦 Archive direkt öffnen &amp; schneller Transfer</b><br>Durchsuche <code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> ohne Entpacken; integrierte asynchrone Kopier-/Verschiebe-Engine mit Pause, Konfliktlösung und Speed-Kurve.</td>
<td width="50%" valign="top"><b>👁️ 8 Ansichten &amp; vielseitige Vorschau</b><br>Gruppierung, Rahmen-Mehrfachauswahl und 128px-Icons; EXIF, Medien-Metadaten, Syntax-Highlighting für 20+ Sprachen, Markdown und <kbd>Space</kbd> Quick Look.</td>
</tr>
<tr>
<td width="50%" valign="top"><b>🎨 Skins, Einstellungen &amp; 7 Sprachen</b><br>Ein-Klick-Theme/JSON-Skin-Wechsel in der Titelleiste mit automatischem Hochkontrast; zweispaltige Einstellungen mit Live-Sprachwechsel.</td>
<td width="50%" valign="top"><b>🛡️ Schlank, absturzsicher &amp; keine Telemetrie</b><br>Ca. 65 MB RAM, isolierte Miniaturbild-Sandbox, atomares Speichern der Konfiguration und 100 % lokaler Betrieb (<a href="../../PRIVACY.md">Datenschutz</a>).</td>
</tr>
</table>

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
