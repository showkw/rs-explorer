# Security Policy

**English** · [简体中文](docs/zh-CN/SECURITY.md)

## Supported Versions

`rs-explorer` is under active development. Security fixes land first on `master` and ship in the next GitHub Release.

## Supply-Chain & Build Security

Because `rs-explorer` operates directly on local user filesystems, open community collaboration is paired with automated defense-in-depth gates and manual security review:

- **Dependency & Source Auditing**: Every commit and nightly run executes `cargo-deny` (see [deny.toml](deny.toml)) to audit RustSec advisories and yanked crates while enforcing that all external crates in `Cargo.lock` originate exclusively from official `crates.io`.
- **Third-Party License Transparency**: Every dependency change updates and validates [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) via `scripts/notices.ps1`.
- **4-Layer Automated Defense**: CI workflows (`.github/workflows/ci.yml`, `.github/workflows/security-sast.yml`) and `scripts/security-suite.ps1` enforce: (1) SHA-pinned least-privilege Actions, Trojan Source invisible-Unicode scanning, offline red-team rules (`scripts/check-redteam-rules.ps1`), Semgrep, and Windows CodeQL Rust; (2) `unsafe` boundary inventory (`scripts/check-unsafe-inventory.ps1`, keeping `app`/`view`/`bench-probe` & pure parsers at 0 `unsafe`), Linux **Miri** UB checks, and 5 **Kani** formal bounded proofs; (3) Windows-native **LibAFL** coverage-guided fuzzing (`fuzz/`); and (4) isolated red-team adversarial corpus & `EnumProcessModules` DLL-hijack tests (`e2e_redteam_gates.rs`, `e2e_redteam_corpus.rs`).
- **Manual Review of Sensitive Surfaces**: Changes touching `Cargo.lock`, `build.rs`, `unsafe` blocks, Win32 registry/process/COM calls, or `.github/workflows/` require line-by-line maintainer review before merge.
- **Reproducible Releases & Code Signing**: Official binaries are built cleanly by GitHub Actions from verified `v*` tags on `master` with `SHA256SUMS.txt` checksums and a documented Authenticode signing roadmap ([docs/CODE_SIGNING.md](docs/CODE_SIGNING.md)).

## Reporting a Vulnerability

If you discover a security vulnerability (such as path traversal, command/argument injection, malicious archive or thumbnail parser crash, privilege escalation, or DLL search-order hijacking), please **do not** disclose exploit details in public Issues or Discussions.

Report privately through:
- **[Security -> Advisories -> Report a vulnerability](https://github.com/showkw/rs-explorer/security/advisories/new)**

We will evaluate the impact promptly, prepare a fix with permanent automated regression & SAST gates, and coordinate responsible disclosure.
