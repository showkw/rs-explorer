#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Stages all official Windows distribution packages (portable .exe, portable .zip,
    Inno Setup -setup.exe, and WiX .msi) plus per-arch SHA256SUMS.
#>
param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("x64", "arm64")]
    [string]$Arch,

    [Parameter(Mandatory = $true)]
    [string]$Target,

    [Parameter(Mandatory = $true)]
    [ValidatePattern('^[0-9A-Za-z._-]+$')]
    [string]$Label,

    [Parameter(Mandatory = $true)]
    [string]$Version,

    [Parameter(Mandatory = $true)]
    [string]$BinDir,

    [Parameter(Mandatory = $true)]
    [string]$OutDir,

    [switch]$RequireInstallers
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($Label.Contains("..")) {
    Write-Error "Label '$Label' must not contain '..'"
    exit 1
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$binFull = (Resolve-Path $BinDir).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$outFull = (Resolve-Path $OutDir).Path

$exeSrc = Join-Path $binFull "rs-explorer.exe"
$probeSrc = Join-Path $binFull "bench-probe.exe"
if (-not (Test-Path -LiteralPath $exeSrc)) {
    Write-Error "Missing rs-explorer.exe in $binFull"
    exit 1
}
if (-not (Test-Path -LiteralPath $probeSrc)) {
    Write-Error "Missing bench-probe.exe in $binFull"
    exit 1
}

# Pure numeric Major.Minor.Patch for MSI / Inno Setup metadata.
if ($Version -notmatch '^(\d+\.\d+\.\d+)') {
    Write-Error "Version '$Version' must start with numeric Major.Minor.Patch"
    exit 1
}
$numericVersion = $Matches[1]

$produced = New-Object System.Collections.Generic.List[string]

# 1. Standalone single-file portable .exe
$portableExeName = "rs-explorer-$Label-$Arch-portable.exe"
$portableExePath = Join-Path $outFull $portableExeName
Copy-Item -LiteralPath $exeSrc -Destination $portableExePath -Force
$produced.Add($portableExePath)

# 2. Portable .zip (complete folder with docs, notices & bench-probe)
$zipBase = "rs-explorer-$Label-$Arch-portable"
$stageDir = Join-Path $outFull "_stage_$zipBase"
if (Test-Path -LiteralPath $stageDir) {
    Remove-Item -LiteralPath $stageDir -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
Copy-Item -LiteralPath $exeSrc -Destination $stageDir
Copy-Item -LiteralPath $probeSrc -Destination $stageDir
foreach ($doc in @("LICENSE", "README.md", "PRIVACY.md", "THIRD-PARTY-NOTICES.txt")) {
    Copy-Item -LiteralPath (Join-Path $repoRoot $doc) -Destination $stageDir
}
$zipPath = Join-Path $outFull "$zipBase.zip"
Compress-Archive -Path "$stageDir/*" -DestinationPath $zipPath -Force
Remove-Item -LiteralPath $stageDir -Recurse -Force
$produced.Add($zipPath)

# 3. Inno Setup Windows Installer (-setup.exe)
$isccCandidates = @(
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
    (Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }),
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path -LiteralPath $_) }
$iscc = $null
foreach ($cand in $isccCandidates) {
    $sig = Get-AuthenticodeSignature -LiteralPath $cand
    if ($sig.Status -eq "Valid") {
        $iscc = $cand
        break
    }
}

if ($iscc) {
    $setupBase = "rs-explorer-$Label-$Arch-setup"
    $issPath = Join-Path $repoRoot "packaging\windows\rs-explorer.iss"
    & $iscc `
        "/DMyAppVersion=$numericVersion" `
        "/DMyArch=$Arch" `
        "/DBinDir=$binFull" `
        "/DRepoRoot=$repoRoot" `
        "/DOutDir=$outFull" `
        "/DOutBaseName=$setupBase" `
        $issPath
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Inno Setup compiler failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
    $setupPath = Join-Path $outFull "$setupBase.exe"
    if (-not (Test-Path -LiteralPath $setupPath)) {
        Write-Error "Expected Inno Setup output missing: $setupPath"
        exit 1
    }
    $produced.Add($setupPath)
} elseif ($RequireInstallers) {
    Write-Error "Inno Setup (ISCC.exe) is required but not installed."
    exit 1
} else {
    Write-Warning "ISCC.exe not found; skipped Inno Setup -setup.exe build."
}

# 4. WiX Toolset v5 Windows Installer (.msi)
$wix = Get-Command "wix" -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }
if (-not $wix) {
    $dotnetToolWix = Join-Path $env:USERPROFILE ".dotnet\tools\wix.exe"
    if (Test-Path -LiteralPath $dotnetToolWix) {
        $wix = $dotnetToolWix
    }
}

if ($wix) {
    $msiName = "rs-explorer-$Label-$Arch.msi"
    $msiPath = Join-Path $outFull $msiName
    $wxsPath = Join-Path $repoRoot "packaging\windows\rs-explorer.wxs"
    $assetsDir = Join-Path $repoRoot "assets"
    & $wix build $wxsPath `
        -arch $Arch `
        -d "Version=$numericVersion" `
        -d "BinDir=$binFull" `
        -d "AssetsDir=$assetsDir" `
        -d "RepoRoot=$repoRoot" `
        -o $msiPath
    if ($LASTEXITCODE -ne 0) {
        Write-Error "WiX MSI build failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
    if (-not (Test-Path -LiteralPath $msiPath)) {
        Write-Error "Expected WiX MSI output missing: $msiPath"
        exit 1
    }
    $produced.Add($msiPath)
} elseif ($RequireInstallers) {
    Write-Error "WiX Toolset (wix.exe) is required but not installed."
    exit 1
} else {
    Write-Warning "wix.exe not found; skipped WiX .msi build."
}

# 5. Per-architecture SHA-256 checksums covering every generated artifact
$sumLines = $produced | Sort-Object { [System.IO.Path]::GetFileName($_) } | ForEach-Object {
    $h = (Get-FileHash -LiteralPath $_ -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $([System.IO.Path]::GetFileName($_))"
}
$sumPath = Join-Path $outFull "SHA256SUMS-$Arch.txt"
[System.IO.File]::WriteAllText(
    $sumPath,
    ($sumLines -join "`n") + "`n",
    [System.Text.UTF8Encoding]::new($false)
)

Write-Host "Packaged $($produced.Count) release artifact(s) for $Arch ($Target):"
$sumLines | ForEach-Object { Write-Host "  $_" }
