# Privacy Policy

**English** · [简体中文](docs/zh-CN/PRIVACY.md)

`rs-explorer` performs all directory browsing, search indexing (including NTFS `$MFT`, 3-Gram `InstantIndex`, and streaming search), icon/thumbnail extraction, preview rendering, skin loading, and settings persistence strictly on your local machine.

- **Zero Telemetry & Zero Tracking**: `rs-explorer` contains no usage analytics, advertising SDKs, device fingerprinting, or automatic crash reporting.
- **Local-Only Data**: Settings (`%APPDATA%\rs-explorer\config.json`), custom skins (`%APPDATA%\rs-explorer\themes\`), compact per-user SID-isolated search snapshots (preferentially stored on a non-`C:` fixed drive at `<Drive>:\.rs-explorer-cache\<sid_hash_16>\indexes\`, falling back to `%LOCALAPPDATA%\rs-explorer\indexes\` on `C:`-only hosts), and favorites remain strictly on your device. File names, paths, contents, usernames, and browsing history are never uploaded.
- **Read-Only Inheritance of Windows Preferences**: `rs-explorer` reads native Windows Explorer preferences, Quick Access, Recent files, Libraries, and ShellBags locally in read-only mode without altering or transmitting them.

## Network Features and User Controls

| Feature | When it connects, recipients, and data sent | Controls |
| --- | --- | --- |
| Everyday browsing & local search | **No internet connection** (accesses only local drives or LAN UNC/SMB paths you explicitly open). | Runs 100% offline by default. |
| External links & issue reports | Only when you explicitly click repository, Release, Issue, or Discussion links in your browser. Public posts are governed by GitHub's privacy policy. | Strictly user-initiated; diagnostics copy is automatically sanitized before pasting. |
| Update check & OTA downloads (`Settings -> General` / `About`) | When `Check for updates automatically` is enabled (configurable in `Settings -> General`), performs one delayed quiet HTTPS GET (`TLS 1.2+`) on interactive release launch to `https://api.github.com/repos/showkw/rs-explorer/releases/latest` with zero local files, usernames, or device identifiers. Binary OTA packages and `SHA256SUMS.txt` are downloaded **only after you explicitly click Download**, strictly from allowlisted official GitHub CDN hosts, and installed only after SHA-256 verification and explicit confirmation. See [docs/guide/settings/updates.md](docs/guide/settings/updates.md). | Turn off `Check for updates automatically` in `Settings -> General` for 100% offline operation; click `Skip version` to silence a release. |

Third-party privacy statements:
- GitHub hosting, Releases, and Issues: [GitHub General Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)

Privacy questions can be raised via [GitHub Issues](https://github.com/showkw/rs-explorer/issues), or privately via [GitHub Security Advisories](https://github.com/showkw/rs-explorer/security/advisories/new).
