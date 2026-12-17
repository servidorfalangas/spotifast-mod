@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0actualizar-spotifast.ps1"
echo.
powershell -NoProfile -Command "Get-Content '%~dp0actualizar-spotifast.log' -Tail 5"
echo.
pause
