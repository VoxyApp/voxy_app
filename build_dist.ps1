# build_dist.ps1
param(
    [ValidateSet("portable", "v3", "native")]
    [string]$CpuTarget = "portable", # portable = any x64 PC, v3 = AVX2/FMA (modern PCs), native = current CPU only
    [bool]$UseNightly = $true,        # $true = nightly + build-std, $false = stable
    [bool]$Quiet = $true              # $true = live progress bar + errors only, $false = full cargo log
)

$ErrorActionPreference = "Stop"

$RootDir      = $PSScriptRoot
$TargetDir    = Join-Path $RootDir "target"
$ReleaseDir   = Join-Path $TargetDir "release"
$OldRelease   = Join-Path $TargetDir "old_release"
$OutputDir    = Join-Path $RootDir ".output"
$RuntimeSrc   = Join-Path $RootDir "crates\apps\app\runtime"
$RuntimeDst   = Join-Path $OutputDir "runtime"

$MovedOldRelease = $false

$SavedEnv = @{
    OPT_LEVEL     = $env:CARGO_PROFILE_RELEASE_OPT_LEVEL
    LTO           = $env:CARGO_PROFILE_RELEASE_LTO
    CODEGEN_UNITS = $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS
    PANIC         = $env:CARGO_PROFILE_RELEASE_PANIC
    STRIP         = $env:CARGO_PROFILE_RELEASE_STRIP
    RUSTFLAGS     = $env:RUSTFLAGS
}

function Write-ProgressLine {
    param(
        [int]$CompiledCount,
        [int]$EstimatedTotal,
        [string]$CurrentCrate,
        [System.Diagnostics.Stopwatch]$Timer,
        [bool]$IsLinking
    )

    $barWidth = 24
    if ($IsLinking) {
        $filled = $barWidth - 1
        $bar = ("=" * $filled) + ">"
        $pctText = "LTO"
    } else {
        $ratio = [Math]::Min(0.98, $CompiledCount / [Math]::Max(1, $EstimatedTotal))
        $filled = [int][Math]::Floor($ratio * $barWidth)
        $empty = [Math]::Max(0, $barWidth - $filled - 1)
        $bar = ("=" * $filled) + ">" + (" " * $empty)
        $pctText = "{0,3}%" -f [int]($ratio * 100)
    }

    $elapsed = $Timer.Elapsed.ToString("mm\:ss")
    $crateLabel = $CurrentCrate
    if ($crateLabel.Length -gt 28) {
        $crateLabel = $crateLabel.Substring(0, 25) + "..."
    }

    $text = "  [$bar] $pctText | $CompiledCount crates | $elapsed | $crateLabel"
    if ($text.Length -gt 86) {
        $text = $text.Substring(0, 86)
    }
    Write-Host ("`r" + $text.PadRight(88)) -NoNewline -ForegroundColor Cyan
}

function Invoke-CargoBuild {
    param(
        [string[]]$CargoArgs,
        [bool]$QuietMode,
        [System.Diagnostics.Stopwatch]$Timer,
        [int]$EstimatedTotal = 360
    )

    if (-not $QuietMode) {
        & cargo @CargoArgs
        return $LASTEXITCODE
    }

    $LogLines = [System.Collections.Generic.List[string]]::new()
    $compiled = 0
    $currentCrate = "starting..."
    $isLinking = $false

    Write-ProgressLine -CompiledCount 0 -EstimatedTotal $EstimatedTotal -CurrentCrate $currentCrate -Timer $Timer -IsLinking $false

    $PrevEAP = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & cargo @CargoArgs 2>&1 | ForEach-Object {
            $line = $_.ToString()
            $LogLines.Add($line)

            $trimmed = $line.Trim()
            if ($trimmed -match '^Compiling\s+([^\s]+)') {
                $compiled++
                $currentCrate = $Matches[1]
                # Final app crate triggers fat LTO linking
                $isLinking = ($currentCrate -eq "app")
                if ($isLinking) {
                    $currentCrate = "linking app (thin LTO)..."
                }
                Write-ProgressLine -CompiledCount $compiled -EstimatedTotal $EstimatedTotal -CurrentCrate $currentCrate -Timer $Timer -IsLinking $isLinking
            }
            elseif ($trimmed -match '^(Downloading|Fetching|Updating)\s+([^\s]+)') {
                $currentCrate = "$($Matches[1].ToLower()): $($Matches[2])"
                Write-ProgressLine -CompiledCount $compiled -EstimatedTotal $EstimatedTotal -CurrentCrate $currentCrate -Timer $Timer -IsLinking $false
            }
        }
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $PrevEAP
    }

    # Clear progress bar line
    Write-Host ("`r" + (" " * 90) + "`r") -NoNewline

    if ($exitCode -ne 0) {
        Write-Host "Build failed! Cargo output:" -ForegroundColor Red
        $tailCount = [Math]::Min(60, $LogLines.Count)
        if ($tailCount -gt 0) {
            $LogLines.GetRange($LogLines.Count - $tailCount, $tailCount) | ForEach-Object {
                Write-Host $_
            }
        }
    }

    return $exitCode
}

try {
    # 1. Backup existing target/release -> target/old_release
    if (Test-Path $ReleaseDir) {
        if (Test-Path $OldRelease) {
            Remove-Item -Recurse -Force $OldRelease
        }
        Rename-Item -Path $ReleaseDir -NewName "old_release"
        $MovedOldRelease = $true
    }

    # 2. Configure maximum size and speed optimizations
    #    LTO=thin (не fat): fat-LTO с codegen-units=1 укладывает весь крейрат в один LLVM-модуль и
    #    роняет rustc по OOM на sqlx-sqlite/windows/naga. thin-LTO даёт почти тот же размер/скорость
    #    при кратно меньшем пике памяти. codegen-units=8 режет пики на тяжёлых крейтах (sqlx, windows).
    $env:CARGO_PROFILE_RELEASE_OPT_LEVEL     = "z"
    $env:CARGO_PROFILE_RELEASE_LTO           = "thin"
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "8"
    $env:CARGO_PROFILE_RELEASE_PANIC         = "abort"
    $env:CARGO_PROFILE_RELEASE_STRIP         = "symbols"

    $RustFlagsList = @()
    switch ($CpuTarget) {
        "v3"       { $RustFlagsList += "-C target-cpu=x86-64-v3" }
        "native"   { $RustFlagsList += "-C target-cpu=native" }
        "portable" { }
    }
    if ($UseNightly) {
        $RustFlagsList += "-Z location-detail=none"
    }
    $env:RUSTFLAGS = ($RustFlagsList -join " ")

    # 3. Run cargo build
    $Stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    if ($UseNightly) {
        Write-Host "Building release [cpu=$CpuTarget, nightly+build-std]..." -ForegroundColor Cyan
        $cargoArgs = @(
            "+nightly", "build", "-p", "app", "--release",
            "-Z", "build-std=std,panic_abort",
            "-Z", "build-std-features=optimize_for_size"
        )
        $estCrates = 380
    } else {
        Write-Host "Building release [cpu=$CpuTarget, stable]..." -ForegroundColor Cyan
        $cargoArgs = @("+stable", "build", "-p", "app", "--release")
        $estCrates = 340
    }

    $buildExit = Invoke-CargoBuild -CargoArgs $cargoArgs -QuietMode $Quiet -Timer $Stopwatch -EstimatedTotal $estCrates
    if ($buildExit -ne 0) {
        throw "Cargo build failed with exit code $buildExit"
    }
    $Stopwatch.Stop()

    # 4. Prepare ./.output/ directory
    if (Test-Path $OutputDir) {
        Remove-Item -Recurse -Force $OutputDir
    }
    New-Item -ItemType Directory -Path $OutputDir | Out-Null

    $ExeFile = Get-ChildItem -Path $ReleaseDir -Filter "*.exe" | Select-Object -First 1
    if (-not $ExeFile) {
        throw "Built .exe file not found in $ReleaseDir"
    }

    Copy-Item -Path $ExeFile.FullName -Destination (Join-Path $OutputDir $ExeFile.Name)

    if (Test-Path $RuntimeSrc) {
        Copy-Item -Path $RuntimeSrc -Destination $RuntimeDst -Recurse
    } else {
        Write-Warning "Directory $RuntimeSrc not found and was not copied."
    }

    $FinalExe = Get-Item (Join-Path $OutputDir $ExeFile.Name)
    $SizeMB = [math]::Round($FinalExe.Length / 1MB, 2)
    $Elapsed = [math]::Round($Stopwatch.Elapsed.TotalSeconds, 1)

    Write-Host "Done in ${Elapsed}s -> $($FinalExe.FullName) ($SizeMB MB)" -ForegroundColor Green
}
finally {
    # 5. Restore environment variables and original target/release
    $env:CARGO_PROFILE_RELEASE_OPT_LEVEL     = $SavedEnv.OPT_LEVEL
    $env:CARGO_PROFILE_RELEASE_LTO           = $SavedEnv.LTO
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = $SavedEnv.CODEGEN_UNITS
    $env:CARGO_PROFILE_RELEASE_PANIC         = $SavedEnv.PANIC
    $env:CARGO_PROFILE_RELEASE_STRIP         = $SavedEnv.STRIP
    $env:RUSTFLAGS                           = $SavedEnv.RUSTFLAGS

    if ($MovedOldRelease -and (Test-Path $OldRelease)) {
        if (Test-Path $ReleaseDir) {
            Remove-Item -Recurse -Force $ReleaseDir
        }
        Rename-Item -Path $OldRelease -NewName "release"
    }
}
