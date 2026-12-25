[CmdletBinding()]
param(
    [string]$ScreensDir = ".\screens",
    [string]$OutFile = ".\test_report.log",
    [switch]$Save,
    [switch]$SkipCargoTest
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

$totalSw = [System.Diagnostics.Stopwatch]::StartNew()
$outFullPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutFile)
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$script:ReportWriter = New-Object System.IO.StreamWriter($outFullPath, $false, $utf8NoBom)
$script:ReportWriter.AutoFlush = $true

# Build Unicode glyphs at runtime so PS 5.1 parses UTF-8 without BOM safely
$script:SpinnerFrames = @(
    [string][char]0x280B, [string][char]0x2819, [string][char]0x2839, [string][char]0x2838,
    [string][char]0x283C, [string][char]0x2834, [string][char]0x2826, [string][char]0x2827,
    [string][char]0x2807, [string][char]0x280F
)
$script:BarFull = [string][char]0x2588
$script:BarEmpty = [string][char]0x2591
$script:Ellipsis = [string][char]0x2026
$script:SpinIdx = 0

function Get-ConsoleWidth {
    try {
        $w = [Console]::WindowWidth
        if ($w -gt 20) { return $w }
    } catch {}
    return 100
}

function Write-ProgressLine {
    param(
        [int]$StepIndex,
        [int]$TotalSteps,
        [string]$Label,
        [string]$Detail = ""
    )
    $spin = $script:SpinnerFrames[$script:SpinIdx % $script:SpinnerFrames.Count]
    $script:SpinIdx++

    $barWidth = 20
    $ratio = if ($TotalSteps -gt 0) { [Math]::Min(1.0, ($StepIndex - 1) / [double]$TotalSteps) } else { 0.0 }
    $filled = [int][Math]::Floor($ratio * $barWidth)
    $bar = ($script:BarFull * $filled) + ($script:BarEmpty * ($barWidth - $filled))
    $pct = [int][Math]::Round($ratio * 100)
    $elapsed = "{0:mm\:ss}" -f $totalSw.Elapsed

    $text = "$spin [$bar] {0,3}% ({1}/{2}) {3} | {4}" -f $pct, $StepIndex, $TotalSteps, $elapsed, $Label
    if ($Detail) {
        $text += " - $Detail"
    }

    $maxWidth = (Get-ConsoleWidth) - 1
    if ($text.Length -gt $maxWidth) {
        $text = $text.Substring(0, $maxWidth - 1) + $script:Ellipsis
    } else {
        $text = $text.PadRight($maxWidth)
    }

    [Console]::Write("`r$text")
}

function Clear-ProgressLine {
    $maxWidth = (Get-ConsoleWidth) - 1
    [Console]::Write("`r" + (" " * $maxWidth) + "`r")
}

function Format-ProcessArgs {
    param([string[]]$ArgsList)
    $quoted = foreach ($a in $ArgsList) {
        if ([string]::IsNullOrEmpty($a)) {
            '""'
        } elseif ($a -notmatch '[\s"]') {
            $a
        } else {
            $escaped = $a -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1'
            "`"$escaped`""
        }
    }
    return ($quoted -join " ")
}

function Get-LiveDetail {
    param([string]$Line)
    $t = $Line.Trim()
    if ($t -match '^(Compiling|Checking|Finished|Running)\s+(.+)$') {
        return $t
    }
    if ($t -match '^test\s+(\S+)\s+\.\.\.\s+(\w+)$') {
        return "test $($Matches[1]) ($($Matches[2]))"
    }
    if ($t -match '^===\s+(\[#\d+\s+\w+\])\s+(.+?)\s+\(') {
        $tag = $Matches[1]
        $leaf = Split-Path -Leaf $Matches[2]
        return "$tag $leaf"
    }
    return $null
}

function Invoke-Step {
    param(
        [int]$StepIndex,
        [int]$TotalSteps,
        [string]$Label,
        [string]$FilePath,
        [string[]]$Arguments
    )
    $ts = Get-Date -Format "HH:mm:ss"
    $script:ReportWriter.WriteLine("")
    $script:ReportWriter.WriteLine("================================================================================")
    $script:ReportWriter.WriteLine("  [$ts] Step $StepIndex/$TotalSteps`: $Label")
    $script:ReportWriter.WriteLine("================================================================================")
    $script:ReportWriter.WriteLine("> $FilePath $($Arguments -join ' ')")

    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $FilePath
    $psi.Arguments = Format-ProcessArgs -ArgsList $Arguments
    $psi.WorkingDirectory = (Get-Location).Path
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.StandardOutputEncoding = [System.Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [System.Text.Encoding]::UTF8

    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    $stepSw = [System.Diagnostics.Stopwatch]::StartNew()
    $tail = New-Object 'System.Collections.Generic.Queue[string]'
    $detail = ""

    try {
        [void]$proc.Start()
        $outTask = $proc.StandardOutput.ReadLineAsync()
        $errTask = $proc.StandardError.ReadLineAsync()
        $outOpen = $true
        $errOpen = $true

        while (-not $proc.HasExited -or $outOpen -or $errOpen) {
            $hadOutput = $false

            if ($outOpen -and $outTask.IsCompleted) {
                $line = $outTask.GetAwaiter().GetResult()
                if ($null -eq $line) {
                    $outOpen = $false
                } else {
                    $hadOutput = $true
                    $script:ReportWriter.WriteLine($line)
                    $tail.Enqueue($line)
                    if ($tail.Count -gt 25) { [void]$tail.Dequeue() }
                    $d = Get-LiveDetail -Line $line
                    if ($d) { $detail = $d }
                    $outTask = $proc.StandardOutput.ReadLineAsync()
                }
            }

            if ($errOpen -and $errTask.IsCompleted) {
                $line = $errTask.GetAwaiter().GetResult()
                if ($null -eq $line) {
                    $errOpen = $false
                } else {
                    $hadOutput = $true
                    $script:ReportWriter.WriteLine($line)
                    $tail.Enqueue($line)
                    if ($tail.Count -gt 25) { [void]$tail.Dequeue() }
                    $d = Get-LiveDetail -Line $line
                    if ($d) { $detail = $d }
                    $errTask = $proc.StandardError.ReadLineAsync()
                }
            }

            if (-not $hadOutput) {
                Write-ProgressLine -StepIndex $StepIndex -TotalSteps $TotalSteps -Label $Label -Detail $detail
                Start-Sleep -Milliseconds 80
            }
        }

        $proc.WaitForExit()
        $exitCode = $proc.ExitCode
        $stepSw.Stop()
        $statusTag = if ($exitCode -eq 0) { "OK" } else { "FAIL exit=$exitCode" }
        $script:ReportWriter.WriteLine(("[{0}] [{1}] Finished in {2:N2}s" -f (Get-Date -Format "HH:mm:ss"), $statusTag, $stepSw.Elapsed.TotalSeconds))

        if ($exitCode -ne 0) {
            Clear-ProgressLine
            Write-Host ("[FAIL] Step {0}/{1}: {2} (exit={3})" -f $StepIndex, $TotalSteps, $Label, $exitCode) -ForegroundColor Red
            Write-Host "--- Last lines ---" -ForegroundColor DarkGray
            foreach ($l in $tail) { Write-Host $l }
            Write-Host "Full log: $outFullPath" -ForegroundColor Yellow
            throw "Step failed: $Label"
        }
    } finally {
        if ($proc -and -not $proc.HasExited) {
            try { $proc.Kill() } catch {}
        }
        if ($proc) { $proc.Dispose() }
    }
}

try {
    $cargoExe = (Get-Command cargo -ErrorAction Stop).Source

    Write-ProgressLine -StepIndex 1 -TotalSteps 1 -Label "Scanning workspace & screenshots..."

    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $metaRaw = (& $cargoExe metadata --format-version 1 --no-deps 2>$null) -join "`n"
    $metaExit = $LASTEXITCODE
    $ErrorActionPreference = $prevEap
    if ($metaExit -ne 0) {
        throw "cargo metadata failed with exit code $metaExit"
    }
    $metaJson = $metaRaw | ConvertFrom-Json
    $analyzeExe = Join-Path $metaJson.target_directory "release\examples\analyze_frame.exe"

    $imageExts = @(".png", ".jpg", ".jpeg", ".bmp", ".webp")
    $images = @()
    $seqDirs = @()

    if (Test-Path $ScreensDir) {
        $images = @(Get-ChildItem -Path $ScreensDir -File |
            Where-Object { $imageExts -contains $_.Extension.ToLowerInvariant() } |
            Sort-Object Name |
            ForEach-Object { $_.FullName })

        $seqDirs = @(Get-ChildItem -Path $ScreensDir -Directory | Sort-Object Name)
    }

    $steps = New-Object 'System.Collections.Generic.List[hashtable]'

    if (-not $SkipCargoTest) {
        $steps.Add(@{
            Label = "Cargo tests (lib + tile_poc + zero_alloc)"
            FilePath = $cargoExe
            Args = @("test", "--release", "--lib", "--tests")
        })
    }

    $steps.Add(@{
        Label = "Build analyze_frame (release)"
        FilePath = $cargoExe
        Args = @("build", "--release", "--example", "analyze_frame")
    })

    $steps.Add(@{ Label = "Synthetic UI + White Noise (Desktop)"; FilePath = $analyzeExe; Args = @("--desktop") })
    $steps.Add(@{ Label = "Synthetic UI + White Noise (Mobile)"; FilePath = $analyzeExe; Args = @("--mobile") })

    if ($images.Count -gt 0) {
        foreach ($profile in @("--desktop", "--mobile", "--eco")) {
            $argsList = @($profile, "--keyframes")
            if ($Save -and $profile -eq "--mobile") { $argsList += "--save" }
            $argsList += $images
            $steps.Add(@{
                Label = "Keyframes ($profile, $($images.Count) imgs)"
                FilePath = $analyzeExe
                Args = $argsList
            })
        }

        foreach ($img in $images) {
            $imgName = Split-Path -Leaf $img
            $steps.Add(@{
                Label = "Static + RIR: $imgName"
                FilePath = $analyzeExe
                Args = @("--mobile", $img, $img, $img)
            })
            $steps.Add(@{
                Label = "Static --no-rir: $imgName"
                FilePath = $analyzeExe
                Args = @("--mobile", "--no-rir", $img, $img)
            })
        }
    }

    foreach ($dir in $seqDirs) {
        $seqFrames = @(Get-ChildItem -Path $dir.FullName -File |
            Where-Object { $imageExts -contains $_.Extension.ToLowerInvariant() } |
            Sort-Object Name |
            ForEach-Object { $_.FullName })

        if ($seqFrames.Count -ge 2) {
            foreach ($profile in @("--desktop", "--mobile")) {
                $argsList = @($profile)
                if ($Save -and $profile -eq "--mobile") { $argsList += "--save" }
                $argsList += $seqFrames
                $steps.Add(@{
                    Label = "Sequence '$($dir.Name)' ($profile)"
                    FilePath = $analyzeExe
                    Args = $argsList
                })
            }
        }
    }

    $totalSteps = $steps.Count
    for ($i = 0; $i -lt $totalSteps; $i++) {
        $s = $steps[$i]
        Invoke-Step -StepIndex ($i + 1) -TotalSteps $totalSteps -Label $s.Label -FilePath $s.FilePath -Arguments $s.Args
    }

    $totalSw.Stop()
    Clear-ProgressLine
    $fullBar = $script:BarFull * 20
    $summary = "[OK] [{0}] 100% ({1}/{1}) in {2:N2}s -> {3}" -f $fullBar, $totalSteps, $totalSw.Elapsed.TotalSeconds, $outFullPath
    Write-Host $summary -ForegroundColor Green
    $script:ReportWriter.WriteLine("`n$summary")
} finally {
    if ($script:ReportWriter) {
        $script:ReportWriter.Dispose()
    }
}
