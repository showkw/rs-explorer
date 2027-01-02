# `.github/AGENTS.md` — CI/CD Workflows & Release Agent Guide

**English** · [简体中文](../docs/zh-CN/GITHUB_AGENTS.md)

Inherits all engineering laws from root [AGENTS.md](../AGENTS.md). Read this file before modifying `.github/workflows/`, packaging, or code-signing pipelines.

## 1. Workflow Inventory

| Workflow | Triggers | Responsibilities |
| --- | --- | --- |
| `ci.yml` (`Check`) | `push` (`master`), `pull_request`, `workflow_dispatch`, `workflow_call` | Change scope detection (`scope`), `cargo-deny` + Trojan Source + `Cargo.lock` + offline red-team SAST & `unsafe` inventory (`audit`), `rustfmt` + 600-line/10-file + 7-lang JSON + `THIRD-PARTY-NOTICES.txt` (`lint`), Clippy `-D warnings` (`clippy`), unit tests + `quick` build + `cargo e2e` (including red-team corpus & DLL hijack checks) + `bench-probe` (`test`) |
| `security-sast.yml` (`Security SAST`) | `push` (`master`), `pull_request`, weekly schedule, `workflow_dispatch` | 4-layer security defense: offline red-team rules / zero-`unsafe` gate / Procmon analyzer self-test, custom Semgrep ruleset (SARIF), Windows CodeQL Rust (`build-mode: none`), Linux Miri UB verification, Kani formal bounded proofs, Windows-native LibAFL fuzzing (30s PR / 300s scheduled + crash artifact upload) |
| `package.yml` (`Package`) | `workflow_dispatch`, `workflow_call` | Installs pinned SHA-256/Authenticode-verified WiX `5.0.2` & Inno Setup `6.7.4` (`scripts/install-packaging-tools.ps1`), builds all 4 Windows formats for `x64` (`windows-latest`) and/or `arm64` (`windows-11-arm`) (`-setup.exe`, `.msi`, `-portable.exe`, `-portable.zip`) + `SHA256SUMS-{arch}.txt` via `scripts/package-windows.ps1`, smoke-tests, and uploads artifacts |
| `release.yml` (`Release`) | `push` tag `v*` | Verifies tag vs `Cargo.toml` version & `origin/master` ancestry -> runs full `ci.yml` -> builds all 8 x64+ARM64 Windows packages (invoking `signing.yml` when signing secrets are configured) -> cross-verifies every asset against build-side `SHA256SUMS-{arch}.txt` -> publishes GitHub Release with unified `SHA256SUMS.txt` |
| `signing.yml` (`Code Signing`) | `workflow_call`, `workflow_dispatch` | Two-stage SignPath.io HSM Authenticode signing (Stage 1: inner `rs-explorer.exe` / `bench-probe.exe`; Stage 2: outer `-setup.exe` / `.msi`), verifies public trust chains + RFC 3161 timestamps on all executables/MSIs, then computes final post-signing `SHA256SUMS-{arch}.txt` |
| `nightly.yml` (`Nightly`) | Daily `cron: "23 18 * * *"` & `workflow_dispatch` | Runs daily security audit unconditionally; runs full `ci.yml`, `package.yml` (`x64`), and `bench-probe` summary on new commits or manual trigger |
| `comment-guard.yml` (`Comment Guard`) | `issue_comment`, `discussion_comment` | Minimizes spam/phishing "download and run script" bot comments; checks out only `master` scripts with `persist-credentials: false`, never interpolating untrusted comment text into shell |
| `issue-triage.yml` (`Issue & PR Triage`) | `issues`, `issue_comment`, `pull_request_target` | Applies `needs-triage` and updates `needs-info` via sparse-checked-out `master` metadata scripts without ever checking out or executing PR code |

## 2. Non-Negotiable CI/CD Rules

1. **Pin Every Action to a 40-Char Commit SHA**: All third-party GitHub Actions must use full 40-char commit SHAs with trailing version comments (e.g., `# v4`). Never use floating tags.
2. **Least Privilege**: Declare `permissions: contents: read` or `permissions: {}` at workflow top level and grant minimal write permissions per job; always pass `persist-credentials: false` to `actions/checkout`.
3. **Rust Version & Cache Hygiene**: Read toolchain strictly from `.rust-version`; configure `Swatinem/rust-cache` with `shared-key` and `save-if: ${{ github.ref == 'refs/heads/master' }}`, writing `CACHE_ON_FAILURE=true` to `GITHUB_ENV` only after dependencies compile cleanly.
4. **`--no-fail-fast` & Runner Differences**: CI runs `cargo test --locked --no-fail-fast`. GitHub Windows runners use `en-US` locale and WARP software rendering — never hardcode single-language assertions or assume exclusive high-res displays.
5. **Release Tag Safety & SemVer Policy**: Follow strict SemVer 2.0.0 (`PATCH` for merged bug fixes, `MINOR` for major features, `MAJOR` for breaking refactors). Before tagging `v*`, update `Cargo.toml`, `Cargo.lock`, `THIRD-PARTY-NOTICES.txt`, `CHANGELOG.md`, and `docs/zh-CN/CHANGELOG.md`, then push atomically (`git push --atomic origin master vX.Y.Z`). Never move, delete, or force-push published release tags.
