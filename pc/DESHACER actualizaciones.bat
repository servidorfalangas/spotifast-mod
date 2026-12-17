@echo off
chcp 65001 >nul
title Desactivar actualizaciones de Spotifast mod
schtasks /Delete /F /TN "Spotifast mod - actualizar" >nul 2>&1
del "%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup\Spotifast mod - actualizar.lnk" >nul 2>&1
echo.
echo  Actualizaciones automaticas de Spotifast mod desactivadas.
echo  (Spotifast se queda en la version que tengas ahora.)
echo.
pause
