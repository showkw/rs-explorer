#!/usr/bin/env pwsh
<#
.SYNOPSIS
    CI performance and memory regression gate wrapping bench-probe.
.DESCRIPTION
    Executes bench-probe against System32 and a synthetic 100k-entry workload,
    parses timing and peak working set metrics, prints a Markdown summary table,
    and exits non-zero if any regression threshold is exceeded.
    Use -SelfTest to run deterministic parser and gate unit assertions offline.
#>
param(
    [string]$BenchProbePath = "",
    [string]$TargetDir = "C:\Windows\System32",
    [int]$SyntheticCount = 100000,
    [double]$MaxSystem32Ms = 250,
    [double]$MaxSort100kMs = 1500,
    [double]$MaxPinyin100kMs = 250,
    [double]$MaxPeakMemoryMb = 512,
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:Invariant = [System.Globalization.CultureInfo]::InvariantCulture

function Format-MetricNumber {
    param([double]$Value)
    return [string]::Format($script:Invariant, "{0:F2}", $Value)
}

function Parse-BenchProbeOutput {
    param([string]$OutputText)

    $realPattern = '\[real-dir\]\s+path=(?<path>.+?)\s+entries=(?<entries>\d+)\s+batches=(?<batches>\d+)\s+elapsed=(?<elapsed>\d+(?:\.\d+)?)ms'
    $synthPattern = '\[synthetic\]\s+n=(?<n>\d+)\s+build=(?<build>\d+(?:\.\d+)?)ms\s+natural_sort=(?<sort>\d+(?:\.\d+)?)ms\s+pinyin_filter\([^)]*\)\=(?<pinyin>\d+(?:\.\d+)?)ms\s+hits=(?<hits>\d+)'

    $realMatch = [regex]::Match($OutputText, $realPattern)
    if (-not $realMatch.Success) {
        return [pscustomobject]@{
            Ok = $false
            Error = "Missing or malformed [real-dir] metric line in bench-probe output."
            Metrics = $null
        }
    }

    $synthMatch = [regex]::Match($OutputText, $synthPattern)
    if (-not $synthMatch.Success) {
        return [pscustomobject]@{
            Ok = $false
            Error = "Missing or malformed [synthetic] metric line in bench-probe output."
            Metrics = $null
        }
    }

    $entries = [int]::Parse($realMatch.Groups["entries"].Value, $script:Invariant)
    $batches = [int]::Parse($realMatch.Groups["batches"].Value, $script:Invariant)
    $system32Ms = [double]::Parse($realMatch.Groups["elapsed"].Value, $script:Invariant)

    $syntheticN = [int]::Parse($synthMatch.Groups["n"].Value, $script:Invariant)
    $buildMs = [double]::Parse($synthMatch.Groups["build"].Value, $script:Invariant)
    $sortMs = [double]::Parse($synthMatch.Groups["sort"].Value, $script:Invariant)
    $pinyinMs = [double]::Parse($synthMatch.Groups["pinyin"].Value, $script:Invariant)
    $hits = [int]::Parse($synthMatch.Groups["hits"].Value, $script:Invariant)

    if ($entries -le 0) {
        return [pscustomobject]@{
            Ok = $false
            Error = "Invalid [real-dir] entry count ($entries); refusing false-green pass."
            Metrics = $null
        }
    }
    if ($syntheticN -le 0 -or $hits -le 0) {
        return [pscustomobject]@{
            Ok = $false
            Error = "Invalid [synthetic] counts (n=$syntheticN, hits=$hits); refusing false-green pass."
            Metrics = $null
        }
    }

    return [pscustomobject]@{
        Ok = $true
        Error = ""
        Metrics = [pscustomobject]@{
            RealPath = $realMatch.Groups["path"].Value
            RealEntries = $entries
            RealBatches = $batches
            System32Ms = $system32Ms
            SyntheticN = $syntheticN
            BuildMs = $buildMs
            Sort100kMs = $sortMs
            Pinyin100kMs = $pinyinMs
            PinyinHits = $hits
        }
    }
}

function Evaluate-PerfGate {
    param(
        [pscustomobject]$Metrics,
        [double]$PeakMemoryMb,
        [double]$LimitSystem32Ms,
        [double]$LimitSort100kMs,
        [double]$LimitPinyin100kMs,
        [double]$LimitPeakMemoryMb
    )

    $rows = @(
        [pscustomobject]@{
            Name = "System32 Enum (ms)"
            Measured = $Metrics.System32Ms
            Threshold = $LimitSystem32Ms
            Passed = ($Metrics.System32Ms -le $LimitSystem32Ms)
        },
        [pscustomobject]@{
            Name = "Natural Sort 100k (ms)"
            Measured = $Metrics.Sort100kMs
            Threshold = $LimitSort100kMs
            Passed = ($Metrics.Sort100kMs -le $LimitSort100kMs)
        },
        [pscustomobject]@{
            Name = "Pinyin Filter 100k (ms)"
            Measured = $Metrics.Pinyin100kMs
            Threshold = $LimitPinyin100kMs
            Passed = ($Metrics.Pinyin100kMs -le $LimitPinyin100kMs)
        }
    )

    $memMeasured = ($PeakMemoryMb -ge 0)
    $rows += [pscustomobject]@{
        Name = "Peak Working Set (MB)"
        Measured = $PeakMemoryMb
        Threshold = $LimitPeakMemoryMb
        Passed = ($memMeasured -and ($PeakMemoryMb -le $LimitPeakMemoryMb))
    }

    $failures = @($rows | Where-Object { -not $_.Passed })
    return [pscustomobject]@{
        Passed = ($failures.Count -eq 0)
        Rows = $rows
        Failures = $failures
    }
}

function Format-SummaryTable {
    param([pscustomobject[]]$Rows)

    $lines = @(
        "| Metric | Measured | Threshold | Status |",
        "| --- | ---: | ---: | --- |"
    )
    foreach ($row in $Rows) {
        $status = if ($row.Passed) { "PASS" } else { "FAIL" }
        $m = if ($row.Measured -lt 0) { "N/A" } else { Format-MetricNumber $row.Measured }
        $t = Format-MetricNumber $row.Threshold
        $lines += "| $($row.Name) | $m | <= $t | $status |"
    }
    return ($lines -join "`n")
}

function Resolve-BenchProbeBinary {
    param([string]$ExplicitPath)

    if (-not [string]::IsNullOrWhiteSpace($ExplicitPath)) {
        if (-not (Test-Path -LiteralPath $ExplicitPath -PathType Leaf)) {
            throw "Specified bench-probe binary not found: $ExplicitPath"
        }
        return (Resolve-Path -LiteralPath $ExplicitPath).Path
    }

    $repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($env:CARGO_TARGET_DIR)) {
        $candidates += (Join-Path $env:CARGO_TARGET_DIR "quick\bench-probe.exe")
        $candidates += (Join-Path $env:CARGO_TARGET_DIR "release\bench-probe.exe")
        $candidates += (Join-Path $env:CARGO_TARGET_DIR "debug\bench-probe.exe")
    }
    $candidates += (Join-Path $repoRoot "target\quick\bench-probe.exe")
    $candidates += (Join-Path $repoRoot "target\release\bench-probe.exe")
    $candidates += (Join-Path $repoRoot "target\debug\bench-probe.exe")

    foreach ($cand in $candidates) {
        if (Test-Path -LiteralPath $cand -PathType Leaf) {
            return (Resolve-Path -LiteralPath $cand).Path
        }
    }

    throw "bench-probe.exe not found. Build it first with: cargo build --profile quick -p bench-probe --locked"
}

function Invoke-SelfTest {
    $assertions = 0

    function Assert-True {
        param([bool]$Condition, [string]$Message)
        if (-not $Condition) {
            throw "SelfTest assertion failed: $Message"
        }
    }

    # 1. Valid passing output (including directory path containing spaces).
    $samplePass = @"
=== rs-explorer bench-probe ===
[real-dir] path=C:\Windows\System 32 entries=4821 batches=19 elapsed=10.42ms
[synthetic] n=100000 build=88.50ms natural_sort=157.34ms pinyin_filter(xm)=19.85ms hits=10000
"@
    $parsed = Parse-BenchProbeOutput -OutputText $samplePass
    Assert-True $parsed.Ok "Expected samplePass to parse successfully ($($parsed.Error))"
    Assert-True ($parsed.Metrics.RealEntries -eq 4821) "Expected RealEntries=4821"
    Assert-True ([math]::Abs($parsed.Metrics.System32Ms - 10.42) -lt 0.001) "Expected System32Ms=10.42"
    Assert-True ([math]::Abs($parsed.Metrics.Sort100kMs - 157.34) -lt 0.001) "Expected Sort100kMs=157.34"
    Assert-True ([math]::Abs($parsed.Metrics.Pinyin100kMs - 19.85) -lt 0.001) "Expected Pinyin100kMs=19.85"
    Assert-True ($parsed.Metrics.PinyinHits -eq 10000) "Expected PinyinHits=10000"
    $evalPass = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb 64.5 -LimitSystem32Ms 250 -LimitSort100kMs 1500 -LimitPinyin100kMs 250 -LimitPeakMemoryMb 512
    Assert-True $evalPass.Passed "Expected baseline metrics to pass gate"
    $table = Format-SummaryTable -Rows $evalPass.Rows
    Assert-True ($table.Contains("| System32 Enum (ms) | 10.42 | <= 250.00 | PASS |")) "Expected formatted PASS row in summary table"
    $assertions += 8

    # 2. System32 regression must fail.
    $evalSysFail = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb 64.5 -LimitSystem32Ms 5.0 -LimitSort100kMs 1500 -LimitPinyin100kMs 250 -LimitPeakMemoryMb 512
    Assert-True (-not $evalSysFail.Passed) "Expected System32 regression to fail"
    Assert-True ($evalSysFail.Failures.Count -eq 1) "Expected 1 failure for System32 regression"
    $assertions += 2

    # 3. Sort regression must fail.
    $evalSortFail = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb 64.5 -LimitSystem32Ms 250 -LimitSort100kMs 100.0 -LimitPinyin100kMs 250 -LimitPeakMemoryMb 512
    Assert-True (-not $evalSortFail.Passed) "Expected Sort100k regression to fail"
    $assertions += 1

    # 4. Pinyin filter regression must fail.
    $evalPinyinFail = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb 64.5 -LimitSystem32Ms 250 -LimitSort100kMs 1500 -LimitPinyin100kMs 10.0 -LimitPeakMemoryMb 512
    Assert-True (-not $evalPinyinFail.Passed) "Expected Pinyin100k regression to fail"
    $assertions += 1

    # 5. Peak memory regression and unavailable peak memory must both fail.
    $evalMemFail = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb 600.0 -LimitSystem32Ms 250 -LimitSort100kMs 1500 -LimitPinyin100kMs 250 -LimitPeakMemoryMb 512
    Assert-True (-not $evalMemFail.Passed) "Expected PeakWorkingSet regression to fail"
    $evalMemMissing = Evaluate-PerfGate -Metrics $parsed.Metrics -PeakMemoryMb -1.0 -LimitSystem32Ms 250 -LimitSort100kMs 1500 -LimitPinyin100kMs 250 -LimitPeakMemoryMb 512
    Assert-True (-not $evalMemMissing.Passed) "Expected unavailable PeakWorkingSet (-1) to fail gate"
    $assertions += 2

    # 6. Malformed or incomplete output must fail.
    $badMissing = "=== rs-explorer bench-probe ===`n[real-dir] path=C:\Windows\System32 entries=10 batches=1 elapsed=1.00ms"
    $parsedBad = Parse-BenchProbeOutput -OutputText $badMissing
    Assert-True (-not $parsedBad.Ok) "Expected missing [synthetic] line to fail"
    $assertions += 1

    # 7. Zero entries/hits must fail (anti-false-green guard).
    $zeroHits = @"
[real-dir] path=C:\Windows\System32 entries=0 batches=0 elapsed=0.10ms
[synthetic] n=100000 build=1.00ms natural_sort=1.00ms pinyin_filter(xm)=1.00ms hits=0
"@
    $parsedZero = Parse-BenchProbeOutput -OutputText $zeroHits
    Assert-True (-not $parsedZero.Ok) "Expected zero entries/hits to be rejected"
    $assertions += 1

    Write-Host "ci-perf-gate.ps1 SelfTest PASSED ($assertions assertions)."
    Write-Host ""
    Write-Host $table
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

$binary = Resolve-BenchProbeBinary -ExplicitPath $BenchProbePath
Write-Host "Running performance gate: $binary --dir `"$TargetDir`" --synthetic $SyntheticCount"

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $binary
$psi.Arguments = "--dir `"$TargetDir`" --synthetic $SyntheticCount"
$psi.UseShellExecute = $false
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.CreateNoWindow = $true

$proc = New-Object System.Diagnostics.Process
$proc.StartInfo = $psi

$peakBytes = [int64]0
try {
    if (-not $proc.Start()) {
        throw "Failed to launch bench-probe process."
    }

    $stdoutTask = $proc.StandardOutput.ReadToEndAsync()
    $stderrTask = $proc.StandardError.ReadToEndAsync()

    while (-not $proc.WaitForExit(25)) {
        try {
            $proc.Refresh()
            if ($proc.PeakWorkingSet64 -gt $peakBytes) {
                $peakBytes = $proc.PeakWorkingSet64
            }
        } catch {
            # Process may exit between WaitForExit and Refresh.
        }
    }
    $proc.WaitForExit()

    try {
        $proc.Refresh()
        if ($proc.PeakWorkingSet64 -gt $peakBytes) {
            $peakBytes = $proc.PeakWorkingSet64
        }
    } catch {
        # Keep previously observed peak working set if handle stats are unavailable post-exit.
    }

    $stdoutText = $stdoutTask.GetAwaiter().GetResult()
    $stderrText = $stderrTask.GetAwaiter().GetResult()
    $exitCode = $proc.ExitCode
} finally {
    $proc.Dispose()
}

if (-not [string]::IsNullOrWhiteSpace($stdoutText)) {
    Write-Host $stdoutText.TrimEnd()
}

if ($exitCode -ne 0) {
    if (-not [string]::IsNullOrWhiteSpace($stderrText)) {
        Write-Error "bench-probe stderr: $($stderrText.TrimEnd())"
    }
    Write-Error "bench-probe exited with non-zero code $exitCode."
    exit $exitCode
}

$parsed = Parse-BenchProbeOutput -OutputText $stdoutText
if (-not $parsed.Ok) {
    Write-Error $parsed.Error
    exit 1
}

$peakMb = if ($peakBytes -gt 0) { [double]$peakBytes / (1024.0 * 1024.0) } else { -1.0 }
$eval = Evaluate-PerfGate `
    -Metrics $parsed.Metrics `
    -PeakMemoryMb $peakMb `
    -LimitSystem32Ms $MaxSystem32Ms `
    -LimitSort100kMs $MaxSort100kMs `
    -LimitPinyin100kMs $MaxPinyin100kMs `
    -LimitPeakMemoryMb $MaxPeakMemoryMb

$summaryTable = Format-SummaryTable -Rows $eval.Rows
Write-Host ""
Write-Host "### rs-explorer Performance Gate Summary"
Write-Host $summaryTable

if (-not [string]::IsNullOrWhiteSpace($env:GITHUB_STEP_SUMMARY)) {
    $summaryBlock = "`n### rs-explorer Performance Gate Summary`n`n$summaryTable`n"
    Add-Content -Path $env:GITHUB_STEP_SUMMARY -Value $summaryBlock -Encoding UTF8
}

if (-not $eval.Passed) {
    $failedNames = ($eval.Failures | ForEach-Object { $_.Name }) -join ", "
    Write-Error "Performance regression gate FAILED for: $failedNames"
    exit 1
}

Write-Host ""
Write-Host "Performance regression gate PASSED."
exit 0
