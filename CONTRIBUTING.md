# Contributing to rs-explorer

**English** · [简体中文](docs/zh-CN/CONTRIBUTING.md)

Thank you for your interest in contributing code, documentation, translations, skins, or tests to `rs-explorer`! We are building a 1:1 native, ultra-fast, never-freezing Free Software Windows File Explorer in pure Rust + GPUI.

## 1. License (`AGPL-3.0-or-later`)

- `rs-explorer` is Free Software licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** — see [LICENSE](LICENSE).
- All contributions submitted to this repository are licensed under the same `AGPL-3.0-or-later` terms. Ensure your code is original or derived from compatible licenses with full upstream attribution preserved.

## 2. Reporting Issues & Discussions

- **Bug Reports / Feature Requests**: Use the [GitHub Issue templates](https://github.com/showkw/rs-explorer/issues/new/choose) and include your Windows build, steps to reproduce, screenshots, or sanitized diagnostics.
- **Questions & Ideas**: Start a thread in [GitHub Discussions](https://github.com/showkw/rs-explorer/discussions).
- **Security Vulnerabilities**: Never disclose exploits in public issues. Report them privately via [GitHub Security Advisories](https://github.com/showkw/rs-explorer/security/advisories/new).

## 3. Submitting Pull Requests

Community Pull Requests are warmly welcomed!

1. **Discuss large changes first**: Bug fixes, UI polish, translations, and tests can go straight to PR. For new architecture, new privilege requirements, or new dependencies, please open an Issue or Discussion first.
2. **Follow the Engineering Iron Laws** (see [AGENTS.md](AGENTS.md)):
   - **Never Freeze the UI Thread**: Disk I/O, directory enumeration, COM/Shell calls, icon decoding, and subprocess launches must never run on the GPUI main/render thread.
   - **Docs = Code = Tests**: Sync English & Simplified Chinese documentation (including [ROADMAP.md](ROADMAP.md) / [docs/zh-CN/ROADMAP.md](docs/zh-CN/ROADMAP.md), [CHANGELOG.md](CHANGELOG.md) / [docs/zh-CN/CHANGELOG.md](docs/zh-CN/CHANGELOG.md)) and automated tests in the same PR.
   - **External 7-Language JSON Locales**: All UI strings belong in `crates/rs-explorer-core/locales/*.json` across all 7 languages — never hardcode UI text in Rust.
   - **File & Safety Ceilings**: Keep each `.rs` file ≤ 600 lines and each directory ≤ 10 `.rs` files; document every `unsafe` block with `// SAFETY:`; forbid `todo!()` / `unimplemented!()` / `dbg!()`.
   - **Third-Party Notices**: If you touch `Cargo.toml` or `Cargo.lock`, run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1` and commit the updated `THIRD-PARTY-NOTICES.txt`.
3. **Commit Style**: Use Conventional Commits (`feat(ui): ...`, `fix(shell): ...`, `perf(core): ...`, `docs: ...`).
4. **AI-Assisted Contributions**: If you used AI tools to draft code or prose, disclose the tool honestly in the PR body and confirm that you personally read, understood, and verified every diff and test result.

## 4. Local Pre-Submission Checks

```powershell
# Formatting & zero-warning Clippy
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Fast headless unit tests / full workspace unit tests
cargo t
cargo test --workspace --exclude rs-explorer-e2e

# 7-language JSON parity & third-party notices
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/check-locales.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/notices.ps1 -Check

# Full E2E & performance probe for UI / Shell / path / perf changes
cargo build --profile quick -p rs-explorer-app -p bench-probe
cargo e2e
cargo probe -- --dir C:\Windows\System32 --synthetic 100000
```

## 5. Supply-Chain & Security Review

Because a file explorer touches local user files directly, every PR goes through automated CI gates (`cargo-deny` advisory & `crates.io` source audit, Trojan Source invisible-Unicode scan, offline red-team SAST rules, `unsafe` boundary inventory) plus manual maintainer review. Changes touching `Cargo.lock`, `build.rs`, `unsafe`, Win32/COM calls, or `.github/workflows/` receive line-by-line security scrutiny before merge.
