#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Generates or verifies THIRD-PARTY-NOTICES.txt from Cargo metadata and local crate sources.
.DESCRIPTION
    Collects all third-party Rust crates linked into rs-explorer-app for Windows x64 & ARM64,
    extracts their bundled license/notice files from Cargo's source cache, deduplicates identical
    texts by SHA-256, and writes THIRD-PARTY-NOTICES.txt (UTF-8 without BOM, LF).
    Pass -Check in CI to fail if THIRD-PARTY-NOTICES.txt is out of date.
#>
param(
    [switch]$Check
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$outPath = Join-Path $repoRoot "THIRD-PARTY-NOTICES.txt"
$targets = @("x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc")
$excludeExtRegex = '\.(rs|toml|json|js|ts|html|htm|py|sh|ps1|c|cc|cpp|h|hpp|asm|s|yml|yaml|lock|svg|png|ico)$'
$licenseFileRegex = '^(LICEN[CS]E|COPYING|NOTICE|COPYRIGHT|UNLICENSE)'

function Invoke-Cargo {
    param([string[]]$ArgsList)
    $psi = [System.Diagnostics.ProcessStartInfo]::new()
    $psi.FileName = "cargo"
    $psi.Arguments = ($ArgsList | ForEach-Object {
        if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    $psi.WorkingDirectory = (Get-Location).Path
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $proc = [System.Diagnostics.Process]::new()
    $proc.StartInfo = $psi
    [void]$proc.Start()
    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()
    $proc.WaitForExit()
    $stdout = $stdoutTask.GetAwaiter().GetResult()
    $stderr = $stderrTask.GetAwaiter().GetResult()
    $code = $proc.ExitCode
    $proc.Dispose()

    if ($code -ne 0) {
        throw "cargo $($ArgsList -join ' ') failed (exit $code): $($stderr.Trim())"
    }
    return $stdout
}

function Normalize-LicenseText {
    param([string]$Text)
    $norm = $Text -replace "`r`n", "`n" -replace "`r", "`n"
    return $norm.Trim()
}

function Get-Sha256Hex {
    param([string]$Text)
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($Text)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $hash = $sha.ComputeHash($bytes)
        return ([System.BitConverter]::ToString($hash) -replace '-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
}

function Get-CrateLicenseTexts {
    param(
        [string]$CrateDir,
        [string]$ManifestLicenseFile
    )
    $results = [System.Collections.Generic.List[string]]::new()
    if (-not (Test-Path -LiteralPath $CrateDir)) {
        return $results
    }
    $seenPaths = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::OrdinalIgnoreCase)

    if (-not [string]::IsNullOrWhiteSpace($ManifestLicenseFile)) {
        $explicit = Join-Path $CrateDir $ManifestLicenseFile
        if (Test-Path -LiteralPath $explicit -PathType Leaf) {
            [void]$seenPaths.Add((Resolve-Path -LiteralPath $explicit).Path)
        }
    }

    Get-ChildItem -LiteralPath $CrateDir -File -ErrorAction SilentlyContinue | Sort-Object Name | ForEach-Object {
        if ($_.Name -match $licenseFileRegex -and $_.Name -notmatch $excludeExtRegex) {
            [void]$seenPaths.Add($_.FullName)
        }
    }

    $orderedPaths = [System.Collections.Generic.List[string]]::new($seenPaths)
    $orderedPaths.Sort([System.StringComparer]::Ordinal)

    foreach ($p in $orderedPaths) {
        try {
            $raw = [System.IO.File]::ReadAllText($p, [System.Text.Encoding]::UTF8)
            $norm = Normalize-LicenseText $raw
            if (-not [string]::IsNullOrWhiteSpace($norm)) {
                $results.Add($norm)
            }
        } catch {
            Write-Warning "Skipping unreadable license file: $p ($($_.Exception.Message))"
        }
    }
    return $results
}

Push-Location $repoRoot
try {
    $linked = @{}

    foreach ($target in $targets) {
        $metaRaw = Invoke-Cargo @("metadata", "--format-version", "1", "--filter-platform", $target, "--locked")
        $meta = $metaRaw | ConvertFrom-Json
        $workspaceIds = [System.Collections.Generic.HashSet[string]]::new([System.StringComparer]::Ordinal)
        foreach ($wid in $meta.workspace_members) {
            [void]$workspaceIds.Add([string]$wid)
        }

        $pkgMap = @{}
        foreach ($pkg in $meta.packages) {
            if ($workspaceIds.Contains([string]$pkg.id)) {
                continue
            }
            $key = "$($pkg.name) v$($pkg.version)"
            if (-not $pkgMap.ContainsKey($key)) {
                $pkgMap[$key] = $pkg
            }
        }

        $treeOut = Invoke-Cargo @(
            "tree", "-p", "rs-explorer-app",
            "-e", "normal,no-proc-macro",
            "--target", $target,
            "--prefix", "none",
            "--format", "{p}",
            "--locked"
        )
        $treeLines = $treeOut -split "`r?`n"
        foreach ($line in $treeLines) {
            $trimmed = ([string]$line).Trim()
            if ([string]::IsNullOrWhiteSpace($trimmed)) { continue }
            # Strip trailing annotations like " (*)" or " (path)".
            $clean = ($trimmed -split '\s+\(')[0].Trim()
            if ($pkgMap.ContainsKey($clean) -and -not $linked.ContainsKey($clean)) {
                $linked[$clean] = $pkgMap[$clean]
            }
        }
    }

    $sortedKeys = [System.Collections.Generic.List[string]]::new()
    foreach ($k in $linked.Keys) {
        $sortedKeys.Add([string]$k)
    }
    $sortedKeys.Sort([System.StringComparer]::OrdinalIgnoreCase)
    $sortedCrates = foreach ($k in $sortedKeys) { $linked[$k] }
    $crateCount = @($sortedCrates).Count

    $textGroups = [ordered]@{}
    $sb = [System.Text.StringBuilder]::new(262144)

    [void]$sb.AppendLine("rs-explorer Third-Party Notices")
    [void]$sb.AppendLine("")
    [void]$sb.AppendLine("rs-explorer is free software licensed under the GNU Affero General Public License v3.0 or later (AGPL-3.0-or-later).")
    [void]$sb.AppendLine("Release builds of rs-explorer statically link or bundle the following third-party open-source components.")
    [void]$sb.AppendLine("Each component is governed by its own license terms; bundled license texts follow below (identical texts deduplicated).")
    [void]$sb.AppendLine("")
    [void]$sb.AppendLine("rs-explorer statically links the Rust standard library, licensed under MIT OR Apache-2.0:")
    [void]$sb.AppendLine("https://github.com/rust-lang/rust/blob/master/COPYRIGHT")
    [void]$sb.AppendLine("")
    [void]$sb.AppendLine("Generated automatically by scripts/notices.ps1. Do not edit manually.")
    [void]$sb.AppendLine("")
    [void]$sb.AppendLine("Rust Crates ($crateCount total)")

    foreach ($pkg in $sortedCrates) {
        $lic = if (-not [string]::IsNullOrWhiteSpace([string]$pkg.license)) {
            [string]$pkg.license
        } elseif (-not [string]::IsNullOrWhiteSpace([string]$pkg.license_file)) {
            "See $($pkg.license_file)"
        } else {
            "Unknown"
        }
        $url = if (-not [string]::IsNullOrWhiteSpace([string]$pkg.repository)) {
            [string]$pkg.repository
        } elseif (-not [string]::IsNullOrWhiteSpace([string]$pkg.homepage)) {
            [string]$pkg.homepage
        } else {
            "https://crates.io/crates/$($pkg.name)"
        }
        [void]$sb.AppendLine("  $($pkg.name) $($pkg.version) ($lic) $url")

        $crateDir = Split-Path -Parent ([string]$pkg.manifest_path)
        $texts = Get-CrateLicenseTexts -CrateDir $crateDir -ManifestLicenseFile ([string]$pkg.license_file)
        foreach ($text in $texts) {
            $hash = Get-Sha256Hex $text
            if (-not $textGroups.Contains($hash)) {
                $textGroups[$hash] = @{
                    Text   = $text
                    Crates = [System.Collections.Generic.List[string]]::new()
                }
            }
            $label = "$($pkg.name) $($pkg.version)"
            if (-not $textGroups[$hash].Crates.Contains($label)) {
                $textGroups[$hash].Crates.Add($label)
            }
        }
    }

    [void]$sb.AppendLine("")
    [void]$sb.AppendLine("================================================================================")
    [void]$sb.AppendLine("Deduplicated License Texts ($($textGroups.Count) unique)")
    [void]$sb.AppendLine("================================================================================")

    $index = 0
    foreach ($entry in $textGroups.Values) {
        $index++
        $entry.Crates.Sort([System.StringComparer]::Ordinal)
        $cratesHeader = $entry.Crates -join ", "
        [void]$sb.AppendLine("")
        [void]$sb.AppendLine("--------------------------------------------------------------------------------")
        [void]$sb.AppendLine("[$index] $cratesHeader")
        [void]$sb.AppendLine("--------------------------------------------------------------------------------")
        [void]$sb.AppendLine($entry.Text)
    }

    $rendered = ($sb.ToString() -replace "`r`n", "`n")
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)

    if ($Check) {
        if (-not (Test-Path -LiteralPath $outPath)) {
            Write-Error "THIRD-PARTY-NOTICES.txt is missing. Run: pwsh -File scripts/notices.ps1"
            exit 1
        }
        $existing = ([System.IO.File]::ReadAllText($outPath, [System.Text.Encoding]::UTF8) -replace "`r`n", "`n")
        if ($existing -cne $rendered) {
            $expLines = $rendered -split "`n"
            $actLines = $existing -split "`n"
            $maxDiff = [math]::Max($expLines.Count, $actLines.Count)
            for ($i = 0; $i -lt $maxDiff; $i++) {
                $a = if ($i -lt $actLines.Count) { $actLines[$i] } else { "<EOF>" }
                $b = if ($i -lt $expLines.Count) { $expLines[$i] } else { "<EOF>" }
                if ($a -cne $b) {
                    Write-Host "First difference at line $($i + 1):"
                    Write-Host "  existing: $a"
                    Write-Host "  expected: $b"
                    break
                }
            }
            Write-Error "THIRD-PARTY-NOTICES.txt is out of date with Cargo.lock. Run: pwsh -File scripts/notices.ps1"
            exit 1
        }
        Write-Host "THIRD-PARTY-NOTICES.txt is up to date ($crateCount crates, $($textGroups.Count) unique license texts)."
    } else {
        [System.IO.File]::WriteAllText($outPath, $rendered, $utf8NoBom)
        $kb = [math]::Round([System.Text.Encoding]::UTF8.GetByteCount($rendered) / 1024, 1)
        Write-Host "Wrote THIRD-PARTY-NOTICES.txt ($crateCount crates, $($textGroups.Count) unique license texts, $kb KB)."
    }
} finally {
    Pop-Location
}
