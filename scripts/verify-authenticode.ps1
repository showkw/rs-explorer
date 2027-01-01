#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Verifies Windows Authenticode signatures and optional RFC 3161 timestamps on PE files.
#>
param(
    [Parameter(Mandatory = $true)]
    [string[]]$Files,
    [bool]$RequireTimestamp = $true
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$failed = $false
foreach ($file in $Files) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        Write-Error "File not found for Authenticode verification: $file"
        $failed = $true
        continue
    }
    $sig = Get-AuthenticodeSignature -LiteralPath $file
    if ($sig.Status -ne "Valid") {
        Write-Error "Authenticode signature invalid for $file (Status=$($sig.Status), Message=$($sig.StatusMessage))"
        $failed = $true
        continue
    }
    if ($RequireTimestamp -and $null -eq $sig.TimeStamperCertificate) {
        Write-Error "Missing RFC 3161 timestamp certificate on $file"
        $failed = $true
        continue
    }
    $subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { "Unknown" }
    Write-Host "Verified Authenticode signature: $file (Signer: $subject)"
}

if ($failed) {
    exit 1
}
