wallpaperd and the software it ships with
=========================================

Everything needed for every wallpaper type is included in this download, so nothing
has to be installed separately. The one exception is Microsoft's WebView2 runtime,
which Windows 11 already includes. If it's missing (on some Windows 10 PCs), the
settings app offers to install it, or install-dependencies.cmd in this folder does
the same.


What's included
---------------

plugins\video\mpv\
    mpv, the open-source media player that plays video wallpapers: MP4, MKV, WebM,
    MOV, AVI, WMV, FLV, GIF, MPEG, TS, OGV, 3GP, HLS streams and more. This is an
    unmodified Windows build from the shinchiro/mpv-winbuild-cmake project, the build
    linked from mpv's own installation page (https://mpv.io/installation/). wallpaperd
    also uses it to convert pictures that Windows can't open on a particular PC (for
    example HEIC photos without Microsoft's HEIF extension).

plugins\video\yt-dlp.exe
    yt-dlp, which lets mpv play links from YouTube, Twitch, Vimeo and many other video
    sites, including live streams. Official Windows build. Video sites change often; if
    links stop playing, running "yt-dlp.exe -U" in that folder updates it.

dependencies\MicrosoftEdgeWebview2Setup.exe
    Microsoft's official WebView2 runtime installer (the "Evergreen Bootstrapper").
    Web wallpapers and the settings app are drawn with WebView2. The file is signed by
    Microsoft Corporation, and Microsoft permits apps to redistribute it. It downloads
    the latest runtime when run.

dependencies\install-dependencies.cmd
    Installs the WebView2 runtime if it's missing. Safe to run more than once.

dependencies\CHECKSUMS.txt
    Where each file came from and its SHA-256 checksum. The mpv and yt-dlp checksums
    match the ones published with their releases, so they can be checked independently.


Licenses
--------

mpv is free software, licensed under the GNU GPL version 2 or later (and parts of it
under the LGPL). The license text and links to the exact source code of this build are
in plugins\video\mpv (LICENSE-GPL-2.0.txt and ABOUT-THIS-COPY.txt).

yt-dlp is released into the public domain (the Unlicense); see
plugins\video\yt-dlp-LICENSE.txt.

The WebView2 runtime is Microsoft software, distributed under Microsoft's own terms,
which are shown when it is installed.

wallpaperd doesn't contain code from any of these programs and doesn't modify them. It
starts mpv and yt-dlp as separate programs and uses WebView2 through Microsoft's public API.
