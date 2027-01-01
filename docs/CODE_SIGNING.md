# 代码签名策略 / Code Signing Policy

本文件说明 `rs-explorer` 的官方二进制构建来源、完整性校验规则及开源代码签名策略，同时满足 **SignPath Foundation** 免费开源代码签名计划的公开合规要求。

## 1. 当前签名状态 / Current Signing Status

- **构建来源**：所有官方 Windows 发布产物（`rs-explorer.exe`、`bench-probe.exe` 及便携版压缩包）均由本仓库公开透明的 GitHub Actions 工作流（[release.yml](../.github/workflows/release.yml) / [signing.yml](../.github/workflows/signing.yml)）直接从 `master` 分支上的 `v*` 标签干净源码构建，并随发布提供 `SHA256SUMS.txt` 哈希校验文件。
- **免费开源代码签名接入**：项目已全面采用 OSI 认证自由软件协议 **`AGPL-3.0-or-later`**、完善 [PRIVACY.md](../PRIVACY.md) 隐私声明并预置 [signing.yml](../.github/workflows/signing.yml) 自动化签名流水线，计划向 **[SignPath Foundation](https://signpath.org/)** 申请面向开源软件的免费 Authenticode 代码签名服务。
  - 在 SignPath Foundation 审批通过并完成流水线对接后，本页面及 `README.md` 下载区域将正式启用以下声明：
    > *Free code signing provided by SignPath.io, certificate by SignPath Foundation.*
  - 在正式证书签发生效前，官方发布包为**未签名（Unsigned）**的干净 CI 构建，请务必通过官方 GitHub Releases 提供的 `SHA256SUMS.txt` 验证完整性。

## 2. 团队角色与审批职责 / Team Roles

为符合代码签名安全治理与最小权限分离原则，项目角色定义如下：

| 角色 / Role | 成员 / Members | 职责 / Responsibilities |
| --- | --- | --- |
| **Approvers（发布与签名审批人）** | [@showkw](https://github.com/showkw)（项目维护者） | 审核正式发布标签（`v*`）、复核 CI 校验结果并在 SignPath 审批签名请求 |
| **Reviewers（代码审阅人）** | [@showkw](https://github.com/showkw)（及经维护者授权的核心审阅者） | 审阅 Pull Request、安全敏感改动（`Cargo.lock`、`build.rs`、`unsafe`、Win32/COM 与工作流） |
| **Committers（贡献者）** | 所有通过 PR 审阅与完整 CI 门禁的开源社区贡献者 | 提交符合 `AGPL-3.0-or-later` 与 [CONTRIBUTING.md](../CONTRIBUTING.md) 的代码变更 |

## 3. 签名与校验边界 / Signing & Verification Rules

1. **仅签名 CI 干净构建**：严禁对开发者本机手工编译的二进制进行官方签名；签名工作流仅接受 `master` 分支或位于 `master` 历史上的正式 `v*` 标签触发。
2. **零凭据暴露**：任何签名令牌、证书或密钥均保存在受保护的 GitHub Secrets / SignPath HSM 中，严禁写入仓库、日志或 PR 运行环境；外部 Pull Request 绝无权访问签名凭据。
3. **自动信任链校验**：每次签名完成后，流水线自动执行 `scripts/verify-authenticode.ps1` 验证全部 PE 文件（`rs-explorer.exe`、`bench-probe.exe`）的数字签名有效性、RFC 3161 时间戳及公开证书链。
4. **本地手动校验命令**：

```powershell
# 1) 校验压缩包 SHA-256（与 GitHub Release 中的 SHA256SUMS.txt 比对）
Get-FileHash .\rs-explorer-vX.Y.Z-x86_64-pc-windows-msvc.zip -Algorithm SHA256

# 2) （签名启用后）校验可执行文件 Authenticode 数字签名
Get-AuthenticodeSignature .\rs-explorer.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
```

## 4. 隐私与安全声明 / Privacy & Security

- 隐私政策见 [PRIVACY.md](../PRIVACY.md)（零遥测、零追踪、本地数据处理）。
- 安全漏洞私密披露流程见 [SECURITY.md](../SECURITY.md)。
