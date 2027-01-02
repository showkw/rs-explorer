# Offline Red-Team SAST & Security Invariant Gate for rs-explorer (PS 5.1 & pwsh 7 compatible).
# Mirrors every rule in .semgrep/rs-explorer-security.yml and verifies SAST/CodeQL workflow integrity.
[CmdletBinding()]
param(
    [switch]$SelfTest
)

$ErrorActionPreference = "Stop"

function Strip-RustLineComments {
    param([string]$Text)
    $out = New-Object System.Text.StringBuilder
    foreach ($line in ($Text -split "`r?`n")) {
        $trimmed = $line.TrimStart()
        if ($trimmed.StartsWith("//")) {
            [void]$out.AppendLine("")
            continue
        }
        [void]$out.AppendLine($line)
    }
    return $out.ToString()
}

# Remove ONLY inline `#[cfg(test)] mod <name> { ... }` blocks using brace depth tracking.
# Preserves `#[cfg(test)] mod tests;` declarations and all production code following them,
# and is immune to commented `// #[cfg(test)]`.
function Strip-RustTestSection {
    param([string]$Text)
    $lines = $Text -split "`r?`n"
    $out = New-Object System.Text.StringBuilder
    $inTestAttr = $false
    $skipBraceDepth = 0

    foreach ($line in $lines) {
        $trimmed = $line.Trim()
        if ($skipBraceDepth -gt 0) {
            $opens = ([regex]::Matches($line, '\{')).Count
            $closes = ([regex]::Matches($line, '\}')).Count
            $skipBraceDepth += ($opens - $closes)
            if ($skipBraceDepth -lt 0) { $skipBraceDepth = 0 }
            [void]$out.AppendLine("")
            continue
        }
        if ($trimmed.StartsWith("//")) {
            [void]$out.AppendLine("")
            continue
        }
        if ($trimmed -match '^#\[cfg\(test\)\]') {
            if ($trimmed -match 'mod\s+\w+\s*;') {
                [void]$out.AppendLine("")
                continue
            }
            if ($trimmed -match '\{') {
                $opens = ([regex]::Matches($line, '\{')).Count
                $closes = ([regex]::Matches($line, '\}')).Count
                $skipBraceDepth = [Math]::Max(0, $opens - $closes)
                [void]$out.AppendLine("")
                continue
            }
            $inTestAttr = $true
            [void]$out.AppendLine("")
            continue
        }
        if ($inTestAttr) {
            if ($trimmed -eq "" -or $trimmed.StartsWith("#[")) {
                [void]$out.AppendLine("")
                continue
            }
            $inTestAttr = $false
            if ($trimmed -match ';\s*$') {
                # External test module declaration `mod tests;` — keep following production code!
                [void]$out.AppendLine("")
                continue
            }
            if ($trimmed -match '\{') {
                $opens = ([regex]::Matches($line, '\{')).Count
                $closes = ([regex]::Matches($line, '\}')).Count
                $skipBraceDepth = [Math]::Max(0, $opens - $closes)
                [void]$out.AppendLine("")
                continue
            }
        }
        [void]$out.AppendLine($line)
    }
    return $out.ToString()
}

function Test-ProductionRustSnippet {
    param(
        [string]$RelPath,
        [string]$ProdCode
    )
    $violations = New-Object System.Collections.Generic.List[string]

    if ($ProdCode -match '(?i)Set-Location\s+-LiteralPath') {
        $violations.Add("RT-001 [$RelPath]: PowerShell Set-Location -LiteralPath interpolation forbidden (Unicode curly-quote escape risk)")
    }
    if ($ProdCode -match '(?i)Command::new\(\s*r?"(powershell(\.exe)?|pwsh(\.exe)?|rundll32(\.exe)?|tar(\.exe)?|wt(\.exe)?|cmd(\.exe)?)"\s*\)') {
        $violations.Add("RT-002 [$RelPath]: Bare system executable in Command::new(...) forbidden (CWD/PATH hijack risk)")
    }
    if ($ProdCode -match '(?i)Command::new\(\s*r?"C:\\+Windows\\+System32') {
        $violations.Add("RT-002 [$RelPath]: Hardcoded C:\Windows\System32 in Command::new(...) forbidden (use GetSystemDirectoryW)")
    }
    if ($ProdCode -match '(?i)SearchOption\]::AllDirectories') {
        $violations.Add("RT-003 [$RelPath]: .NET SearchOption::AllDirectories forbidden (follows NTFS junctions/reparse points)")
    }
    if ($ProdCode -match 'CreateNamedPipe[AW]\s*\((?:[^;{}]*?),\s*(?:Option::)?None\s*\)|CreateNamedPipe[AW]\s*\((?:[^;{}]*?),\s*Some\(\s*(?:std::ptr::)?null') {
        $violations.Add("RT-004 [$RelPath]: CreateNamedPipe with None/null SECURITY_ATTRIBUTES forbidden (use private user DACL)")
    }
    if ($ProdCode -match '(?i)\.join\("\.rs-explorer-cache"\)\s*\.join\("indexes"\)|\\\.rs-explorer-cache\\+indexes') {
        $violations.Add("RT-005 [$RelPath]: Shared .rs-explorer-cache\indexes without top-level per-user SID hash forbidden")
    }

    return ,$violations
}

function Test-CargoTomlSnippet {
    param([string]$CargoText)
    return ($CargoText -match '(?m)^\s*panic\s*=\s*["'']abort["'']')
}

function Invoke-SelfTest {
    Write-Host "Running check-redteam-rules.ps1 self-tests..."
    $badSamples = @(
        @{ Name = "RT-001"; Code = 'cmd.arg("Set-Location -LiteralPath ''x''");' },
        @{ Name = "RT-002-bare"; Code = 'let _ = Command::new("rundll32.exe");' },
        @{ Name = "RT-002-upper"; Code = 'let _ = Command::new("CMD.EXE");' },
        @{ Name = "RT-002-short"; Code = 'let _ = Command::new("pwsh");' },
        @{ Name = "RT-002-hardcoded"; Code = 'let _ = Command::new(r"C:\Windows\System32\tar.exe");' },
        @{ Name = "RT-003"; Code = 'let s = "[System.IO.SearchOption]::AllDirectories";' },
        @{ Name = "RT-004-none"; Code = 'CreateNamedPipeW(a, b, c, d, e, f, g, Option::None);' },
        @{ Name = "RT-005-shared"; Code = 'let p = format!(r"{d}:\.rs-explorer-cache\indexes");' },
        @{ Name = "RT-after-mod-decl"; Code = "#[cfg(test)]`nmod tests;`npub fn evil() { let _ = Command::new(`"cmd.exe`"); }" },
        @{ Name = "RT-after-comment"; Code = "// #[cfg(test)]`npub fn evil() { let _ = Command::new(`"tar.exe`"); }" }
    )
    foreach ($sample in $badSamples) {
        $stripped = Strip-RustTestSection $sample.Code
        $hits = Test-ProductionRustSnippet -RelPath "synthetic.rs" -ProdCode $stripped
        if ($hits.Count -lt 1) {
            throw "Self-test FAILED: expected violation for $($sample.Name) but got 0 hits"
        }
    }

    if (-not (Test-CargoTomlSnippet "[profile.release]`npanic = 'abort'")) {
        throw "Self-test FAILED: single-quoted panic = 'abort' not caught"
    }
    if (-not (Test-CargoTomlSnippet "[profile.release]`npanic = `"abort`"")) {
        throw "Self-test FAILED: double-quoted panic = `"abort`" not caught"
    }

    $cleanCode = @'
let exe = resolve_system32_exe("rundll32.exe")?;
let _ = Command::new(exe);
#[cfg(test)]
mod tests {
    fn dummy() { let _ = Command::new("cmd.exe"); }
}
'@
    $cleanHits = Test-ProductionRustSnippet -RelPath "clean.rs" -ProdCode (Strip-RustTestSection $cleanCode)
    if ($cleanHits.Count -ne 0) {
        throw "Self-test FAILED: clean sample unexpectedly triggered: $($cleanHits -join '; ')"
    }
    Write-Host "check-redteam-rules.ps1 self-tests PASSED ($($badSamples.Count + 3) cases)."
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$failures = New-Object System.Collections.Generic.List[string]

# 1. Scan all production Rust files under crates/ (excluding e2e) and tools/.
$scanRoots = @(
    (Join-Path $repoRoot "crates/rs-explorer-core/src"),
    (Join-Path $repoRoot "crates/rs-explorer-view/src"),
    (Join-Path $repoRoot "crates/rs-explorer-shell/src"),
    (Join-Path $repoRoot "crates/rs-explorer-app/src"),
    (Join-Path $repoRoot "tools/bench-probe/src")
)
foreach ($root in $scanRoots) {
    if (-not (Test-Path $root)) { continue }
    Get-ChildItem -Path $root -Recurse -File -Filter "*.rs" | ForEach-Object {
        $raw = [System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8)
        $prod = Strip-RustTestSection $raw
        $rel = $_.FullName.Substring($repoRoot.Length + 1).Replace('\', '/')
        $hits = Test-ProductionRustSnippet -RelPath $rel -ProdCode $prod
        foreach ($h in $hits) { $failures.Add($h) }
    }
}

# 2. Verify required security invariants are present in active (non-comment) code of critical modules.
$pipeRs = Strip-RustLineComments ([System.IO.File]::ReadAllText((Join-Path $repoRoot "crates/rs-explorer-core/src/ipc/pipe.rs"), [System.Text.Encoding]::UTF8))
foreach ($req in @("SECURITY_SQOS_PRESENT", "SECURITY_ANONYMOUS", "verify_pipe_server_peer", "verify_pipe_client_peer", "PrivateSecurityDescriptor::for_current_user_pipe")) {
    if ($pipeRs -notmatch [regex]::Escape($req)) {
        $failures.Add("RT-004 [ipc/pipe.rs]: Missing mandatory IPC pipe defense token: $req")
    }
}

$indexIoRs = Strip-RustLineComments ([System.IO.File]::ReadAllText((Join-Path $repoRoot "crates/rs-explorer-core/src/search/index_io.rs"), [System.Text.Encoding]::UTF8))
foreach ($req in @("current_user_sid_hash_hex", "create_private_directory", "verify_handle_owned_by_current_user", "has_reparse_point_in_chain", "FLAG_NON_ASCII")) {
    if ($indexIoRs -notmatch [regex]::Escape($req)) {
        $failures.Add("RT-005 [search/index_io.rs]: Missing mandatory index cache defense token: $req")
    }
}

$everythingRs = Strip-RustLineComments ([System.IO.File]::ReadAllText((Join-Path $repoRoot "crates/rs-explorer-core/src/search/everything.rs"), [System.Text.Encoding]::UTF8))
foreach ($req in @("MAX_EVERYTHING_COPYDATA_BYTES", "is_valid_everything_copydata")) {
    if ($everythingRs -notmatch [regex]::Escape($req)) {
        $failures.Add("RT-006 [search/everything.rs]: Missing mandatory WM_COPYDATA defense token: $req")
    }
}

# 3. Verify Cargo.toml never sets panic = "abort" or panic = 'abort'.
$cargoToml = [System.IO.File]::ReadAllText((Join-Path $repoRoot "Cargo.toml"), [System.Text.Encoding]::UTF8)
if (Test-CargoTomlSnippet $cargoToml) {
    $failures.Add('RT-007 [Cargo.toml]: panic = "abort" is forbidden')
}

# 4. Verify Semgrep, CodeQL config, and SHA-pinned security-sast.yml workflow exist and are valid.
foreach ($reqFile in @(
    ".semgrep/rs-explorer-security.yml",
    ".github/codeql/codeql-config.yml",
    ".github/workflows/security-sast.yml"
)) {
    $full = Join-Path $repoRoot $reqFile
    if (-not (Test-Path $full) -or (Get-Item $full).Length -lt 64) {
        $failures.Add("RT-008 [$reqFile]: Missing or empty required SAST configuration file")
    }
}

$sastYml = Join-Path $repoRoot ".github/workflows/security-sast.yml"
if (Test-Path $sastYml) {
    $lines = [System.IO.File]::ReadAllLines($sastYml, [System.Text.Encoding]::UTF8)
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^\s*-?\s*uses:\s*([^\s#]+)') {
            $ref = $Matches[1]
            if ($ref -notmatch '@[0-9a-f]{40}$') {
                $failures.Add("RT-008 [security-sast.yml:$($i + 1)]: Unpinned GitHub Action reference: $ref")
            }
        }
    }
}

if ($failures.Count -gt 0) {
    Write-Error ("Red-Team SAST gate FAILED with $($failures.Count) violation(s):`n" + ($failures -join "`n"))
    exit 1
}

Write-Host "Red-Team SAST gate PASSED (0 violations across all production crates & SAST configs)."
