@echo off
rem Installs what wallpaperd needs for video and web wallpapers.
rem Safe to run more than once; anything already installed is left alone.
setlocal
cd /d "%~dp0"
echo.
echo wallpaperd: setting up video and web wallpaper support
echo.

rem --- WebView2 runtime (web wallpapers and the settings app) -------------------------
set "WV2={F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
reg query "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto webview2_ok
reg query "HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto webview2_ok
reg query "HKCU\Software\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto webview2_ok
echo Installing the Microsoft WebView2 runtime. Windows may ask for permission...
"%~dp0MicrosoftEdgeWebview2Setup.exe" /silent /install
if errorlevel 1 (
    echo   The WebView2 installer reported a problem. You can run MicrosoftEdgeWebview2Setup.exe yourself.
) else (
    echo   Done.
)
goto mpv
:webview2_ok
echo WebView2 runtime is already installed.

rem --- mpv (video wallpapers) ---------------------------------------------------------
:mpv
set "MPVDIR=%~dp0..\plugins\video\mpv"
if exist "%MPVDIR%\mpv.exe" (
    echo mpv is already in place.
    goto done
)
set "ARCHIVE="
for %%f in ("%~dp0mpv-*.7z") do set "ARCHIVE=%%~ff"
if not defined ARCHIVE (
    echo Couldn't find the mpv archive next to this script.
    goto done
)
echo Unpacking mpv into plugins\video\mpv...
mkdir "%MPVDIR%" 2>nul
tar -xf "%ARCHIVE%" -C "%MPVDIR%"
if exist "%MPVDIR%\mpv.exe" (
    echo   Done.
) else (
    echo   Unpacking failed. Open the archive with 7-Zip and copy its contents into plugins\video\mpv,
    echo   or install mpv with:  winget install shinchiro.mpv
)

:done
echo.
echo All set. If wallpaperd is already running, video and web wallpapers will work right away.
echo.
pause
