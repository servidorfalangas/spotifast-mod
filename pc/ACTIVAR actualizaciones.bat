@echo off
chcp 65001 >nul
title Activar actualizaciones de Spotifast mod
echo.
echo  Activando las actualizaciones automaticas de Spotifast mod...
echo.
schtasks /Create /F /TN "Spotifast mod - actualizar" /SC HOURLY /MO 6 /TR "wscript.exe \"%~dp0actualizar-oculto.vbs\"" >nul
if errorlevel 1 (
  echo  No he podido crear la tarea programada.
  pause
  exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -Command "$s=(New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Startup')+'\Spotifast mod - actualizar.lnk'); $s.TargetPath='wscript.exe'; $s.Arguments='\"%~dp0actualizar-oculto.vbs\"'; $s.WorkingDirectory='%~dp0'; $s.Save()"
echo  Hecho. Se comprobara al iniciar sesion y cada 6 horas.
echo  Ahora compruebo si hay una version nueva...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0actualizar-spotifast.ps1"
echo.
powershell -NoProfile -Command "Get-Content '%~dp0actualizar-spotifast.log' -Tail 5"
echo.
pause
