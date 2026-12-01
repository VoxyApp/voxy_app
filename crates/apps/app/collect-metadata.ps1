#Requires -Version 5.1
<#
.SYNOPSIS
    Collects static metadata from a Rust project for later LLM analysis.
    Read-only. Does not modify the project.

.PARAMETER ProjectRoot
    Path to the app crate (where Cargo.toml lives).

.PARAMETER OutDir
    Output directory. Default: <ProjectRoot>/.refactor/deslop-modules/_raw

.PARAMETER CargoTreeDepth
    cargo tree depth. Default 3.

.EXAMPLE
    .\collect-metadata.ps1 -ProjectRoot "C:\Users\green\projects\voxy_app\crates\apps\app"
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$ProjectRoot,
    [string]$OutDir = "",
    [int]$CargoTreeDepth = 3
)

$ErrorActionPreference = "Stop"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Error "cargo not found in PATH"; exit 1
}
if (-not (Test-Path $ProjectRoot)) { Write-Error "ProjectRoot does not exist: $ProjectRoot"; exit 1 }
$ProjectRoot = (Resolve-Path $ProjectRoot).Path
if (-not (Test-Path (Join-Path $ProjectRoot "Cargo.toml"))) {
    Write-Error "No Cargo.toml in $ProjectRoot"; exit 1
}
if (-not $OutDir) { $OutDir = Join-Path $ProjectRoot ".refactor/deslop-modules/_raw" }

$ExtractDir = Join-Path $OutDir "extract-per-file"
New-Item -ItemType Directory -Force -Path $OutDir, $ExtractDir | Out-Null

$ToolStatus = [System.Collections.Generic.List[object]]::new()
function Add-Status($tool, $status, $note) {
    $ToolStatus.Add([pscustomobject]@{ Tool = $tool; Status = $status; Note = $note })
}
function Write-Utf8($path, $content) {
    [System.IO.File]::WriteAllText($path, $content, [System.Text.UTF8Encoding]::new($false))
}

# ---------- 1. Enumerate .rs files ----------
Write-Host "Scanning .rs files..." -ForegroundColor Cyan
$rsFiles = [System.Collections.Generic.List[string]]::new()
$stack = [System.Collections.Generic.Stack[string]]::new()
$stack.Push($ProjectRoot)
$skipDirs = @('target', '.git', 'node_modules', '.refactor', 'dist', 'build', '.next', '.turbo')

while ($stack.Count -gt 0) {
    $dir = $stack.Pop()
    try {
        foreach ($sub in [System.IO.Directory]::GetDirectories($dir)) {
            $name = [System.IO.Path]::GetFileName($sub)
            if ($name -notin $skipDirs) { $stack.Push($sub) }
        }
        foreach ($file in [System.IO.Directory]::GetFiles($dir, "*.rs")) {
            $rsFiles.Add($file)
        }
    } catch { }
}
Write-Host "Found: $($rsFiles.Count)" -ForegroundColor Cyan

# ---------- 2. Extraction ----------
function Get-RustExtract {
    param([string]$File, [string]$RelPath)
    $lines = [System.IO.File]::ReadAllLines($File, [System.Text.Encoding]::UTF8)
    $e = [pscustomobject]@{
        Path       = $RelPath
        Loc        = $lines.Count
        Uses       = [System.Collections.Generic.List[string]]::new()
        CrateUses  = [System.Collections.Generic.List[string]]::new()
        Mods       = [System.Collections.Generic.List[string]]::new()
        PubItems   = [System.Collections.Generic.List[string]]::new()
        Impls      = [System.Collections.Generic.List[string]]::new()
        Derives    = [System.Collections.Generic.List[string]]::new()
        Todos      = [System.Collections.Generic.List[string]]::new()
    }
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $t = $lines[$i].Trim()

        if ($t -match '^use\s+([^;]+);') {
            $u = $Matches[1]
            $e.Uses.Add($u)
            if ($u -match '^crate::([\w:]+)') { $e.CrateUses.Add($Matches[1]) }
            elseif ($u -match '^super::([\w:]+)') { $e.CrateUses.Add("super::$($Matches[1])") }
        }

        if ($t -match '^(pub(\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*[;{]') {
            $vis = if ($Matches[1]) { "pub " } else { "" }
            $e.Mods.Add("$vis$($Matches[3])")
        }

        if ($t -match '^pub(\s*\([^)]*\))?\s+(.+)') {
            $sig = $t
            $j = $i + 1
            while (($sig -notmatch '[;{]') -and ($j -lt $lines.Count) -and ($j -lt $i + 6)) {
                $sig += " " + $lines[$j].Trim()
                $j++
            }
            $e.PubItems.Add($sig)
        }

        if ($t -match '^impl\b([^{;]*)') {
            $e.Impls.Add(("impl " + $Matches[1]).Trim())
        }

        if ($t -match '#\[derive\(([^)]+)\)\]') {
            $e.Derives.Add($Matches[1])
        }

        if ($t -match '\b(TODO|FIXME|unimplemented!|todo!)\b') {
            $e.Todos.Add("L$($i+1): $t")
        }
    }
    return $e
}

function Format-Extract($e) {
    $sb = [System.Text.StringBuilder]::new()
    [void]$sb.AppendLine("# $($e.Path)")
    [void]$sb.AppendLine()
    [void]$sb.AppendLine("LOC: $($e.Loc)")
    [void]$sb.AppendLine()
    if ($e.Uses.Count) {
        [void]$sb.AppendLine("## Uses")
        foreach ($u in $e.Uses) { [void]$sb.AppendLine("- $u") }
        [void]$sb.AppendLine()
    }
    if ($e.Mods.Count) {
        [void]$sb.AppendLine("## Mods")
        foreach ($m in $e.Mods) { [void]$sb.AppendLine("- $m") }
        [void]$sb.AppendLine()
    }
    if ($e.PubItems.Count) {
        [void]$sb.AppendLine("## Public API")
        foreach ($p in $e.PubItems) { [void]$sb.AppendLine("- $p") }
        [void]$sb.AppendLine()
    }
    if ($e.Impls.Count) {
        [void]$sb.AppendLine("## Impls")
        foreach ($x in $e.Impls) { [void]$sb.AppendLine("- $x") }
        [void]$sb.AppendLine()
    }
    if ($e.Derives.Count) {
        [void]$sb.AppendLine("## Derives")
        foreach ($d in $e.Derives) { [void]$sb.AppendLine("- $d") }
        [void]$sb.AppendLine()
    }
    if ($e.Todos.Count) {
        [void]$sb.AppendLine("## TODOs")
        foreach ($x in $e.Todos) { [void]$sb.AppendLine("- $x") }
        [void]$sb.AppendLine()
    }
    return $sb.ToString()
}

Write-Host "Extracting signatures..." -ForegroundColor Cyan
$extracts = [System.Collections.Generic.List[object]]::new()
$combined = [System.Text.StringBuilder]::new()
[void]$combined.AppendLine("# Extracted signatures")
[void]$combined.AppendLine()
[void]$combined.AppendLine("Generated: $(Get-Date -Format o)")
[void]$combined.AppendLine()

foreach ($f in $rsFiles) {
    $rel = $f.Substring($ProjectRoot.Length).TrimStart('\','/').Replace('\','/')
    try {
        $e = Get-RustExtract -File $f -RelPath $rel
        $extracts.Add($e)
        $md = Format-Extract $e
        $safe = $rel -replace '[\\/:*?"<>|]', '_'
        Write-Utf8 (Join-Path $ExtractDir "$safe.md") $md
        [void]$combined.AppendLine($md)
        [void]$combined.AppendLine("---")
        [void]$combined.AppendLine()
    } catch {
        Write-Host "Error on $rel : $_" -ForegroundColor Yellow
    }
}
Write-Utf8 (Join-Path $OutDir "06-extracted-signatures.md") $combined.ToString()

# ---------- 3. LOC / file tree / todos ----------
$locSorted = $extracts | Sort-Object Loc -Descending
Write-Utf8 (Join-Path $OutDir "02-loc.txt") (($locSorted | ForEach-Object { "{0,8} {1}" -f $_.Loc, $_.Path }) -join "`n")
Write-Utf8 (Join-Path $OutDir "01-file-tree.txt") (($extracts | Sort-Object Path | ForEach-Object { $_.Path }) -join "`n")

$allTodos = [System.Collections.Generic.List[string]]::new()
foreach ($e in $extracts) { foreach ($t in $e.Todos) { $allTodos.Add("$($e.Path):$t") } }
Write-Utf8 (Join-Path $OutDir "05-todos.txt") $(if ($allTodos.Count) { $allTodos -join "`n" } else { "(none)" })

# ---------- 4. Cargo ----------
Write-Host "cargo metadata / cargo tree..." -ForegroundColor Cyan
Push-Location $ProjectRoot
try {
    # Cargo writes warnings to stderr; under $ErrorActionPreference='Stop' PS 5.1
    # treats any stderr output from a native command as a terminating error.
    # Temporarily relax the policy around native calls only.
    $prevEAP = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'

    $meta = & cargo metadata --format-version 1 --no-deps 2>$null
    $metaExit = $LASTEXITCODE
    if ($metaExit -eq 0 -and $meta) {
        Write-Utf8 (Join-Path $OutDir "03-cargo-metadata.json") ($meta -join "`n")
        Add-Status "cargo metadata" "OK" ""
    } else {
        Add-Status "cargo metadata" "FAILED" "exit=$metaExit"
    }

    $tree = & cargo tree --workspace --depth $CargoTreeDepth 2>$null
    $treeExit = $LASTEXITCODE
    if ($treeExit -eq 0 -and $tree) {
        Write-Utf8 (Join-Path $OutDir "04-cargo-tree.txt") ($tree -join "`n")
        Add-Status "cargo tree" "OK" "depth=$CargoTreeDepth"
    } else {
        Add-Status "cargo tree" "FAILED" "exit=$treeExit"
    }

    $ErrorActionPreference = $prevEAP
} finally {
    Pop-Location
}

# ---------- 5. cargo-machete (optional) ----------
Write-Host "cargo machete..." -ForegroundColor Cyan
$prevEAP = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    $null = & cargo machete --version 2>$null
    if ($LASTEXITCODE -eq 0) {
        Push-Location $ProjectRoot
        try {
            $m = & cargo machete 2>$null
            Write-Utf8 (Join-Path $OutDir "08-unused-deps.txt") ($m -join "`n")
            Add-Status "cargo machete" "OK" ""
        } finally { Pop-Location }
    } else {
        Add-Status "cargo machete" "SKIPPED" "not installed (cargo install cargo-machete)"
    }
} finally {
    $ErrorActionPreference = $prevEAP
}

# ---------- 6. jscpd (optional, duplicates) ----------
Write-Host "jscpd (duplicates)..." -ForegroundColor Cyan
$prevEAP = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    if (Get-Command npx -ErrorAction SilentlyContinue) {
        $dupDir = Join-Path $OutDir "07-duplicates"
        New-Item -ItemType Directory -Force -Path $dupDir | Out-Null
        Push-Location $ProjectRoot
        try {
            $null = & npx --yes jscpd --format "rust" --min-lines 15 --min-tokens 50 --reporters json,markdown --output $dupDir "src" 2>$null
            if ($LASTEXITCODE -eq 0) {
                Add-Status "jscpd" "OK" ""
            } else {
                Add-Status "jscpd" "FAILED" "exit=$LASTEXITCODE"
            }
        } finally { Pop-Location }
    } else {
        Add-Status "jscpd" "SKIPPED" "npx not found"
    }
} finally {
    $ErrorActionPreference = $prevEAP
}

# ---------- 7. Tool status ----------
$ts = [System.Text.StringBuilder]::new()
[void]$ts.AppendLine("# Tool status")
[void]$ts.AppendLine()
[void]$ts.AppendLine("| Tool | Status | Note |")
[void]$ts.AppendLine("|------|--------|------|")
foreach ($s in $ToolStatus) {
    [void]$ts.AppendLine("| $($s.Tool) | $($s.Status) | $($s.Note) |")
}
Write-Utf8 (Join-Path $OutDir "09-tool-status.md") $ts.ToString()

# ---------- 8. Top importers ----------
$importCounts = @{}
foreach ($e in $extracts) {
    foreach ($c in $e.CrateUses) {
        if (-not $importCounts.ContainsKey($c)) { $importCounts[$c] = 0 }
        $importCounts[$c]++
    }
}
$topImports = $importCounts.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 15

# ---------- 9. Summary ----------
$sb = [System.Text.StringBuilder]::new()
[void]$sb.AppendLine("# Metadata: $([System.IO.Path]::GetFileName($ProjectRoot))")
[void]$sb.AppendLine()
[void]$sb.AppendLine("Collected: $(Get-Date -Format o)")
[void]$sb.AppendLine("Project root: $ProjectRoot")
[void]$sb.AppendLine()
[void]$sb.AppendLine("## Stats")
[void]$sb.AppendLine()
[void]$sb.AppendLine("- Rust files: $($extracts.Count)")
[void]$sb.AppendLine("- Total LOC: $(($extracts | Measure-Object Loc -Sum).Sum)")
[void]$sb.AppendLine("- Files with TODOs: $(($extracts | Where-Object { $_.Todos.Count -gt 0 }).Count)")
[void]$sb.AppendLine()
[void]$sb.AppendLine("## Contents")
[void]$sb.AppendLine()
[void]$sb.AppendLine("| File | Description |")
[void]$sb.AppendLine("|------|-------------|")
[void]$sb.AppendLine("| 00-summary.md | This file. Read it first. |")
[void]$sb.AppendLine("| 01-file-tree.txt | Paths of all .rs files |")
[void]$sb.AppendLine("| 02-loc.txt | LOC per file, sorted desc |")
[void]$sb.AppendLine("| 03-cargo-metadata.json | cargo metadata --no-deps |")
[void]$sb.AppendLine("| 04-cargo-tree.txt | cargo tree --workspace, depth $CargoTreeDepth |")
[void]$sb.AppendLine("| 05-todos.txt | TODO/FIXME/unimplemented aggregated |")
[void]$sb.AppendLine("| 06-extracted-signatures.md | All per-file extracts in one file |")
[void]$sb.AppendLine("| extract-per-file/*.md | Per-file extracts |")
[void]$sb.AppendLine("| 07-duplicates/ | jscpd results (if available) |")
[void]$sb.AppendLine("| 08-unused-deps.txt | cargo machete (if available) |")
[void]$sb.AppendLine("| 09-tool-status.md | Which tools ran, which were skipped |")
[void]$sb.AppendLine()
[void]$sb.AppendLine("## Top files by LOC (20)")
[void]$sb.AppendLine()
[void]$sb.AppendLine('```')
foreach ($e in ($locSorted | Select-Object -First 20)) {
    [void]$sb.AppendLine(("{0,8}  {1}" -f $e.Loc, $e.Path))
}
[void]$sb.AppendLine('```')
[void]$sb.AppendLine()
[void]$sb.AppendLine("## Most-imported crate paths (coupling hint)")
[void]$sb.AppendLine()
[void]$sb.AppendLine('```')
foreach ($t in $topImports) {
    [void]$sb.AppendLine(("{0,4}  {1}" -f $t.Value, $t.Key))
}
[void]$sb.AppendLine('```')
[void]$sb.AppendLine()
[void]$sb.AppendLine("## How to use this (for the architect)")
[void]$sb.AppendLine()
[void]$sb.AppendLine("Read 00 (this file), then 01, 02, 06, 09. Read source files ONLY if:")
[void]$sb.AppendLine()
[void]$sb.AppendLine("a) you need a function body to judge duplication, or")
[void]$sb.AppendLine("b) a signature is truncated or ambiguous, or")
[void]$sb.AppendLine("c) the file is a critical node of a planned step.")
[void]$sb.AppendLine()
[void]$sb.AppendLine("Log every file you read in RATIONALE.md -> section 'Files read', with a one-line reason.")
[void]$sb.AppendLine()
[void]$sb.AppendLine("## Known limitations")
[void]$sb.AppendLine()
[void]$sb.AppendLine("- Extraction is regex-based, not AST-based. Multi-line declarations may be truncated.")
[void]$sb.AppendLine("- Methods inside impl blocks are NOT extracted individually; only the impl header line is.")
[void]$sb.AppendLine("- Macro-generated code is invisible here.")
[void]$sb.AppendLine("- No call graph. Estimate coupling from 'use' statements and file paths.")
[void]$sb.AppendLine("- No function bodies. If a decision needs bodies, request specific files.")
Write-Utf8 (Join-Path $OutDir "00-summary.md") $sb.ToString()

Write-Host ""
Write-Host "Done: $OutDir" -ForegroundColor Green
Write-Host "Hand 00-summary.md to the architect (Opus) first." -ForegroundColor Green
