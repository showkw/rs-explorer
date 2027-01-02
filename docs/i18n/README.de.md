<div align="center">

<img src="../../assets/rs-explorer.png" width="112" height="112" alt="rs-explorer Logo">

# rs-explorer

**Ein originalgetreuer, ultraschneller, niemals einfrierender Windows-Datei-Explorer — in reinem Rust + GPUI neu geschrieben.**

[English](../../README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · **Deutsch** · [Русский](README.ru.md)

[![CI](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml/badge.svg)](https://github.com/showkw/rs-explorer/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64%20%C2%B7%20ARM64)-0078D4)](../../README.md#-system-requirements)
[![License](https://img.shields.io/badge/License-AGPL--3.0--or--later-A42E2B?logo=gnu&logoColor=white)](../../LICENSE)
[![Follow @ishowkw](https://img.shields.io/badge/Build%20in%20Public-%40ishowkw-000000?logo=x&logoColor=white)](https://x.com/ishowkw)

<br><br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/hero-dark.png">
  <img src="../images/hero-light.png" width="820" alt="rs-explorer Oberfläche unter Windows 11">
</picture>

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
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/stream-scroll.gif"><img src="../images/demos/stream-scroll-light.gif" width="380" alt="9,8 ms System32-Laden"></picture><br><b>⚡ Niemals einfrieren</b><br>Verzeichnisse, Miniaturbilder und Shell-Erweiterungen laufen asynchron — 4.726 System32-Einträge laden in 9,80 ms.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/search-studio.gif"><img src="../images/demos/search-studio-light.gif" width="380" alt="0,35 ms Vollsuche"></picture><br><b>🔍 0,35 ms Laufwerkssuche</b><br>Ohne Adminrechte oder Everything: eingebauter 3-Gram-Index, Everything-Syntax und Klick-Suchtipps.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/quicklook.gif"><img src="../images/demos/quicklook-light.gif" width="380" alt="Space Quick Look"></picture><br><b>👁️ Quick Look &amp; Live-Miniaturbilder</b><br>Sandbox-isolierte Foto-/Video-/PDF-Miniaturbilder, EXIF, 20+ Sprachen Highlighting, Markdown &amp; <kbd>Space</kbd> Quick Look.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/archive-browse.gif"><img src="../images/demos/archive-browse-light.gif" width="380" alt="Archive ohne Entpacken öffnen"></picture><br><b>📦 Archive direkt durchsuchen</b><br><code>.zip</code> / <code>.tar</code> / <code>.7z</code> / <code>.rar</code> wie normale Ordner öffnen mit Zip-Slip-Schutz und Ein-Klick-Entpacken.</td>
</tr>
<tr>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/context-menu.gif"><img src="../images/demos/context-menu-light.gif" width="380" alt="Sprungfreies Fluent-Menü"></picture><br><b>🖱️ 0px-Sprungfreies Menü &amp; OLE Drag-and-Drop</b><br>Ankerfixiertes 0ms-Kontextmenü, 8 Ansichten und fensterübergreifendes natives OLE-Drag-and-Drop.</td>
<td width="50%" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/undo-transfer.gif"><img src="../images/demos/undo-transfer-light.gif" width="380" alt="Papierkorb Ctrl+Z Wiederherstellung"></picture><br><b>♻️ Papierkorb-<code>Ctrl+Z</code> &amp; System-Tray</b><br>Atomares Wiederherstellen, schneller asynchroner Kopier-Engine, System-Tray-Modus und Autostart ohne UAC.</td>
</tr>
<tr>
<td colspan="2" align="center" valign="top"><picture><source media="(prefers-color-scheme: dark)" srcset="../images/demos/settings-themes.gif"><img src="../images/demos/settings-themes-light.gif" width="780" alt="Einstellungen, Skins und 7 Sprachen"></picture><br><b>🎨 Skins, Einstellungen, 7 Sprachen live &amp; keine Telemetrie</b><br>Sofortiger JSON-Skin- und Sprachwechsel ohne Neustart; rein lesende Übernahme deiner Windows-Einstellungen (<a href="../../PRIVACY.md">Datenschutz</a>).</td>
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
