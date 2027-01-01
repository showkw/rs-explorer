#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Folds suspicious external comments on public Issues/Discussions that urge users to
    download and execute remote scripts (classic malware comment-bot pattern).
    Reads comment data exclusively from GITHUB_EVENT_PATH JSON; never interpolates text into shells.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$eventPath = $env:GITHUB_EVENT_PATH
$token = $env:GH_TOKEN
if ([string]::IsNullOrWhiteSpace($eventPath) -or -not (Test-Path -LiteralPath $eventPath)) {
    Write-Host "No GITHUB_EVENT_PATH present; skipping."
    exit 0
}
if ([string]::IsNullOrWhiteSpace($token)) {
    Write-Error "GH_TOKEN is required."
    exit 1
}

$payload = Get-Content -LiteralPath $eventPath -Raw -Encoding UTF8 | ConvertFrom-Json
$comment = $payload.comment
if ($null -eq $comment) {
    Write-Host "No comment object in event payload; skipping."
    exit 0
}

$body = [string]$comment.body
$nodeId = [string]$comment.node_id
$author = [string]$comment.user.login
$assoc = [string]$comment.author_association

if ($assoc -in @("OWNER", "MEMBER", "COLLABORATOR", "CONTRIBUTOR")) {
    Write-Host "Skipping trusted association '$assoc' ($author)."
    exit 0
}

$patterns = @(
    '(?i)(curl|wget|iwr|irm|invoke-webrequest|invoke-restmethod)\b[^\r\n]{0,240}\|\s*(sh|bash|zsh|pwsh|powershell|iex|invoke-expression)\b',
    '(?i)powershell(?:\.exe)?\b[^\r\n]{0,120}-(?:e|enc|encodedcommand)\s+[A-Za-z0-9+/=]{20,}',
    '(?i)\b(mshta|certutil)\b[^\r\n]{0,120}https?://',
    '(?i)\b(bitsadmin|regsvr32)\b[^\r\n]{0,120}https?://'
)

$matched = $false
foreach ($pat in $patterns) {
    if ($body -match $pat) {
        $matched = $true
        break
    }
}

if (-not $matched) {
    Write-Host "Comment $nodeId passed guard checks."
    exit 0
}

Write-Host "Suspicious download-and-execute pattern detected in comment $nodeId by $author; minimizing as SPAM."
$graphql = @{
    query     = 'mutation($id: ID!) { minimizeComment(input: { subjectId: $id, classifier: SPAM }) { minimizedComment { isMinimized } } }'
    variables = @{ id = $nodeId }
} | ConvertTo-Json -Compress

$headers = @{
    Authorization = "Bearer $token"
    Accept        = "application/vnd.github+json"
    "User-Agent"  = "rs-explorer-comment-guard"
}

$resp = Invoke-RestMethod -Method Post -Uri "https://api.github.com/graphql" -Headers $headers -Body $graphql -ContentType "application/json"
if ($resp.PSObject.Properties['errors'] -and $resp.errors) {
    Write-Error "Failed to minimize comment: $($resp.errors | ConvertTo-Json -Compress)"
    exit 1
}
$minimized = $false
if ($resp.PSObject.Properties['data'] -and $resp.data -and $resp.data.PSObject.Properties['minimizeComment'] -and $resp.data.minimizeComment -and $resp.data.minimizeComment.PSObject.Properties['minimizedComment']) {
    $minimized = [bool]$resp.data.minimizeComment.minimizedComment.isMinimized
}
if (-not $minimized) {
    Write-Error "GitHub GraphQL minimizeComment did not confirm minimization for $nodeId."
    exit 1
}
Write-Host "Minimized comment $nodeId successfully."
