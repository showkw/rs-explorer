# Unified Local 4-Layer Security & Red-Team Verification Cockpit for rs-explorer.
# Usage examples:
#   ./scripts/security-suite.ps1                       # Default quick suite (Layer 1 + unsafe + Layer 4 + LibAFL replay)
#   ./scripts/security-suite.ps1 -Fuzz -Seconds 60     # Add Windows-native LibAFL mutation campaign
#   ./scripts/security-suite.ps1 -Miri                 # Run pure-Rust Miri UB verification
#   ./scripts/security-suite.ps1 -Kani                 # Run Kani formal proofs (via WSL if on Windows)
#   ./scripts/security-suite.ps1 -Semgrep              # Run local Semgrep CLI against .semgrep/rs-explorer-security.yml
#   ./scripts/security-suite.ps1 -ProcmonCsv trace.csv # Audit an exported Sysinternals Procmon CSV trace
[CmdletBinding()]
param(
    [switch]$Fuzz,
    [int]$Seconds = 30,
    [switch]$Miri,
    [switch]$Kani,
    [switch]$Geiger,
    [switch]$Semgrep,
    [switch]$Procmon,
    [string]$ProcmonCsv
)

$ErrorActionPreference = "Stop"
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $repoRoot

try {
    Write-Host "=== [Layer 1] Offline Red-Team SAST Rules & Unsafe Hotspot Inventory ==="
    & (Join-Path $PSScriptRoot "check-redteam-rules.ps1") -SelfTest
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "check-redteam-rules.ps1")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "check-unsafe-inventory.ps1") -SelfTest
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "check-unsafe-inventory.ps1")
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & (Join-Path $PSScriptRoot "procmon/analyze-procmon-csv.ps1") -SelfTest
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if ($Semgrep) {
        Write-Host "=== [Layer 1b] Local Semgrep Scan ==="
        if (-not (Get-Command semgrep -ErrorAction SilentlyContinue)) {
            throw "semgrep CLI not installed locally. Install via: python -m pip install semgrep==1.190.0"
        }
        semgrep scan --config .semgrep/rs-explorer-security.yml --error --metrics=off crates tools Cargo.toml
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Geiger) {
        Write-Host "=== [Layer 2a] cargo-geiger Unsafe Crate Audit ==="
        if (-not (Get-Command cargo-geiger -ErrorAction SilentlyContinue)) {
            throw "cargo-geiger not installed locally. Install via: cargo install cargo-geiger"
        }
        cargo geiger --output-format GitHubMarkdown
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    if ($Miri) {
        Write-Host "=== [Layer 2b] Miri Pure-Rust UB Verification ==="
        rustup toolchain list | Select-String -Quiet "nightly" | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "Nightly toolchain with Miri required. Install via: rustup toolchain install nightly --component miri,rust-src"
        }
        $prevMiriFlags = $env:MIRIFLAGS
        $env:MIRIFLAGS = "-Zmiri-disable-isolation"
        try {
            cargo +nightly miri setup
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
            cargo +nightly miri test -p rs-explorer-view --locked
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
            cargo +nightly miri test -p rs-explorer-core --lib --locked -- `
                verify::miri_tests sort:: `
                search::tests::everything_and_flow_query search::tests::size_filter search::tests::mft_query_filtered `
                updater:: preview::highlight:: preview::exif:: preview::media_meta:: win_profile::shellbags:: `
                --skip parses_mp4_v0_v1_tkhd_ilst_and_moov_after_large_mdat `
                --skip parses_mp4_mvhd_v0_tkhd_v1_largesize_and_huge_id3v2_mp3_bounded
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } finally {
            $env:MIRIFLAGS = $prevMiriFlags
        }
    }

    if ($Kani) {
        Write-Host "=== [Layer 2c] Kani Formal Bounded Model Checking ==="
        if (Get-Command cargo-kani -ErrorAction SilentlyContinue) {
            cargo kani -p rs-explorer-core --tests
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } elseif (Get-Command wsl -ErrorAction SilentlyContinue) {
            # Pass working directory via `--cd` argument (zero shell string interpolation).
            wsl --cd $repoRoot -- cargo kani -p rs-explorer-core --tests
            if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        } else {
            throw "Kani requires Linux/WSL (`cargo install --locked kani-verifier && cargo kani setup`)."
        }
    }

    Write-Host "=== [Layer 3] Windows-Native LibAFL Seed Corpus Replay / Fuzzing ==="
    if ($Fuzz) {
        cargo run --release --locked --manifest-path fuzz/Cargo.toml -- --target all --seconds $Seconds
    } else {
        cargo run --release --locked --manifest-path fuzz/Cargo.toml -- --target all --corpus-only
    }
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "=== [Layer 4] Build Current App + Windows Red-Team E2E & DLL Hijack Audit ==="
    $appBin = Join-Path $repoRoot "target/quick/rs-explorer.exe"
    $running = Get-Process rs-explorer -ErrorAction SilentlyContinue
    if (-not $running) {
        cargo build --profile quick -p rs-explorer-app --locked
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } elseif (-not (Test-Path $appBin)) {
        throw "rs-explorer.exe is missing at $appBin while another instance is running; close it and re-run."
    }
    cargo test -p rs-explorer-e2e --test e2e_redteam_gates --test e2e_redteam_corpus --locked -- --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    if ($ProcmonCsv) {
        Write-Host "=== [Layer 4b] Sysinternals Procmon CSV Audit ==="
        & (Join-Path $PSScriptRoot "procmon/analyze-procmon-csv.ps1") -CsvPath $ProcmonCsv -AppDir (Join-Path $repoRoot "target/quick")
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    } elseif ($Procmon) {
        Write-Host "=== [Layer 4b] Live Sysinternals Procmon Capture ==="
        $pm = Get-Command procmon64.exe, procmon.exe -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $pm) {
            throw "Procmon64.exe not found on PATH. Download Sysinternals Process Monitor or pass -ProcmonCsv <exported.csv>."
        }
        $pml = Join-Path $env:TEMP ("rsexp-procmon-" + [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() + ".pml")
        $csv = [System.IO.Path]::ChangeExtension($pml, ".csv")
        $pmProc = Start-Process -FilePath $pm.Source -ArgumentList @("/AcceptEula", "/Quiet", "/Minimized", "/BackingFile", $pml, "/Runtime", "8") -PassThru
        Start-Sleep -Seconds 2
        # Exercise real rs-explorer.exe (--shellguard worker) during active Procmon capture window.
        $psi = New-Object System.Diagnostics.ProcessStartInfo
        $psi.FileName = $appBin
        $psi.Arguments = "--shellguard"
        $psi.UseShellExecute = $false
        $psi.RedirectStandardInput = $true
        $psi.RedirectStandardOutput = $true
        $psi.CreateNoWindow = $true
        $child = [System.Diagnostics.Process]::Start($psi)
        Start-Sleep -Seconds 2
        $child.StandardInput.Close()
        $child.WaitForExit(3000) | Out-Null
        $pmProc.WaitForExit(15000) | Out-Null
        & $pm.Source /OpenLog $pml /SaveAs $csv
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        & (Join-Path $PSScriptRoot "procmon/analyze-procmon-csv.ps1") -CsvPath $csv -AppDir (Join-Path $repoRoot "target/quick")
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }

    Write-Host ""
    Write-Host "ALL SELECTED RS-EXPLORER SECURITY LAYERS PASSED."
} finally {
    Pop-Location
}
