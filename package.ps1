# Builds everything and puts it in one folder, ready to run or zip up:
#
#   dist\
#     wallpaperd.exe  wallpaperctl.exe  wallpaperd-gui.exe
#     plugins\video\{plugin.toml, wp-video.exe}
#     plugins\web\{plugin.toml, wp-web.exe}
#     examples\
#     dependencies\     (only with -Dependencies: the mpv and WebView2 installers)
#
# Usage: .\package.ps1 [-Debug] [-Out dist] [-Dependencies]
param([switch]$Debug, [string]$Out = "dist", [switch]$Dependencies)
# No $ErrorActionPreference = "Stop" here: Windows PowerShell mistakes cargo's
# progress messages for errors and would bail out halfway.
Set-Location $PSScriptRoot

$profileDir = if ($Debug) { "debug" } else { "release" }
$cargoArgs = @("build", "--workspace")
if (-not $Debug) { $cargoArgs += "--release" }
cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$bin = Join-Path "target" $profileDir
New-Item -ItemType Directory -Force $Out | Out-Null
foreach ($exe in "wallpaperd.exe", "wallpaperctl.exe", "wallpaperd-gui.exe") {
    Copy-Item (Join-Path $bin $exe) $Out -Force
}
foreach ($p in Get-ChildItem plugins -Directory) {
    $dest = Join-Path $Out "plugins\$($p.Name)"
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item (Join-Path $p.FullName "plugin.toml") $dest -Force
    $manifest = Get-Content (Join-Path $p.FullName "plugin.toml") -Raw
    if ($manifest -match '(?m)^exec\s*=\s*"([^"]+)"') {
        $exe = Join-Path $bin $Matches[1]
        if (Test-Path $exe) { Copy-Item $exe $dest -Force }
    }
}
New-Item -ItemType Directory -Force (Join-Path $Out "examples") | Out-Null
Copy-Item examples\* (Join-Path $Out "examples") -Recurse -Force
if ($Dependencies) {
    powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "packaging\fetch-dependencies.ps1") -Out $Out
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}
Write-Host "packaged into $Out"
