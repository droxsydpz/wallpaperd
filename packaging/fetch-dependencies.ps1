# Downloads the third-party programs wallpaperd ships with, checks that they're genuine,
# and puts them where wallpaperd expects them:
#
#   <Out>\plugins\video\mpv\        mpv, which plays video wallpapers (unpacked, unmodified)
#   <Out>\plugins\video\yt-dlp.exe  yt-dlp, which lets mpv play YouTube, Twitch and similar links
#   <Out>\dependencies\             Microsoft's WebView2 installer, for PCs that lack WebView2
#
#   .\packaging\fetch-dependencies.ps1 -Out dist
#
# Nothing downloaded here is committed to the repository; it only goes into release zips.
param([string]$Out = "dist")
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"   # Invoke-WebRequest is very slow with the progress bar on
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# mpv, from the Windows builds linked on https://mpv.io/installation/ (shinchiro).
# Pinned to one release; the checksum is the one GitHub publishes for that file.
$mpv = @{
    Name   = "mpv-x86_64-20261111-git-bcde6b93cc.7z"
    Url    = "https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261111/mpv-x86_64-20261111-git-bcde6b93cc.7z"
    Sha256 = "f259b5fd4b5c395617c948a4fadcdf55bba1c5282fb7c13e88626b3f71072baf"
    Source = "https://github.com/mpv-player/mpv/tree/bcde6b93cc"
    Recipe = "https://github.com/shinchiro/mpv-winbuild-cmake/releases/tag/20261111"
}

# yt-dlp, the official Windows build. Also pinned; the checksum matches the release's
# SHA2-256SUMS file. Video sites change often, so this is the part most worth updating.
$ytdlp = @{
    Version = "2026.11.23"
    Url     = "https://github.com/yt-dlp/yt-dlp/releases/download/2026.11.23/yt-dlp.exe"
    Sha256  = "622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c"
    License = "https://raw.githubusercontent.com/yt-dlp/yt-dlp/2026.11.23/LICENSE"
}

# Microsoft's WebView2 "Evergreen Bootstrapper". Microsoft allows apps to redistribute it.
# It always installs the newest runtime, so it changes over time; its Microsoft code
# signature is checked instead of a fixed checksum.
$webview2 = @{
    Name = "MicrosoftEdgeWebview2Setup.exe"
    Url  = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
}

$GplUrl = "https://www.gnu.org/licenses/old-licenses/gpl-2.0.txt"

$root = Split-Path $PSScriptRoot -Parent
$outDir = Join-Path $root $Out
$deps = Join-Path $outDir "dependencies"
$video = Join-Path $outDir "plugins\video"
$mpvDir = Join-Path $video "mpv"
foreach ($d in $deps, $mpvDir) { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
New-Item -ItemType Directory -Force $deps, $mpvDir | Out-Null
$work = Join-Path $env:TEMP "wallpaperd-fetch-$PID"
New-Item -ItemType Directory -Force $work | Out-Null

function Get-Verified($url, $file, $sha256) {
    Invoke-WebRequest $url -OutFile $file -UseBasicParsing
    $hash = (Get-FileHash $file -Algorithm SHA256).Hash.ToLower()
    if ($hash -ne $sha256) {
        Remove-Item $file
        throw "$(Split-Path $file -Leaf) doesn't match its published checksum (got $hash). Not using it."
    }
}

try {
    Write-Host "mpv: downloading $($mpv.Name)..."
    $archive = Join-Path $work $mpv.Name
    Get-Verified $mpv.Url $archive $mpv.Sha256
    Write-Host "  checksum OK, unpacking into plugins\video\mpv"
    tar -xf $archive -C $mpvDir
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path (Join-Path $mpvDir "mpv.exe"))) { throw "couldn't unpack mpv" }
    Invoke-WebRequest $GplUrl -OutFile (Join-Path $mpvDir "LICENSE-GPL-2.0.txt") -UseBasicParsing
    Set-Content (Join-Path $mpvDir "ABOUT-THIS-COPY.txt") -Encoding utf8 -Value @"
This folder contains mpv, unmodified, as published by the shinchiro/mpv-winbuild-cmake
project (the Windows build linked from https://mpv.io/installation/).

  Archive  $($mpv.Name)
  From     $($mpv.Url)
  SHA-256  $($mpv.Sha256)

mpv is free software under the GNU General Public License, version 2 or later; see
LICENSE-GPL-2.0.txt. The source code of this exact version is available at
  $($mpv.Source)
and the recipe used to build it, including the exact source of every library inside, at
  $($mpv.Recipe)

wallpaperd starts mpv as a separate program to play video wallpapers.
"@

    Write-Host "yt-dlp: downloading $($ytdlp.Version)..."
    Get-Verified $ytdlp.Url (Join-Path $video "yt-dlp.exe") $ytdlp.Sha256
    Invoke-WebRequest $ytdlp.License -OutFile (Join-Path $video "yt-dlp-LICENSE.txt") -UseBasicParsing
    Write-Host "  checksum OK"

    Write-Host "WebView2: downloading $($webview2.Name)..."
    $wvPath = Join-Path $deps $webview2.Name
    Invoke-WebRequest $webview2.Url -OutFile $wvPath -UseBasicParsing
    $sig = Get-AuthenticodeSignature $wvPath
    if ($sig.Status -ne "Valid" -or $sig.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") {
        Remove-Item $wvPath
        throw "The WebView2 installer isn't validly signed by Microsoft ($($sig.Status)). Not using it."
    }
    Write-Host "  signed by Microsoft, signature valid"
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}

Copy-Item (Join-Path $PSScriptRoot "dependencies\*") $deps -Force

$wvHash = (Get-FileHash $wvPath -Algorithm SHA256).Hash.ToLower()
Set-Content (Join-Path $deps "CHECKSUMS.txt") -Encoding utf8 -Value @"
Bundled on $(Get-Date -Format "yyyy-MM-dd")

plugins\video\mpv\  (unpacked from $($mpv.Name))
  from    $($mpv.Url)
  sha256  $($mpv.Sha256)  (of the archive)

plugins\video\yt-dlp.exe  (version $($ytdlp.Version))
  from    $($ytdlp.Url)
  sha256  $($ytdlp.Sha256)

dependencies\$($webview2.Name)
  from    $($webview2.Url)
  sha256  $wvHash
  signer  $($sig.SignerCertificate.Subject)
"@
Write-Host "dependencies ready"
