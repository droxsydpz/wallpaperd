wallpaperd dependencies
=======================

Pictures, slideshows and solid colours work without anything from this folder.
Two features rely on other software, which is included here so it can be set up
without hunting for downloads.

The quick way: double-click install-dependencies.cmd. It installs whatever is
missing and skips anything already present.


What's in this folder
---------------------

MicrosoftEdgeWebview2Setup.exe
    Microsoft's official WebView2 runtime installer (the "Evergreen Bootstrapper").
    Web wallpapers and the wallpaperd settings app are drawn with WebView2.
    Windows 11 already includes the runtime, so this is mainly for Windows 10.
    The file is signed by Microsoft Corporation, and Microsoft permits apps to
    redistribute it. It downloads the latest runtime when run.
    More information: https://developer.microsoft.com/microsoft-edge/webview2/

mpv-x86_64-<date>-git-<commit>.7z
    mpv, the open-source media player that plays video wallpapers. This is an
    unmodified Windows build from the shinchiro/mpv-winbuild-cmake project, which
    is the build linked from mpv's own installation page (https://mpv.io/installation/).
    The install script unpacks it into plugins\video\mpv, where wallpaperd looks
    for it first. Installing mpv any other way (for example with
    "winget install shinchiro.mpv") works just as well.

install-dependencies.cmd
    Installs both of the above if they're missing.

CHECKSUMS.txt
    Where each file was downloaded from and its SHA-256 checksum. The mpv archive's
    checksum matches the one published with its GitHub release, so it can be
    checked independently.


Licenses
--------

mpv is free software, licensed under the GNU GPL version 2 or later (and parts of
it under the LGPL). Its source code is available at https://github.com/mpv-player/mpv,
and the build recipe used for this archive, including the exact versions of every
library inside it, is at https://github.com/shinchiro/mpv-winbuild-cmake (see the
release whose date matches the archive name).

The WebView2 runtime is Microsoft software, distributed under Microsoft's own terms,
which are shown when it is installed.

wallpaperd doesn't contain code from either program and doesn't modify them. It
starts mpv as a separate program and uses WebView2 through Microsoft's public API.
