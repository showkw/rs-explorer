# Updates

**English** · [简体中文](../../zh-CN/guide/settings/updates.md)

This guide explains `rs-explorer`'s Semantic Versioning policy, built-in SHA-256 remote OTA updater, Windows distribution formats, mandatory security gates, and local configuration safety.

> [!NOTE]
> **v1.0.0+ In-App SHA-256 OTA**: `rs-explorer` ships 4 official Windows formats for both `x64` and `ARM64` (`.msi`, `-setup.exe`, `-portable.exe`, `-portable.zip`) plus `SHA256SUMS.txt` on [GitHub Releases](https://github.com/showkw/rs-explorer/releases). The app performs zero telemetry and downloads or installs updates **only when you click confirm**.

---

## 1. Semantic Versioning Policy (SemVer 2.0.0)

Starting with **`v1.0.0`**, releases follow strict [SemVer 2.0.0](https://semver.org/):

- **`PATCH` (`1.0.x`)**: Merged bug fixes, crash/security patches, and stability updates.
- **`MINOR` (`1.x.0`)**: Major new backward-compatible capabilities and UI/engine enhancements.
- **`MAJOR` (`x.0.0`)**: Breaking architectural refactors or incompatible schema/platform changes.

## 2. Update Settings (`Settings -> General` & `About`)

All update preferences are stored locally with `#[serde(default)]` in `%APPDATA%\rs-explorer\config.json`:

- **Check for updates automatically**: Performs a single delayed (4s) zero-telemetry HTTPS check on interactive release launch. Turn it off anytime for 100% offline operation; manual checks remain available under **Settings -> About -> Check for updates**.
- **Non-intrusive notification bar**: Displays a slim 1-line bar above the status bar with **Download update**, **Release notes**, **Skip version**, and dismiss — never modal and never steals focus.
- **Development / E2E builds**: Debug builds, `RS_EXPLORER_NO_IPC=1`, and `--separate-process` sessions skip automatic startup update checks.

## 3. Distribution Modes & In-App OTA Handoff

`rs-explorer` detects its installation mode off the UI thread via isolated per-user registry markers (`HKCU\Software\rs-explorer\Install\{Msi,Setup}`):

- **Inno Setup Installer (`-setup.exe`)**: Downloads the matching architecture `-setup.exe`, verifies SHA-256, and launches `/SILENT /SP- /CLOSEAPPLICATIONS /NORESTARTAPPLICATIONS /OTA_RELAUNCH` upon confirmation.
- **Windows Installer (`.msi`)**: Downloads the matching architecture `.msi`, verifies SHA-256, and launches trusted `System32\msiexec.exe /i <msi> /passive OTA_RELAUNCH=1` upon confirmation.
- **Portable Executable (`-portable.exe` / `-portable.zip`)**: Downloads the matching `-portable.exe`, verifies SHA-256, performs a script-free atomic NTFS `MoveFileExW` swap with automatic rollback protection, and relaunches with a verified `--post-ota-wait=<pid>:<creation_ft>` handoff that cleans up `.rs-explorer-ota.old` once the retiring process exits.

## 4. Mandatory Security Gates (Fail-Closed)

Every OTA update enforces all of the following gates before touching any executable:

1. **Strict Anti-Rollback & Release Binding**: Only SemVer 2.0.0 tags strictly newer than the running binary are accepted, and every asset filename + download URL (including `SHA256SUMS.txt`) must bind verbatim to that exact `tag_name`.
2. **TLS 1.2+ & Manual Redirect Host Allowlist**: WinHTTP runs with `WINHTTP_OPTION_REDIRECT_POLICY_NEVER` and validates every redirect hop against `github.com`, `api.github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`, and `github-releases.githubusercontent.com`.
3. **Mandatory Pure-Rust SHA-256 Verification**: Downloads stream into a private non-inherited DACL directory under `SHGetKnownFolderPath(FOLDERID_LocalAppData)\rs-explorer\updates\<tag>` and are compared in constant time against `SHA256SUMS.txt`.
4. **Handle-Locked Zero-TOCTOU Pre-Execution Check**: Right before launching an installer or swapping a portable binary, `rs-explorer` locks the file (`FILE_SHARE_READ`, `FILE_FLAG_OPEN_REPARSE_POINT`, `nNumberOfLinks == 1`), verifies current-user ownership + protected DACL, and recomputes its SHA-256 hash directly from the locked handle.

## 5. Upgrade, Downgrade & Data Safety

- **Zero-Destruction Upgrades**: Upgrading never alters or clears native Windows Explorer settings, Quick Access, Recent files, Favorites, or `desktop.ini` traces.
- **Atomic Config Preservation**: `%APPDATA%\rs-explorer\config.json` (plus `.bak`) and `%APPDATA%\rs-explorer\themes\` carry forward cleanly across releases.

> [!WARNING]
> Before manually downgrading to an older release, back up `%APPDATA%\rs-explorer\config.json` — older versions may drop newly introduced optional fields when saving settings.

## 6. Manual Verification

1. Open [GitHub Releases](https://github.com/showkw/rs-explorer/releases).
2. Download your preferred format (`-setup.exe`, `.msi`, `-portable.exe`, or `-portable.zip`) for `x64` or `arm64`, along with `SHA256SUMS.txt`.
3. Verify the SHA-256 digest in PowerShell:

```powershell
Get-FileHash .\rs-explorer-v1.0.0-x64.msi -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```
