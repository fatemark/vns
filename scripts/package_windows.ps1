# Package the game as a standalone Windows folder (and optional zip). See scripts/PACKAGING.md.
#
#   powershell -ExecutionPolicy Bypass -File scripts\package_windows.ps1 [-Zip]
#
# Run on a Windows machine with the usual build setup (Rust MSVC toolchain and FFMPEG_DIR
# pointing at a shared FFmpeg 7.x dev build, as described in cargo.toml). Output goes to
# target\package\windows\<Title>\ (change the base with the PACKAGE_OUT environment variable).
# The development tree is read, never modified: the folder is built entirely from copies, and
# only the files the game actually uses (game --export-assets) are staged.

param([switch]$Zip)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

$OutBase = if ($env:PACKAGE_OUT) { $env:PACKAGE_OUT } else { Join-Path $RepoRoot "target\package" }
# The game is read from resources\ unless the GAME_ROOT environment variable names another folder.
$GameRoot = if ($env:GAME_ROOT) { $env:GAME_ROOT } else { "resources" }

Write-Host "==> building release binary"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "==> exporting used-asset manifest"
$ManifestPath = Join-Path $OutBase "used_assets.json"
& target\release\game.exe --game $GameRoot --export-assets $ManifestPath
if ($LASTEXITCODE -ne 0) { throw "asset export failed" }
$Manifest = Get-Content $ManifestPath -Raw | ConvertFrom-Json

$Presentation = Get-Content (Join-Path $GameRoot "game\presentation.json") -Raw | ConvertFrom-Json
$Title = $Presentation.window.title

$Stage = Join-Path $OutBase "windows\$Title"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force $Stage | Out-Null

Write-Host "==> staging binary and $($Manifest.file_count) asset files into $Stage"
Copy-Item "target\release\game.exe" (Join-Path $Stage "$Title.exe")
$CreatedDirs = New-Object 'System.Collections.Generic.HashSet[string]'
# Manifest paths are relative to the game root; the shipped game reads them from resources\.
foreach ($File in $Manifest.files) {
    $Destination = Join-Path (Join-Path $Stage "resources") ($File -replace '/', '\')
    $DestinationDir = Split-Path -Parent $Destination
    if ($CreatedDirs.Add($DestinationDir) -and -not (Test-Path $DestinationDir)) {
        New-Item -ItemType Directory -Force $DestinationDir | Out-Null
    }
    [System.IO.File]::Copy((Join-Path $Manifest.root ($File -replace '/', '\')), $Destination, $true)
}

Write-Host "==> bundling FFmpeg DLLs"
if ($env:FFMPEG_DIR -and (Test-Path (Join-Path $env:FFMPEG_DIR "bin"))) {
    $Dlls = Get-ChildItem (Join-Path $env:FFMPEG_DIR "bin") -Filter *.dll
    foreach ($Dll in $Dlls) { Copy-Item $Dll.FullName $Stage }
    Write-Host "    copied $($Dlls.Count) DLLs from $env:FFMPEG_DIR\bin"
} else {
    Write-Warning ("FFMPEG_DIR is not set (or has no bin\ directory). If the game links FFmpeg " +
        "dynamically, its DLLs (avcodec-*.dll, avformat-*.dll, avutil-*.dll, swresample-*.dll, " +
        "swscale-*.dll) must be placed next to the exe or it will not start.")
}

Write-Host "==> verifying the staged folder is complete (lint inside the folder)"
# The dev tree legitimately references some not-yet-authored art; only a file that lint could
# find in the dev tree but not in the staged folder is a packaging failure.
# Lint reports (warnings included) go to stdout; "... file <path>" lines name absent files.
function Get-MissingFiles($Output) {
    @($Output | ForEach-Object {
        if ("$_" -match ' file (.+)$') { $Matches[1] }
    } | Sort-Object -Unique)
}
$DevMissing = Get-MissingFiles (& target\release\game.exe --game $GameRoot --lint)
if ($LASTEXITCODE -ne 0) { throw "lint failed in the dev tree; fix scripts before packaging" }
Push-Location $Stage
try {
    $StagedMissing = Get-MissingFiles (& ".\$Title.exe" --lint)
    if ($LASTEXITCODE -ne 0) { throw "lint failed inside the staged folder" }
} finally {
    Pop-Location
}
$NewMissing = @($StagedMissing | Where-Object { $DevMissing -notcontains $_ })
if ($NewMissing.Count -gt 0) {
    $NewMissing | ForEach-Object { Write-Host "  missing from package: $_" }
    throw "files referenced by scripts are absent from the staged folder"
}
Write-Host "    staged lint matches the dev tree (no newly missing files)"

if ($Zip) {
    Write-Host "==> zipping"
    $ZipPath = Join-Path $OutBase "windows\$Title-windows.zip"
    if (Test-Path $ZipPath) { Remove-Item -Force $ZipPath }
    # tar.exe ships with Windows 10+; -a picks zip format from the extension.
    tar.exe -a -c -f $ZipPath -C (Join-Path $OutBase "windows") $Title
    if ($LASTEXITCODE -ne 0) { throw "zip creation failed" }
}

$SizeGB = "{0:N2}" -f ((Get-ChildItem $Stage -Recurse | Measure-Object Length -Sum).Sum / 1GB)
Write-Host ""
Write-Host "done: $Stage ($SizeGB GB)"
if ($Zip) { Write-Host "      $(Join-Path $OutBase "windows\$Title-windows.zip")" }
