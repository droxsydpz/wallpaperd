@echo off
rem Installs the Microsoft WebView2 runtime if it's missing. It's needed for web
rem wallpapers and the settings app, and is already part of Windows 11.
rem Safe to run more than once.
setlocal
cd /d "%~dp0"
echo.
echo wallpaperd: checking for the Microsoft WebView2 runtime
echo.

set "WV2={F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
reg query "HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto installed
reg query "HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto installed
reg query "HKCU\Software\Microsoft\EdgeUpdate\Clients\%WV2%" /v pv >nul 2>&1 && goto installed

echo Installing it now. Windows may ask for permission...
"%~dp0MicrosoftEdgeWebview2Setup.exe" /silent /install
if errorlevel 1 (
    echo The installer reported a problem. Try running MicrosoftEdgeWebview2Setup.exe directly.
) else (
    echo Done.
)
goto mpvcheck

:installed
echo WebView2 is already installed. Nothing to do.

:mpvcheck
if not exist "%~dp0..\plugins\video\mpv\mpv.exe" (
    echo.
    echo Note: plugins\video\mpv is missing, so video wallpapers won't play.
    echo Download wallpaperd again, or install mpv with:  winget install shinchiro.mpv
)
echo.
pause
