@echo off
setlocal
cd /d "%~dp0"
where cargo >nul 2>nul
if errorlevel 1 (
    echo Rust is not installed or cargo is not on PATH. Get it from https://rustup.rs
    set "code=1"
    goto done
)
if exist target (
    echo Removing target for a fresh build...
    rmdir /s /q target
)
if exist target (
    echo Could not remove target. Close MCSEEDR and any program using that folder, then run this again.
    set "code=1"
    goto done
)
set "shell=powershell"
where pwsh >nul 2>nul
if not errorlevel 1 set "shell=pwsh"
%shell% -NoProfile -ExecutionPolicy Bypass -File "tools\package-windows.ps1"
set "code=%errorlevel%"
:done
if "%code%"=="0" (echo Build finished. The setup, the portable zip and the update files are in the dist folder.) else echo Build failed with code %code%.
if /i not "%~1"=="/nopause" pause
exit /b %code%
