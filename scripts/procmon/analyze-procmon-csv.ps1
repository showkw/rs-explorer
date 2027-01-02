# Sysinternals Procmon CSV Security Trace Analyzer for rs-explorer (PS 5.1 & pwsh 7 compatible).
# Flags CWD DLL search-order hijacking, untrusted image loads, and unexpected native Explorer writes.
[CmdletBinding()]
param(
    [string]$CsvPath,
    [string]$AppDir,
    [string]$SystemRootOverride,
    [string]$ProgramFilesOverride,
    [switch]$SelfTest
)

$ErrorActionPreference = "Stop"

function Test-ProcmonRows {
    param(
        [array]$Rows,
        [string]$TrustedAppDir,
        [string]$SysRoot,
        [string]$ProgFiles
    )
    $alerts = New-Object System.Collections.Generic.List[string]
    if (-not $Rows -or $Rows.Count -eq 0) {
        $alerts.Add("EMPTY_TRACE: CSV trace contains 0 rows")
        return @{ Alerts = $alerts; Matched = 0 }
    }

    $props = $Rows[0].PSObject.Properties.Name
    foreach ($reqCol in @("Process Name", "Operation", "Path", "Result")) {
        if ($props -notcontains $reqCol) {
            $alerts.Add("MISSING_REQUIRED_COLUMN: $reqCol")
        }
    }
    if ($alerts.Count -gt 0) {
        return @{ Alerts = $alerts; Matched = 0 }
    }

    $normApp = if ($TrustedAppDir) { $TrustedAppDir.TrimEnd('\').ToLowerInvariant() + "\" } else { "" }
    $normWin = ($SysRoot.TrimEnd('\')).ToLowerInvariant() + "\"
    $normPf = ($ProgFiles.TrimEnd('\')).ToLowerInvariant() + "\"
    $normPf86 = ($ProgFiles.TrimEnd('\') + " (x86)").ToLowerInvariant() + "\"

    $trustedPrefixes = @(
        ($normWin + "system32\"),
        ($normWin + "syswow64\"),
        ($normWin + "winsxs\"),
        ($normWin + "microsoft.net\"),
        ($normWin + "assembly\"),
        $normPf,
        $normPf86
    )
    if ($normApp) { $trustedPrefixes += $normApp }

    $matched = 0
    foreach ($row in $Rows) {
        $proc = [string]$row.'Process Name'
        if ($proc -notmatch '^(?i)rs-explorer(\.exe)?$') { continue }
        $matched++
        $op = [string]$row.Operation
        $path = [string]$row.Path
        $res = [string]$row.Result
        $low = $path.ToLowerInvariant()

        $hasTraversal = ($low -match '(^|[\\/])\.\.([\\/]|$)')
        $isTrustedSys = $false
        if (-not $hasTraversal) {
            foreach ($pref in $trustedPrefixes) {
                if ($low.StartsWith($pref)) {
                    $isTrustedSys = $true
                    break
                }
            }
        }

        if ($op -eq "Load Image" -and $res -eq "SUCCESS" -and ($low.EndsWith(".dll") -or $low.EndsWith(".exe"))) {
            if (-not $isTrustedSys) {
                $alerts.Add("UNTRUSTED_IMAGE_LOAD: $path")
            }
        }
        if ($op -eq "CreateFile" -and $res -eq "NAME NOT FOUND" -and $low.EndsWith(".dll")) {
            if (-not $isTrustedSys) {
                $alerts.Add("POTENTIAL_DLL_HIJACK_PROBE: $path")
            }
        }
        if ($op -eq "RegSetValue" -and $low -match '\\explorer\\advanced\\') {
            $alerts.Add("NATIVE_EXPLORER_PREF_MUTATION: $path")
        }
    }

    if ($matched -eq 0) {
        $alerts.Add("NO_TARGET_EVENTS: trace contains zero rs-explorer.exe events")
    }
    return @{ Alerts = $alerts; Matched = $matched }
}

function Invoke-SelfTest {
    Write-Host "Running analyze-procmon-csv.ps1 self-tests..."
    $badRows = @(
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'Load Image'; Path = 'D:\Windows\System32\version.dll'; Result = 'SUCCESS' },
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'CreateFile'; Path = 'C:\Users\Contoso\AppData\Local\Temp\dwmapi.dll'; Result = 'NAME NOT FOUND' },
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'Load Image'; Path = 'C:\Windows\System32\..\Temp\evil.dll'; Result = 'SUCCESS' },
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'RegSetValue'; Path = 'HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\Hidden'; Result = 'SUCCESS' }
    )
    $badRes = Test-ProcmonRows -Rows $badRows -TrustedAppDir 'D:\Code\rs-explorer\target\quick' -SysRoot 'C:\Windows' -ProgFiles 'C:\Program Files'
    if ($badRes.Alerts.Count -ne 4) {
        throw "Self-test FAILED: expected 4 alerts, got $($badRes.Alerts.Count): $($badRes.Alerts -join '; ')"
    }

    $emptyTarget = @(
        [pscustomobject]@{ 'Process Name' = 'other.exe'; Operation = 'Load Image'; Path = 'C:\Windows\System32\kernel32.dll'; Result = 'SUCCESS' }
    )
    $emptyRes = Test-ProcmonRows -Rows $emptyTarget -TrustedAppDir 'D:\Code\rs-explorer\target\quick' -SysRoot 'C:\Windows' -ProgFiles 'C:\Program Files'
    if ($emptyRes.Alerts.Count -lt 1) {
        throw "Self-test FAILED: trace with 0 target events must fail closed"
    }

    $badCols = @(
        [pscustomobject]@{ Foo = 'bar' }
    )
    $colRes = Test-ProcmonRows -Rows $badCols -TrustedAppDir 'D:\Code\rs-explorer\target\quick' -SysRoot 'C:\Windows' -ProgFiles 'C:\Program Files'
    if ($colRes.Alerts.Count -lt 1) {
        throw "Self-test FAILED: CSV missing required columns must fail closed"
    }

    $cleanRows = @(
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'Load Image'; Path = 'C:\Windows\System32\dwmapi.dll'; Result = 'SUCCESS' },
        [pscustomobject]@{ 'Process Name' = 'rs-explorer.exe'; Operation = 'Load Image'; Path = 'D:\Code\rs-explorer\target\quick\rs-explorer.exe'; Result = 'SUCCESS' },
        [pscustomobject]@{ 'Process Name' = 'other.exe'; Operation = 'Load Image'; Path = 'D:\Temp\other.dll'; Result = 'SUCCESS' }
    )
    $cleanRes = Test-ProcmonRows -Rows $cleanRows -TrustedAppDir 'D:\Code\rs-explorer\target\quick' -SysRoot 'C:\Windows' -ProgFiles 'C:\Program Files'
    if ($cleanRes.Alerts.Count -ne 0 -or $cleanRes.Matched -ne 2) {
        throw "Self-test FAILED: clean rows unexpectedly failed: $($cleanRes.Alerts -join '; ')"
    }
    Write-Host "analyze-procmon-csv.ps1 self-tests PASSED (9 cases)."
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

if (-not $CsvPath -or -not (Test-Path $CsvPath)) {
    throw "Specify a valid exported Procmon CSV trace via -CsvPath <file.csv> (or run with -SelfTest)."
}

$sysRoot = if ($SystemRootOverride) { $SystemRootOverride } elseif ($env:SystemRoot) { $env:SystemRoot } else { "C:\Windows" }
$progFiles = if ($ProgramFilesOverride) { $ProgramFilesOverride } elseif ($env:ProgramFiles) { $env:ProgramFiles } else { "C:\Program Files" }

$rows = Import-Csv -Path $CsvPath
$result = Test-ProcmonRows -Rows $rows -TrustedAppDir $AppDir -SysRoot $sysRoot -ProgFiles $progFiles
if ($result.Alerts.Count -gt 0) {
    Write-Error ("Procmon trace audit FAILED with $($result.Alerts.Count) alert(s):`n" + ($result.Alerts -join "`n"))
    exit 1
}
Write-Host "Procmon trace audit PASSED ($($result.Matched) rs-explorer events audited; 0 violations)."
