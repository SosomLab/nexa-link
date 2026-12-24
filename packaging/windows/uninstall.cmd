@echo off
rem Removes Nexa Link: the boot-time task, the firewall rule and the program folder.
rem The device identity and allow list (%ProgramData%\nexa-link) are kept so a reinstall is the
rem same device; pass /purge to delete them too. Run as administrator.
setlocal
net session >nul 2>&1
if errorlevel 1 (
  echo Run this as administrator.
  exit /b 1
)
schtasks /End /TN "Nexa Link (system)" >nul 2>&1
schtasks /Delete /TN "Nexa Link (system)" /F >nul 2>&1
netsh advfirewall firewall delete rule name="Nexa Link" >nul 2>&1
taskkill /F /IM nexa-link.exe >nul 2>&1
if /I "%~1"=="/purge" rmdir /S /Q "%ProgramData%\nexa-link" 2>nul
echo Nexa Link removed.
rem This script lives in the folder it deletes: remove the folder last, from a detached command.
start "" /B cmd /C "ping -n 3 127.0.0.1 >nul & rmdir /S /Q "%ProgramFiles%\Nexa Link""
exit /b 0
