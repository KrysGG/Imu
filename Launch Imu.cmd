@echo off
rem Starts Imu from the latest source (dev mode). Close this window to quit Imu.
title Imu
cd /d "%~dp0"
if not exist "server\Suwayomi-Server-*.jar" (
  echo Downloading the manga server, first run only...
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\get-server.ps1 || goto :fail
)
cd app
if not exist node_modules (
  echo Installing dependencies, first run only...
  call npm install || goto :fail
)
call npm run tauri dev || goto :fail
exit /b 0

:fail
echo.
echo Imu didn't start. See the messages above.
pause
