<#
.SYNOPSIS
    PowerRanger - Arch Linux 'ranger' clone for PowerShell in Rust
    Provides seamless shell integration with automatic directory changing on exit.

.DESCRIPTION
    Running 'ranger' or 'pr' launches the terminal file manager.
    When exiting with 'q', your active PowerShell session will 'cd' into the last navigated directory.
    When exiting with 'Q', the shell directory remains unchanged.

.EXAMPLE
    ranger
    pr F:\POWERRANGER
    ranger ~
#>

function global:ranger {
    [CmdletBinding()]
    param(
        [Parameter(Position = 0, Mandatory = $false)]
        [string]$Path = "."
    )

    # Locate powerranger binary (release first, then debug, then PATH)
    $scriptDir = $PSScriptRoot
    $releaseExe = Join-Path $scriptDir "target\release\powerranger.exe"
    $debugExe = Join-Path $scriptDir "target\debug\powerranger.exe"

    $cmd = Get-Command "powerranger" -ErrorAction SilentlyContinue
    $exePath = if (Test-Path $releaseExe) {
        $releaseExe
    } elseif (Test-Path $debugExe) {
        $debugExe
    } elseif ($cmd) {
        $cmd.Source
    } else {
        $null
    }

    if (-not $exePath) {
        Write-Error "PowerRanger executable not found. Please run 'cargo build --release' first."
        return
    }

    $tempFile = [System.IO.Path]::GetTempFileName()

    try {
        & $exePath --choosedir $tempFile $Path

        if (Test-Path $tempFile) {
            $targetDir = Get-Content -Raw -Path $tempFile -ErrorAction SilentlyContinue
            if (-not [string]::IsNullOrWhiteSpace($targetDir)) {
                $targetDir = $targetDir.Trim()
                if (Test-Path $targetDir) {
                    Set-Location $targetDir
                }
            }
        }
    }
    finally {
        if (Test-Path $tempFile) {
            Remove-Item -Force $tempFile -ErrorAction SilentlyContinue
        }
    }
}

Set-Alias -Name pr -Value global:ranger -Option AllScope -Force

Write-Host "⚡ PowerRanger loaded! Run 'ranger' or 'pr' to start." -ForegroundColor Cyan
