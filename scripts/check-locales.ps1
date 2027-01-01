#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Validates completeness and key parity across all external JSON locale dictionaries.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$localesDir = Join-Path $repoRoot "crates/rs-explorer-core/locales"
$files = Get-ChildItem -LiteralPath $localesDir -Filter "*.json" | Sort-Object Name

if ($files.Count -lt 7) {
    Write-Error "Expected at least 7 locale JSON files in $localesDir, found $($files.Count)."
    exit 1
}

$baselineFile = $files | Where-Object { $_.Name -eq "en-US.json" } | Select-Object -First 1
if (-not $baselineFile) {
    Write-Error "Missing baseline locale file en-US.json."
    exit 1
}

$baselineObj = Get-Content -LiteralPath $baselineFile.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
$baselineKeys = @($baselineObj.PSObject.Properties.Name | Sort-Object)
$failed = $false

foreach ($file in $files) {
    try {
        $obj = Get-Content -LiteralPath $file.FullName -Raw -Encoding UTF8 | ConvertFrom-Json
    } catch {
        Write-Error "Invalid JSON in $($file.Name): $($_.Exception.Message)"
        $failed = $true
        continue
    }

    $keys = @($obj.PSObject.Properties.Name | Sort-Object)
    $missing = @($baselineKeys | Where-Object { $_ -notin $keys })
    $extra = @($keys | Where-Object { $_ -notin $baselineKeys })

    if ($missing.Count -gt 0) {
        Write-Error "$($file.Name) is missing keys: $($missing -join ', ')"
        $failed = $true
    }
    if ($extra.Count -gt 0) {
        Write-Error "$($file.Name) has unknown extra keys: $($extra -join ', ')"
        $failed = $true
    }

    foreach ($prop in $obj.PSObject.Properties) {
        if (-not ($prop.Value -is [string]) -or [string]::IsNullOrWhiteSpace($prop.Value)) {
            Write-Error "$($file.Name) has empty or non-string value for key '$($prop.Name)'"
            $failed = $true
        }
    }
}

if ($failed) {
    exit 1
}

Write-Host "All $($files.Count) locale JSON dictionaries valid with $($baselineKeys.Count) matching keys."
