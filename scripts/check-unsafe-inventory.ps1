# Rust `unsafe` Hotspot Inventory & Zero-Unsafe Boundary Gate (PS 5.1 & pwsh 7 compatible).
# Complements `cargo-geiger` with deterministic per-crate counts and zero-unsafe boundary enforcement.
[CmdletBinding()]
param(
    [switch]$SelfTest
)

$ErrorActionPreference = "Stop"

# Quote-aware single-line comment stripper so `"https://..."` never hides same-line `unsafe { ... }`.
function Strip-TrailingLineComment {
    param([string]$Line)
    $inStr = $false
    $escaped = $false
    for ($i = 0; $i -lt $Line.Length; $i++) {
        $ch = $Line[$i]
        if ($inStr) {
            if ($escaped) {
                $escaped = $false
            } elseif ($ch -eq '\') {
                $escaped = $true
            } elseif ($ch -eq '"') {
                $inStr = $false
            }
            continue
        }
        if ($ch -eq '"') {
            $inStr = $true
            continue
        }
        if ($ch -eq '/' -and ($i + 1) -lt $Line.Length -and $Line[$i + 1] -eq '/') {
            return $Line.Substring(0, $i)
        }
    }
    return $Line
}

function Strip-RustTestAndComments {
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
            $skipBraceDepth = [Math]::Max(0, $skipBraceDepth + $opens - $closes)
            continue
        }
        if ($trimmed.StartsWith("//")) { continue }
        if ($trimmed -match '^#\[cfg\(test\)\]') {
            if ($trimmed -match 'mod\s+\w+\s*;') { continue }
            if ($trimmed -match '\{') {
                $opens = ([regex]::Matches($line, '\{')).Count
                $closes = ([regex]::Matches($line, '\}')).Count
                $skipBraceDepth = [Math]::Max(0, $opens - $closes)
                continue
            }
            $inTestAttr = $true
            continue
        }
        if ($inTestAttr) {
            if ($trimmed -eq "" -or $trimmed.StartsWith("#[")) { continue }
            $inTestAttr = $false
            if ($trimmed -match ';\s*$') { continue }
            if ($trimmed -match '\{') {
                $opens = ([regex]::Matches($line, '\{')).Count
                $closes = ([regex]::Matches($line, '\}')).Count
                $skipBraceDepth = [Math]::Max(0, $opens - $closes)
                continue
            }
        }
        [void]$out.AppendLine((Strip-TrailingLineComment $line))
    }
    return $out.ToString()
}

function Measure-UnsafeTokens {
    param([string]$Code)
    return @{
        Blocks = ([regex]::Matches($Code, '\bunsafe\s*\{')).Count
        Fns    = ([regex]::Matches($Code, '\bunsafe\s+fn\b')).Count
        Extern = ([regex]::Matches($Code, '\bunsafe\s+extern\b')).Count
        Impls  = ([regex]::Matches($Code, '\bunsafe\s+impl\b')).Count
    }
}

function Invoke-SelfTest {
    Write-Host "Running check-unsafe-inventory.ps1 self-tests..."
    $sample = @'
#[cfg(test)]
mod tests;
// unsafe { fake_comment() }
pub fn safe_fn() {
    let url = "https://example.com"; let y = unsafe { 1 + 1 };
    let _ = (url, y);
}
unsafe fn raw_fn() {}
#[cfg(test)]
mod inline_tests {
    fn t() { unsafe { let _ = 0; } }
}
'@
    $prod = Strip-RustTestAndComments $sample
    $m = Measure-UnsafeTokens $prod
    if ($m.Blocks -ne 1 -or $m.Fns -ne 1 -or $m.Extern -ne 0 -or $m.Impls -ne 0) {
        throw "Self-test FAILED: unexpected counts Blocks=$($m.Blocks) Fns=$($m.Fns)"
    }
    Write-Host "check-unsafe-inventory.ps1 self-tests PASSED."
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$crates = @(
    @{ Name = "rs-explorer-view";  Rel = "crates/rs-explorer-view/src";  ZeroUnsafe = $true },
    @{ Name = "rs-explorer-core";  Rel = "crates/rs-explorer-core/src";  ZeroUnsafe = $false },
    @{ Name = "rs-explorer-shell"; Rel = "crates/rs-explorer-shell/src"; ZeroUnsafe = $false },
    @{ Name = "rs-explorer-app";   Rel = "crates/rs-explorer-app/src";   ZeroUnsafe = $true },
    @{ Name = "bench-probe";       Rel = "tools/bench-probe/src";        ZeroUnsafe = $true }
)

# Pure-Rust parser paths inside rs-explorer-core that MUST stay 100% unsafe-free.
$zeroUnsafeSubpaths = @(
    "crates/rs-explorer-core/src/archive_fs/mod.rs",
    "crates/rs-explorer-core/src/archive_fs/tar.rs",
    "crates/rs-explorer-core/src/archive_fs/libarchive.rs",
    "crates/rs-explorer-core/src/preview/",
    "crates/rs-explorer-core/src/skin.rs",
    "crates/rs-explorer-core/src/sort.rs",
    "crates/rs-explorer-core/src/search/query.rs",
    "crates/rs-explorer-core/src/search/query_match.rs",
    "crates/rs-explorer-core/src/updater/mod.rs",
    "crates/rs-explorer-core/src/win_profile/shellbags.rs"
)

$failures = New-Object System.Collections.Generic.List[string]

# Verify every declared zero-unsafe path actually exists so path typos never silently disable a gate.
foreach ($zp in $zeroUnsafeSubpaths) {
    $fullCheck = Join-Path $repoRoot $zp.TrimEnd('/')
    if (-not (Test-Path $fullCheck)) {
        $failures.Add("Declared zero-unsafe path does not exist on disk: $zp")
    }
}

Write-Host ""
Write-Host "### rs-explorer Unsafe Hotspot Inventory"
Write-Host "| Crate | unsafe { } | unsafe fn | unsafe extern | unsafe impl | Total |"
Write-Host "| --- | ---: | ---: | ---: | ---: | ---: |"

foreach ($c in $crates) {
    $dir = Join-Path $repoRoot $c.Rel
    $b = 0; $f = 0; $e = 0; $im = 0
    if (Test-Path $dir) {
        Get-ChildItem -Path $dir -Recurse -File -Filter "*.rs" | ForEach-Object {
            $raw = [System.IO.File]::ReadAllText($_.FullName, [System.Text.Encoding]::UTF8)
            $prod = Strip-RustTestAndComments $raw
            $m = Measure-UnsafeTokens $prod
            $tot = $m.Blocks + $m.Fns + $m.Extern + $m.Impls
            $b += $m.Blocks; $f += $m.Fns; $e += $m.Extern; $im += $m.Impls
            $relPath = $_.FullName.Substring($repoRoot.Length + 1).Replace('\', '/')

            if ($c.ZeroUnsafe -and $tot -gt 0) {
                $failures.Add("Zero-unsafe crate violation in $relPath (total=$tot)")
            }
            foreach ($zp in $zeroUnsafeSubpaths) {
                if (($zp.EndsWith("/") -and $relPath.StartsWith($zp)) -or ($relPath -eq $zp)) {
                    if ($tot -gt 0) {
                        $failures.Add("Zero-unsafe pure parser violation in $relPath (total=$tot)")
                    }
                }
            }
        }
    }
    $sum = $b + $f + $e + $im
    Write-Host "| $($c.Name) | $b | $f | $e | $im | $sum |"
}

if ($failures.Count -gt 0) {
    Write-Error ("Unsafe boundary gate FAILED:`n" + ($failures -join "`n"))
    exit 1
}

Write-Host ""
Write-Host "Unsafe inventory & zero-unsafe boundary gate PASSED."
