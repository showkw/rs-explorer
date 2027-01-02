# Code Signing Policy

**English** · [简体中文](zh-CN/CODE_SIGNING.md)

This document describes the official build provenance, integrity verification rules, and open-source code signing policy for `rs-explorer`, fulfilling the public transparency requirements of the **SignPath Foundation** free open-source code signing program.

## 1. Current Signing Status

- **Build Provenance**: All official Windows release artifacts (`rs-explorer.exe`, `bench-probe.exe`, and portable ZIP archives) are compiled cleanly from tagged `v*` commits on `master` by public GitHub Actions workflows ([release.yml](../.github/workflows/release.yml) / [signing.yml](../.github/workflows/signing.yml)) and accompanied by `SHA256SUMS.txt`.
- **Open-Source Authenticode Signing**: The project uses the OSI-approved Free Software license **`AGPL-3.0-or-later`**, publishes [PRIVACY.md](../PRIVACY.md), pre-wires [signing.yml](../.github/workflows/signing.yml), and is applying for free Authenticode code signing through **[SignPath Foundation](https://signpath.org/)**.
  - Once approved and integrated, this page and the Download section of `README.md` will display:
    > *Free code signing provided by SignPath.io, certificate by SignPath Foundation.*
  - Until the signing certificate is live, official releases are **unsigned** clean CI builds; always verify downloads against `SHA256SUMS.txt` on GitHub Releases.

## 2. Team Roles & Separation of Duties

| Role | Members | Responsibilities |
| --- | --- | --- |
| **Approvers** | [@showkw](https://github.com/showkw) (project maintainer) | Verify release tags (`v*`), audit CI results, and approve SignPath signing requests |
| **Reviewers** | [@showkw](https://github.com/showkw) (and designated core reviewers) | Review PRs and security-sensitive changes (`Cargo.lock`, `build.rs`, `unsafe`, Win32/COM, workflows) |
| **Committers** | Community contributors whose PRs pass review and full CI gates | Submit contributions compliant with `AGPL-3.0-or-later` and [CONTRIBUTING.md](../CONTRIBUTING.md) |

## 3. Signing & Verification Rules

1. **Clean CI Builds Only**: Locally built developer binaries are never officially signed; the signing workflow only accepts `master` or verified `v*` tags anchored on `master`.
2. **Zero Credential Exposure**: Signing tokens, certificates, and HSM credentials reside solely in protected GitHub Secrets / SignPath HSMs and are never exposed to pull requests, logs, or repository files.
3. **Automated Chain Verification**: Every signed build runs `scripts/verify-authenticode.ps1` to validate signatures, RFC 3161 timestamps, and public certificate chains for all PE binaries.
4. **Local Manual Verification**:

```powershell
# 1) Verify archive SHA-256 against SHA256SUMS.txt from GitHub Releases
Get-FileHash .\rs-explorer-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256

# 2) (Once signing is active) Verify Authenticode signature
Get-AuthenticodeSignature .\rs-explorer.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
```

## 4. Privacy & Security

- Privacy Policy: [PRIVACY.md](../PRIVACY.md) (zero telemetry, local-only data).
- Security Vulnerability Disclosure: [SECURITY.md](../SECURITY.md).
