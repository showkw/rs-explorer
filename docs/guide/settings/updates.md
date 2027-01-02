# Updates

**English** · [简体中文](../../zh-CN/guide/settings/updates.md)

This guide explains `rs-explorer`'s release channels, manual zero-telemetry update checking, integrity & signature verification rules, and local configuration protection during upgrades or downgrades.

> [!NOTE]
> **Current Model (v0.1.x)**: `rs-explorer` distributes portable ZIP archives + `SHA256SUMS.txt` on [GitHub Releases](https://github.com/showkw/rs-explorer/releases). Background auto-updates are **disabled** — the app makes **zero automatic network requests**. You can check for updates strictly on demand via **Settings -> About -> Check for updates** (WinHTTP TLS 1.2+, SemVer 2.0.0 anti-rollback, strict official GitHub URL validation).

---

## 1. Update Settings Roadmap (Settings -> Updates)

When optional in-app download/install is enabled in future installer/WinGet builds, every setting remains opt-in and stored with `#[serde(default)]` in `%APPDATA%\rs-explorer\config.json`:

- **Check for updates automatically**: Can be turned completely off so network checks happen only on manual click.
- **Non-intrusive notification**: Shows a subtle status-bar badge once per release (with "Skip this version") — never steals focus or interrupts file operations.
- **Release channels**: **Stable** (default, SemVer releases) and **Beta** (opt-in prereleases).
- **Download routes**: **GitHub Direct** (no third-party proxy) or optional user-configured HTTPS mirror/proxy.

## 2. Build Modes

- **Development builds (`dev` / local source)**: Skip automatic update checks.
- **Portable ZIP (current default)**: Displays version diff & official release URL so you manually verify `SHA256SUMS.txt` and replace files; never silently mutates its own executable.
- **Installer / WinGet / MSIX (planned)**: Resumable download into `%LOCALAPPDATA%\rs-explorer\updates\` with cryptographic & Authenticode verification before user-confirmed restart.

## 3. Mandatory Verification Gates

> [!IMPORTANT]
> Any third-party download proxy sees your IP address and requested public URL. Choose direct GitHub Releases whenever zero-intermediary transfers are desired.

All update paths enforce the same non-negotiable gates:

1. **Strict Anti-Rollback**: Only SemVer 2.0.0 versions strictly newer than the running binary are accepted.
2. **SHA-256 Integrity**: Downloaded packages must match `SHA256SUMS.txt` before extraction or replacement.
3. **Cryptographic & Authenticode Verification**: Release URLs must strictly match `https://github.com/showkw/rs-explorer/`; once Authenticode signing is active (see [docs/CODE_SIGNING.md](../../CODE_SIGNING.md)), Windows signature chains and RFC 3161 timestamps are verified prior to installation.
4. **File-Lock Resilience**: If `rs-explorer.exe` is locked by another process, the update fails safely with clear guidance while leaving the existing installation intact.

## 4. Upgrade, Downgrade & Data Safety

- **Zero-Destruction Upgrades**: Upgrading `rs-explorer` never alters or clears your native Windows Explorer settings, Quick Access, Recent files, Favorites, or `desktop.ini` traces.
- **Atomic Config Preservation**: `%APPDATA%\rs-explorer\config.json` (plus `.bak` backup) and `%APPDATA%\rs-explorer\themes\` carry forward cleanly across releases.

> [!WARNING]
> Before manually downgrading to an older release, back up `%APPDATA%\rs-explorer\config.json` — older versions may drop newly introduced optional fields when saving settings.

## 5. Manual Update & Checksum Verification

1. Open official releases: [https://github.com/showkw/rs-explorer/releases](https://github.com/showkw/rs-explorer/releases)
2. Download the matching portable `.zip` (`x86_64-pc-windows-msvc` or `aarch64-pc-windows-msvc`) and `SHA256SUMS.txt`.
3. Verify SHA-256 in PowerShell before extracting over your folder:

```powershell
Get-FileHash .\rs-explorer-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```
