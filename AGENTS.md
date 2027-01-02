# AGENTS.md — rs-explorer Engineering Standards & Collaboration Guide

**English** · [简体中文](docs/zh-CN/AGENTS.md)

This file is the top-level engineering contract for all human contributors and AI coding assistants working on `rs-explorer`. Before editing specialized areas, also read:

- `.github/AGENTS.md` ([简体中文](docs/zh-CN/GITHUB_AGENTS.md)): CI/CD workflows, SHA-pinned Actions, caching, release & code-signing rules
- `ARCHITECTURE.md` ([简体中文](docs/zh-CN/ARCHITECTURE.md)): Multi-crate layering & zero-blocking data flows
- `ROADMAP.md` ([简体中文](docs/zh-CN/ROADMAP.md)): Full Windows 11 native File Explorer parity checklist
- `docs/BUILD.md` / `docs/THEMING.md` / `docs/CODE_SIGNING.md` / `docs/guide/settings/updates.md` (Simplified Chinese mirrors under `docs/zh-CN/`)

> **Free Software License (`AGPL-3.0-or-later`)**: `rs-explorer` is Free Software licensed under [GNU Affero General Public License v3.0 or later](LICENSE). Community usage, audits, modifications, and Pull Requests are warmly welcomed; derivative works must retain the same Free Software license.

---

## 1. Singular Project Goal

Rebuild a **1:1 faithful, ultra-fast, silky-smooth, never-freezing, ultra-low-footprint Windows File Explorer** from the ground up in **pure Rust + GPUI + Microsoft `windows-rs`**.

- **Windows-Only Native Excellence**: Built strictly for Windows 10 22H2 / Windows 11 (`x64` / `ARM64`) — no cross-platform compromises, no taskbar hijacking, no bundled bloat.
- **1:1 Windows Muscle Memory**: Familiar multi-tab titlebar, breadcrumb address bar, Quick Access / Gallery / OneDrive / This PC / Network / Linux (WSL) sidebar, natural sort, Chinese Pinyin initials jump, custom dual-layer Fluent context menu (zero layout shift), system clipboard interoperability, real Recycle Bin with `Ctrl+Z` restore, native Properties, F2 stem-only rename, and auto-rename on creation.
- **Performance Regressions Are Bugs**: Any change introducing UI-thread blocking, dropped frames, blank-screen stalls, or abnormal RAM/VRAM growth is treated as a defect.

## 2. Non-Negotiable Engineering Iron Laws

1. **Zero UI Main-Thread Blocking (Never Freeze)**
   - Never run directory enumeration, drive capacity queries, file I/O, COM/Shell calls, thumbnail/icon decoding, subprocess launches, or network probes on the GPUI render/event thread.
   - All directory loads, tree expansions, thumbnails, and deep searches must carry monotonic **Generation Tokens** with instant cancellation; slow drives, offline shares, and buggy third-party Shell extensions must be isolated and never stall the UI.
2. **Never Enable Global `panic = "abort"`**
   - Release builds keep `panic = "unwind"` so an exception on a background worker thread fails only that task cleanly without crashing the whole process.
3. **Non-Intrusive Window Materials & Atomic Config**
   - Use only official Windows DWM (`Mica` / `MicaAlt`) APIs; never hook screen-capture pipelines.
   - Persist config by writing `.tmp` + `sync_all()`, keeping `.bak`, and atomically replacing via `MoveFileExW`.
   - **Backward Compatibility**: All new config fields must carry `#[serde(default)]` so older `config.json` and custom skins remain readable.
4. **Zero Toy Code or Fake Data**
   - Never leave `todo!()`, `unimplemented!()`, `dbg!()`, swallowed errors, or hardcoded mock data on production paths; surface errors cleanly in logs and UI feedback.
5. **Docs = Code = Tests (Including Bilingual Sync)**
   - Every architecture adjustment, feature change, benchmark update, config/skin schema change, shortcut, locale key, or search change **must update matching English primary docs AND Simplified Chinese mirrors** (`README.md`, `docs/i18n/README.*.md`, `ARCHITECTURE.md` / `docs/zh-CN/ARCHITECTURE.md`, `ROADMAP.md` / `docs/zh-CN/ROADMAP.md`, `CHANGELOG.md` / `docs/zh-CN/CHANGELOG.md`, `AGENTS.md` / `docs/zh-CN/AGENTS.md`) plus automated tests in the same commit.
   - Whenever `Cargo.toml` / `Cargo.lock` changes, run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1` and commit `THIRD-PARTY-NOTICES.txt`.
6. **Dual-Track Codex + Red-Team Security Audits (Strict 3-Round Convergence Cap)**
   - After each independent feature or milestone, launch **two parallel audits**: **Codex** defensive engineering review (concurrency, memory/handle leaks, Win32/COM boundaries, correctness) **plus** an automated **Red-Team vulnerability audit** (command/arg injection, Unicode bypasses, path/reparse escapes, multi-user ACL/Named Pipe isolation, CWD/PATH hijacking, IPC DoS).
   - **Independent Verification & Rebuttal Duty**: Never blindly accept audit claims; verify every finding against real code and threat boundaries, fix genuine defects, and push back with evidence on theoretical/over-defensive noise.
   - **3-Round Hard Limit**: Each feature's review -> fix/rebuttal -> re-review cycle is capped at **3 rounds maximum**; Round 3 is final convergence.
7. **Read-Only Preservation of Native Windows Traces & External 7-Language JSON**
   - All UI text must reside in `crates/rs-explorer-core/locales/*.json` (7 languages, auto-matched via `GetUserDefaultUILanguage` / `RS_EXPLORER_LANG`); never hardcode UI copy in Rust.
   - Inherit and preserve all native Windows Explorer settings (`HKCU\...\Explorer\Advanced`), Quick Access, Favorites, Recent files, Libraries, WSL distros, ShellBags, and `desktop.ini` strictly read-only — never overwrite or clear native user data.
8. **Desktop Etiquette & Privacy Red Line**
   - **Do Not Disrupt the User's Desktop**: Automated tests must not mutate real system settings or leave orphaned windows/temp directories; close test windows gracefully via `WM_CLOSE`.
   - **Zero Privacy Leaks**: Never commit local usernames, personal directories, installed software inventories, serial numbers, MAC/IP addresses, or credentials into code, tests, docs, or logs; use placeholders (`Contoso`, `tempdir()`).
   - **No Unsolicited UAC Elevation**: Never auto-trigger UAC on developer machines; obtain explicit maintainer/user consent before adding privileged capabilities.
9. **CodeGraph-First Exploration & Originality Compliance**
   - Maintain local `.codegraph/` (gitignored) and use `codegraph explore` / `codegraph sync` before brute-force grepping.
   - All contributions must be original or compatibly licensed with intact attribution in `THIRD-PARTY-NOTICES.txt`.
10. **Bug/Vuln-to-Gate Permanent Anti-Regression Iron Law**
    - Every real user bug and every confirmed Codex/Red-Team vulnerability **must be codified into permanent automated gates** alongside the fix:
      - Functional/platform regressions: `crates/rs-explorer-e2e/tests/e2e_regression_gates.rs` and `e2e_platform_gates.rs`;
      - Red-team security regressions: `crates/rs-explorer-e2e/tests/e2e_redteam_gates.rs` + `e2e_redteam_corpus.rs` + `.semgrep/rs-explorer-security.yml` + `scripts/check-redteam-rules.ps1` + `.github/workflows/security-sast.yml`.

## 3. Workspace Layering & Dependency Direction

```text
crates/rs-explorer-core   → Win32 streaming loader / generation cancel / watcher / natural sort / Pinyin / 7-lang JSON i18n / read-only Win11 prefs, Quick Access, Recent, Libraries, ShellBags & WSL / atomic config / skins / 4-tier instant search / async file transfer / zero-extract archives / syntax highlight & EXIF/media (zero UI deps)
crates/rs-explorer-view   → Pure-Rust headless state machine: tabs / virtual locations / history / breadcrumbs / filter, sort, group / selection / 8 views (zero GPUI deps)
crates/rs-explorer-shell  → Dedicated COM STA worker + --shellguard sandbox: native context menu + 64-bit icons / async IconWorker & ThumbWorker / Recycle Bin Ctrl+Z / clipboard / OLE DnD / Jump List / taskbar identity / System Tray
crates/rs-explorer-app    → Thin GPUI D3D11 + DirectComposition shell (embedded .ico/.rc, zero-shift dual-layer menus, 8 views, Preview/Details/Quick Look, Settings/About)
crates/rs-explorer-e2e    → Automated full E2E verification suite (all crates, COM STA ops, real desktop process window/memory/graceful close, regression & red-team gates)
tools/bench-probe         → Reproducible quantitative benchmark probe (directory load, 100k natural sort & Pinyin filter, full-drive search)
```

**Dependency Rule**: `app -> {view, shell, core}`, `view -> core`, `shell -> core`. Never invert dependencies or pile pure business logic into `app`.

## 4. Code Quality & Size Ceilings

- **File Ceiling**: Each hand-written `.rs` file **≤ 600 physical lines** (split semantically; never cheat by minifying or stripping comments).
- **Directory Ceiling**: Each directory **≤ 10 hand-written `.rs` files** (introduce semantic subdirectories when approaching the ceiling).
- **Unsafe Policy**: `unsafe_op_in_unsafe_fn = "deny"` and `undocumented_unsafe_blocks = "deny"`; every `unsafe` block needs a clear `// SAFETY:` comment and RAII resource guards; `rs-explorer-app`, `rs-explorer-view`, `bench-probe`, and pure parsers must remain at **0 `unsafe`**.
- **CJK & High-DPI First-Class**: Support Chinese Pinyin, UTF-16 paths, >260-char paths (`/` normalized), and physical-DPI icons/thumbnails.
- **Windows Toolchain & Scripts**: Keep `.rust-version` pinned; keep `.ps1` scripts pure ASCII UTF-8 (no BOM) so both Windows PowerShell 5.1 and `pwsh` run cleanly (UTF-8 with BOM only if Chinese text is required).

## 5. Minimum Sufficient Verification Matrix

| Change Scope | Minimum Verification |
| --- | --- |
| Docs / `AGENTS.md` / comments | Verify diff, factual accuracy, and relative links (no Rust rebuild needed) |
| `crates/rs-explorer-core/locales/*.json` | `scripts/check-locales.ps1` + UI spot-check |
| `Cargo.toml` / `Cargo.lock` | `scripts/notices.ps1` + `cargo-deny` + Clippy + unit tests |
| Localized `core` / `view` / `shell` logic | `cargo fmt --all -- --check` + `cargo clippy` + `cargo t` |
| `rs-explorer-app` UI & interactions | `cargo fmt` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo build --profile quick -p rs-explorer-app -p bench-probe` + `cargo e2e` |
| Performance / enumeration / sort / search | Above checks + before/after `bench-probe --dir C:\Windows\System32 --synthetic 100000` |

## 6. Open-Source Collaboration & Supply-Chain Security

- **Community PRs Welcome**: Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening Issues, Discussions, or PRs.
- **Branches & Commits**: Default branch is `master`; create feature branches (`feat/...`, `fix/...`, `perf/...`, `docs/...`) with Conventional Commits. Pushing and release tags (`v*`) require maintainer approval.
- **Semantic Versioning Policy (`v1.0.0+`)**: Follow strict SemVer 2.0.0 — merged bug-fix releases increment `PATCH` (`1.0.x`), major backward-compatible feature releases increment `MINOR` (`1.x.0`), and breaking architectural refactors increment `MAJOR` (`x.0.0`). Every official release builds 4 Windows formats for both `x64` and `ARM64` (`-setup.exe`, `.msi`, `-portable.exe`, `-portable.zip`) plus unified `SHA256SUMS.txt`.
- **Supply-Chain Defense**: CI enforces least-privilege SHA-pinned Actions, `cargo-deny`, Trojan Source scanning, 600-line/10-file limits, `THIRD-PARTY-NOTICES.txt` parity, 4-layer SAST/Miri/Kani/LibAFL/Red-Team checks, and full E2E.
