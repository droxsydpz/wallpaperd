# Downloads the official installers wallpaperd relies on and checks that they're genuine,
# then lays them out in <Out>\dependencies together with an install script and a README.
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
}

# Microsoft's WebView2 "Evergreen Bootstrapper". Microsoft allows apps to redistribute it.
# It always installs the newest runtime, so it changes over time; its Microsoft code
# signature is checked instead of a fixed checksum.
$webview2 = @{
    Name = "MicrosoftEdgeWebview2Setup.exe"
    Url  = "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
}

$root = Split-Path $PSScriptRoot -Parent
$dest = Join-Path (Join-Path $root $Out) "dependencies"
if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
New-Item -ItemType Directory -Force $dest | Out-Null

Write-Host "Downloading $($mpv.Name)..."
$mpvPath = Join-Path $dest $mpv.Name
Invoke-WebRequest $mpv.Url -OutFile $mpvPath -UseBasicParsing
$hash = (Get-FileHash $mpvPath -Algorithm SHA256).Hash.ToLower()
if ($hash -ne $mpv.Sha256) {
    Remove-Item $mpvPath
    throw "mpv download doesn't match the published checksum (got $hash). Not using it."
}
Write-Host "  checksum OK"

Write-Host "Downloading $($webview2.Name)..."
$wvPath = Join-Path $dest $webview2.Name
Invoke-WebRequest $webview2.Url -OutFile $wvPath -UseBasicParsing
$sig = Get-AuthenticodeSignature $wvPath
if ($sig.Status -ne "Valid" -or $sig.SignerCertificate.Subject -notmatch "O=Microsoft Corporation") {
    Remove-Item $wvPath
    throw "WebView2 bootstrapper isn't validly signed by Microsoft ($($sig.Status)). Not using it."
}
Write-Host "  signed by Microsoft, signature valid"

Copy-Item (Join-Path $PSScriptRoot "dependencies\*") $dest -Force

# Record exactly what was bundled.
$wvHash = (Get-FileHash $wvPath -Algorithm SHA256).Hash.ToLower()
$manifest = @"
Bundled on $(Get-Date -Format "yyyy-MM-dd")

$($mpv.Name)
  from   $($mpv.Url)
  sha256 $($mpv.Sha256)

$($webview2.Name)
  from   $($webview2.Url)
  sha256 $wvHash
  signer $($sig.SignerCertificate.Subject)
"@
Set-Content (Join-Path $dest "CHECKSUMS.txt") $manifest -Encoding utf8
Write-Host "dependencies ready in $dest"
