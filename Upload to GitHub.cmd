@echo off
rem Puts this project on GitHub the first time, and sends your changes after.
rem The steps are in tools\upload-to-github.ps1.
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\upload-to-github.ps1"
echo.
pause
