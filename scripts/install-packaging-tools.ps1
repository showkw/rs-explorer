#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Installs pinned, SHA-256 + Authenticode verified Windows packaging tools (WiX v5.0.2 and
    Inno Setup 6.7.4) for reproducible CI release builds on x64 and ARM64 runners.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$wixVersion = "5.0.2"
$innoUrl = "https://github.com/jrsoftware/issrc/releases/download/is-6_7_4/innosetup-6.7.4.exe"
$innoSha256 = "a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c"

$dotnetTools = Join-Path $env:USERPROFILE ".dotnet\tools"
if ($env:GITHUB_PATH) {
    Add-Content -Path $env:GITHUB_PATH -Value $dotnetTools
}
$env:PATH = "$dotnetTools;$env:PATH"

$wixCmd = Get-Command "wix" -ErrorAction SilentlyContinue
$needWix = $true
if ($wixCmd) {
    $verOut = (& $wixCmd.Source --version 2>$null | Out-String).Trim()
    if ($verOut -match "^$([regex]::Escape($wixVersion))(\+|$|\s)") {
        $needWix = $false
        Write-Host "Pinned WiX Toolset v$wixVersion already installed ($verOut)."
    }
}
if ($needWix) {
    Write-Host "Installing pinned WiX Toolset v$wixVersion..."
    dotnet tool update --global wix --version $wixVersion
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $verOut = (& wix --version 2>$null | Out-String).Trim()
    if ($verOut -notmatch "^$([regex]::Escape($wixVersion))(\+|$|\s)") {
        Write-Error "Installed WiX version mismatch: expected $wixVersion, got '$verOut'"
        exit 1
    }
}

$innoCandidates = @(
    (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
    (Get-Command "ISCC.exe" -ErrorAction SilentlyContinue | ForEach-Object { $_.Source }),
    "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
    "C:\Program Files\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path -LiteralPath $_) }

$verifiedIscc = $null
foreach ($cand in $innoCandidates) {
    $candSig = Get-AuthenticodeSignature -LiteralPath $cand
    if ($candSig.Status -eq "Valid") {
        $verifiedIscc = $cand
        break
    }
}

if (-not $verifiedIscc) {
    Write-Host "Downloading pinned Inno Setup 6.7.4 from official jrsoftware/issrc release..."
    $tmpExe = Join-Path ([System.IO.Path]::GetTempPath()) "innosetup-6.7.4.exe"
    Invoke-WebRequest -Uri $innoUrl -OutFile $tmpExe -MaximumRedirection 5

    $actualHash = (Get-FileHash -LiteralPath $tmpExe -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $innoSha256) {
        Remove-Item -LiteralPath $tmpExe -Force -ErrorAction SilentlyContinue
        Write-Error "Inno Setup SHA-256 mismatch! Expected $innoSha256, got $actualHash"
        exit 1
    }

    $sig = Get-AuthenticodeSignature -LiteralPath $tmpExe
    if ($sig.Status -ne "Valid") {
        Remove-Item -LiteralPath $tmpExe -Force -ErrorAction SilentlyContinue
        Write-Error "Inno Setup installer Authenticode signature is invalid: $($sig.Status)"
        exit 1
    }

    Write-Host "Verified Inno Setup 6.7.4 SHA-256 and Authenticode ($($sig.SignerCertificate.Subject)). Installing..."
    $proc = Start-Process -FilePath $tmpExe -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CURRENTUSER" -Wait -PassThru
    Remove-Item -LiteralPath $tmpExe -Force -ErrorAction SilentlyContinue
    if ($proc.ExitCode -ne 0) {
        Write-Error "Inno Setup silent install failed with exit code $($proc.ExitCode)"
        exit $proc.ExitCode
    }

    $userInnoDir = Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6"
    $installedIscc = Join-Path $userInnoDir "ISCC.exe"
    if (-not (Test-Path -LiteralPath $installedIscc)) {
        Write-Error "Pinned Inno Setup 6.7.4 installed but ISCC.exe was not found at $installedIscc"
        exit 1
    }
    $isccSig = Get-AuthenticodeSignature -LiteralPath $installedIscc
    if ($isccSig.Status -ne "Valid") {
        Write-Error "Installed ISCC.exe Authenticode signature invalid: $($isccSig.Status)"
        exit 1
    }
    if ($env:GITHUB_PATH) {
        Add-Content -Path $env:GITHUB_PATH -Value $userInnoDir
    }
} else {
    Write-Host "Verified Authenticode-signed Inno Setup compiler at $verifiedIscc."
}

Write-Host "Windows packaging tools verified ready."
