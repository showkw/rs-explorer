#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Deterministic Issue & PR triage helper.
    Reads only GitHub event metadata; never checks out or executes untrusted PR code.
#>
Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$eventPath = $env:GITHUB_EVENT_PATH
$eventName = $env:GITHUB_EVENT_NAME
$token = $env:GH_TOKEN
$repo = $env:GITHUB_REPOSITORY

if ([string]::IsNullOrWhiteSpace($eventPath) -or -not (Test-Path -LiteralPath $eventPath)) {
    Write-Host "No GITHUB_EVENT_PATH; skipping."
    exit 0
}
if ([string]::IsNullOrWhiteSpace($token) -or [string]::IsNullOrWhiteSpace($repo)) {
    Write-Error "GH_TOKEN and GITHUB_REPOSITORY are required."
    exit 1
}

$headers = @{
    Authorization          = "Bearer $token"
    Accept                 = "application/vnd.github+json"
    "X-GitHub-Api-Version" = "2022-11-28"
    "User-Agent"           = "rs-explorer-issue-triage"
}

function Ensure-LabelExists {
    param([string]$Name, [string]$Color, [string]$Description)
    $encoded = [System.Uri]::EscapeDataString($Name)
    try {
        Invoke-RestMethod -Method Get -Uri "https://api.github.com/repos/$repo/labels/$encoded" -Headers $headers | Out-Null
    } catch {
        $body = @{ name = $Name; color = $Color; description = $Description } | ConvertTo-Json -Compress
        try {
            Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$repo/labels" -Headers $headers -Body $body -ContentType "application/json" | Out-Null
        } catch {
            Write-Host "Label '$Name' creation raced or skipped: $($_.Exception.Message)"
        }
    }
}

function Add-IssueLabel {
    param([int]$Number, [string]$Label)
    $body = @{ labels = @($Label) } | ConvertTo-Json -Compress
    Invoke-RestMethod -Method Post -Uri "https://api.github.com/repos/$repo/issues/$Number/labels" -Headers $headers -Body $body -ContentType "application/json" | Out-Null
    Write-Host "Added label '$Label' to #$Number."
}

function Remove-IssueLabel {
    param([int]$Number, [string]$Label)
    $encoded = [System.Uri]::EscapeDataString($Label)
    try {
        Invoke-RestMethod -Method Delete -Uri "https://api.github.com/repos/$repo/issues/$Number/labels/$encoded" -Headers $headers | Out-Null
        Write-Host "Removed label '$Label' from #$Number."
    } catch {
        Write-Host "Label '$Label' was not present on #$Number."
    }
}

$payload = Get-Content -LiteralPath $eventPath -Raw -Encoding UTF8 | ConvertFrom-Json
$action = [string]$payload.action

if ($eventName -eq "issues") {
    $issue = $payload.issue
    $num = [int]$issue.number
    $labels = @($issue.labels | ForEach-Object { [string]$_.name })
    $triagedSet = @("confirmed", "planned", "needs-info", "out-of-scope", "wontfix", "duplicate")

    if ($action -eq "opened") {
        if ("needs-triage" -notin $labels) {
            Ensure-LabelExists -Name "needs-triage" -Color "FBCA04" -Description "Awaiting initial maintainer triage"
            Add-IssueLabel -Number $num -Label "needs-triage"
        }
    } elseif ($action -eq "labeled") {
        $added = [string]$payload.label.name
        if ($added -in $triagedSet -and "needs-triage" -in $labels) {
            Remove-IssueLabel -Number $num -Label "needs-triage"
        }
    } elseif ($action -eq "closed") {
        if ("needs-triage" -in $labels) {
            Remove-IssueLabel -Number $num -Label "needs-triage"
        }
    } elseif ($action -eq "edited") {
        $sender = [string]$payload.sender.login
        if ($sender -eq [string]$issue.user.login -and "needs-info" -in $labels) {
            Remove-IssueLabel -Number $num -Label "needs-info"
            Ensure-LabelExists -Name "needs-triage" -Color "FBCA04" -Description "Awaiting initial maintainer triage"
            Add-IssueLabel -Number $num -Label "needs-triage"
        }
    }
} elseif ($eventName -eq "issue_comment" -and $action -eq "created") {
    $issue = $payload.issue
    $num = [int]$issue.number
    $labels = @($issue.labels | ForEach-Object { [string]$_.name })
    $commenter = [string]$payload.comment.user.login
    if ($commenter -eq [string]$issue.user.login -and "needs-info" -in $labels) {
        Remove-IssueLabel -Number $num -Label "needs-info"
        Ensure-LabelExists -Name "needs-triage" -Color "FBCA04" -Description "Awaiting initial maintainer triage"
        Add-IssueLabel -Number $num -Label "needs-triage"
    }
} elseif ($eventName -eq "pull_request_target") {
    $pr = $payload.pull_request
    $num = [int]$pr.number
    $labels = @($pr.labels | ForEach-Object { [string]$_.name })
    if ($action -in @("opened", "reopened", "ready_for_review") -and (-not $pr.draft)) {
        if ("needs-triage" -notin $labels) {
            Ensure-LabelExists -Name "needs-triage" -Color "FBCA04" -Description "Awaiting initial maintainer triage"
            Add-IssueLabel -Number $num -Label "needs-triage"
        }
    }
}
